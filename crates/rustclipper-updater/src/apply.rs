//! Troca dos arquivos do programa, executada pelo processo auxiliar.
//!
//! Ordem: conferir o pacote de novo, esperar o programa fechar, copiar o que
//! será trocado, trocar, testar a versão nova e só então dar por concluído.
//! Qualquer falha depois da troca restaura a versão anterior.

use crate::error::{Error, Result};
use crate::http::Endpoints;
use crate::installation::{HELPER, Installation, Kind, MARKER, Marker};
use crate::transaction::{DataBackup, Locks, Outcome, Stage, Transaction, healthy};
use crate::{archive, download, package};
use rustclipper_core::dirs::AppDirs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// O encerramento do programa pode esperar a finalização de uma gravação.
const EXIT_LIMIT: Duration = Duration::from_secs(240);
const CHECK_LIMIT: Duration = Duration::from_secs(90);

/// Itens temporários ao lado do programa.
const STAGING: &str = ".rustclipper-update";

/// Copia o executável auxiliar para fora da instalação e o inicia.
pub fn launch(dirs: &AppDirs, t: &Transaction) -> Result<()> {
    let from = t.installation.helper().ok_or_else(|| Error::Other(format!("{HELPER} não encontrado")))?;
    t.save(dirs)?;
    let run = crate::work_dir(dirs).join("run");
    crate::private_dir(&run)?;
    let to = run.join(HELPER);
    let _ = std::fs::remove_file(&to);
    std::fs::copy(&from, &to)?;
    let mut c = Command::new(&to);
    c.arg("apply").arg(&t.id);
    detached(&mut c).spawn()?;
    Ok(())
}

fn detached(c: &mut Command) -> &mut Command {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        c.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
    c
}

/// Executa a transação `id` até o fim. O resultado fica gravado nela.
pub fn run(dirs: &AppDirs, id: &str) -> Result<Outcome> {
    let work = crate::work_dir(dirs);
    let guard = std::fs::File::create(work.join("helper.lock"))?;
    if guard.try_lock().is_err() {
        return Err(Error::Busy);
    }
    let mut t = Transaction::load(dirs)
        .filter(|t| t.id == id && t.stage == Stage::Prepared)
        .ok_or_else(|| Error::Other("transação desconhecida".into()))?;
    let mut locks = None;
    let result = steps(dirs, &mut t, &mut locks);
    let (outcome, error) = match &result {
        Ok(()) => (Outcome::Completed, None),
        Err((o, e)) => {
            tracing::error!("atualização: {e}");
            (*o, Some(e.text()))
        }
    };
    t.finish(dirs, outcome, error)?;
    if outcome == Outcome::Completed {
        let _ = std::fs::remove_dir_all(work.join("download"));
    } else if t.restart && locks.take().is_some() {
        // A versão que ficou volta a abrir e explica o que houve.
        start(&t.installation.program(), &t)?;
    }
    clean_backups(&work.join("backup"), &t.id);
    Ok(outcome)
}

type Step = std::result::Result<(), (Outcome, Error)>;

fn steps(dirs: &AppDirs, t: &mut Transaction, locks: &mut Option<Locks>) -> Step {
    let work = crate::work_dir(dirs);
    let staging = work.join("download");
    let untouched = |e: Error| (Outcome::Failed, e);
    t.enter(dirs, Stage::WaitingForExit).map_err(|e| untouched(e.into()))?;
    *locks = Locks::acquire(dirs, EXIT_LIMIT);
    if locks.is_none() {
        return Err(untouched(Error::Other("o programa não fechou".into())));
    }
    t.enter(dirs, Stage::BackingUp).map_err(|e| untouched(e.into()))?;
    let backup = work.join("backup").join(&t.id);
    crate::private_dir(&work.join("backup")).map_err(|e| untouched(e.into()))?;
    let data = DataBackup::create(dirs, &backup).map_err(|e| untouched(e.into()))?;

    let i = t.installation.clone();
    if i.kind.is_package() {
        if !t.installed {
            t.enter(dirs, Stage::Replacing).map_err(|e| untouched(e.into()))?;
            package::install_with_authorization(&staging).map_err(untouched)?;
            t.installed = true;
        }
        return validate(dirs, t, locks).map_err(|e| {
            // Os arquivos são do gerenciador: não há troca direta de volta.
            tracing::error!("{e}");
            let _ = data.restore(dirs);
            (Outcome::Failed, Error::Other(i.recovery(&t.from)))
        });
    }

    let v = package::verify(&staging, &Endpoints::current().web, i.kind, &t.from).map_err(untouched)?;
    if v.manifest.version != t.to {
        return Err(untouched(Error::ManifestInvalid("a versão baixada é outra".into())));
    }
    let mut swap = Swap::prepare(&i, &v.file, &backup).map_err(untouched)?;
    t.enter(dirs, Stage::Replacing).map_err(|e| untouched(e.into()))?;
    match swap.replace(&t.to).and_then(|()| validate(dirs, t, locks)) {
        Ok(()) => {
            swap.discard();
            Ok(())
        }
        Err(e) => {
            tracing::error!("restaurando a versão anterior: {e}");
            let _ = t.enter(dirs, Stage::RollingBack);
            let restored = swap.restore(&t.from).and_then(|()| Ok(data.restore(dirs)?));
            match restored {
                Ok(()) => Err((Outcome::RolledBack, e)),
                Err(r) => {
                    tracing::error!("a restauração falhou: {r}");
                    Err((Outcome::Failed, r))
                }
            }
        }
    }
}

/// Mantém só as cópias de configurações desta atualização; a da versão
/// anterior serve se for preciso voltar à mão.
fn clean_backups(dir: &Path, keep: &str) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if e.file_name() != keep {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

// ---- troca dos arquivos ---------------------------------------------------

struct Swap {
    installation: Installation,
    package: PathBuf,
    /// Arquivo do AppImage, com links já resolvidos.
    target: PathBuf,
    /// Preparação e cópia antiga, no mesmo sistema de arquivos do programa.
    staging: PathBuf,
    /// Cópia completa, usada pelo instalador do Windows e pelo AppImage.
    copy: PathBuf,
    /// O que já saiu e o que já entrou, para desfazer na ordem inversa.
    moved: Vec<String>,
    placed: Vec<String>,
}

impl Swap {
    fn prepare(i: &Installation, package: &Path, backup: &Path) -> Result<Self> {
        i.check_writable()?;
        let target = std::fs::canonicalize(&i.root)?;
        let parent = if i.kind == Kind::Appimage {
            target.parent().ok_or_else(|| Error::Permission(target.display().to_string()))?.to_path_buf()
        } else {
            target.clone()
        };
        let mut s = Self {
            installation: i.clone(),
            package: package.into(),
            staging: parent.join(STAGING),
            copy: backup.join("app"),
            target,
            moved: vec![],
            placed: vec![],
        };
        let size = std::fs::metadata(package)?.len();
        let _ = std::fs::remove_dir_all(&s.staging);
        std::fs::create_dir_all(&s.copy)?;
        match i.kind {
            Kind::Appimage => {
                download::need_space(&parent, size)?;
                std::fs::copy(&s.target, s.copy.join("app"))?;
            }
            Kind::Portable => {
                download::need_space(&parent, size * 4)?;
                std::fs::create_dir(&s.staging)?;
                let new = s.staging.join("new");
                std::fs::create_dir(&new)?;
                std::fs::create_dir(s.staging.join("old"))?;
                archive::unzip(package, &new)?;
                let m = Marker::read(&new.join(MARKER))
                    .filter(|m| m.format == Kind::Portable)
                    .ok_or_else(|| Error::Corrupt(format!("{MARKER} ausente")))?;
                for f in &m.files {
                    if !new.join(f).exists() {
                        return Err(Error::Corrupt(format!("falta {f}")));
                    }
                }
            }
            _ => {
                download::need_space(&parent, size * 4)?;
                for name in s.owned() {
                    copy_tree(&s.target.join(&name), &s.copy.join(&name))?;
                }
            }
        }
        // A substituição não pode começar com a preparação ainda no cache.
        s.moved.clear();
        Ok(s)
    }

    /// Itens do programa na pasta de instalação. Outros arquivos que o
    /// usuário tenha posto ali não são tocados.
    fn owned(&self) -> Vec<String> {
        let mut v = Marker::read(&self.target.join(MARKER)).map(|m| m.files).unwrap_or_default();
        v.retain(|f| crate::manifest::safe_name(f) && self.target.join(f).exists());
        v
    }

    fn replace(&mut self, to: &semver::Version) -> Result<()> {
        match self.installation.kind {
            Kind::Appimage => {
                let mut f = tempfile::Builder::new()
                    .prefix(".rustclipper-")
                    .tempfile_in(self.target.parent().unwrap_or(Path::new(".")))?;
                std::io::copy(&mut std::fs::File::open(&self.package)?, &mut f)?;
                self.place_file(f)
            }
            Kind::Portable => {
                let (new, old) = (self.staging.join("new"), self.staging.join("old"));
                // O executável sai primeiro e entra por último: enquanto ele
                // não existe, ninguém abre o programa pela metade.
                let mut leaving = self.owned();
                leaving.sort_by_key(|n| !is_program(n));
                for name in leaving {
                    move_retrying(&self.target.join(&name), &old.join(&name))?;
                    self.moved.push(name);
                }
                let mut names: Vec<String> = std::fs::read_dir(&new)?
                    .flatten()
                    .filter_map(|e| e.file_name().into_string().ok())
                    .collect();
                names.sort_by_key(|n| is_program(n));
                for name in names {
                    let to = self.target.join(&name);
                    if to.exists() {
                        // Do usuário, com o mesmo nome de um arquivo novo.
                        move_retrying(&to, &old.join(&name))?;
                        self.moved.push(name.clone());
                    }
                    move_retrying(&new.join(&name), &to)?;
                    self.placed.push(name);
                }
                Ok(())
            }
            Kind::Installer => {
                self.placed.push(String::new());
                run_installer(&self.package, &self.target)?;
                match self.installation.version_on_disk() {
                    Some(v) if v == *to => Ok(()),
                    v => Err(Error::Other(format!("o instalador deixou a versão {v:?}"))),
                }
            }
            k => Err(Error::NoPackage(k.label())),
        }
    }

    /// Troca o AppImage de uma vez, mantendo as permissões.
    fn place_file(&self, f: tempfile::NamedTempFile) -> Result<()> {
        f.as_file().set_permissions(std::fs::metadata(&self.target)?.permissions())?;
        f.as_file().sync_all()?;
        f.persist(&self.target).map_err(|e| Error::from(e.error))?;
        Ok(())
    }

    fn restore(&mut self, from: &semver::Version) -> Result<()> {
        match self.installation.kind {
            Kind::Appimage => {
                let mut f = tempfile::Builder::new()
                    .prefix(".rustclipper-")
                    .tempfile_in(self.target.parent().unwrap_or(Path::new(".")))?;
                std::io::copy(&mut std::fs::File::open(self.copy.join("app"))?, &mut f)?;
                self.place_file(f)?;
            }
            Kind::Portable => {
                let (new, old) = (self.staging.join("new"), self.staging.join("old"));
                while let Some(n) = self.placed.pop() {
                    move_retrying(&self.target.join(&n), &new.join(&n))?;
                }
                while let Some(n) = self.moved.pop() {
                    move_retrying(&old.join(&n), &self.target.join(&n))?;
                }
            }
            _ if self.placed.is_empty() => {}
            _ => {
                // O Windows não apaga um arquivo em uso, mas deixa movê-lo.
                let old = self.staging.join("old");
                std::fs::create_dir_all(&old)?;
                let mut leaving = self.owned();
                leaving.sort_by_key(|n| !is_program(n));
                for name in leaving {
                    move_retrying(&self.target.join(&name), &old.join(&name))?;
                }
                let mut back: Vec<String> = std::fs::read_dir(&self.copy)?
                    .flatten()
                    .filter_map(|e| e.file_name().into_string().ok())
                    .collect();
                back.sort_by_key(|n| is_program(n));
                for name in back {
                    copy_tree(&self.copy.join(&name), &self.target.join(&name))?;
                }
                let _ = std::fs::remove_file(self.target.join("RustClipper.exe.old"));
                registered_version(from);
            }
        }
        self.discard();
        Ok(())
    }

    fn discard(&self) {
        let _ = std::fs::remove_dir_all(&self.staging);
        let _ = std::fs::remove_dir_all(&self.copy);
    }
}

fn is_program(name: &str) -> bool {
    name.eq_ignore_ascii_case("RustClipper.exe")
}

/// No Windows, o antivírus ou um processo que acabou de fechar ainda pode
/// segurar o arquivo por alguns segundos.
fn move_retrying(from: &Path, to: &Path) -> std::io::Result<()> {
    let end = Instant::now() + Duration::from_secs(if cfg!(windows) { 15 } else { 0 });
    loop {
        match std::fs::rename(from, to) {
            Err(e) if Instant::now() < end && e.kind() != std::io::ErrorKind::NotFound => {
                std::thread::sleep(Duration::from_millis(200));
            }
            r => return r.map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", from.display()))),
        }
    }
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    let m = std::fs::symlink_metadata(from)?;
    if m.is_symlink() {
        return Err(std::io::Error::other(format!("link em {}", from.display())));
    }
    if m.is_file() {
        return std::fs::copy(from, to).map(drop);
    }
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        copy_tree(&e.path(), &to.join(e.file_name()))?;
    }
    Ok(())
}

#[cfg(windows)]
fn run_installer(setup: &Path, dir: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    // `canonicalize` devolve o prefixo \\?\, que o instalador não entende.
    let dir = dir.display().to_string();
    let dir = dir.strip_prefix(r"\\?\").unwrap_or(&dir);
    let mut c = Command::new(setup)
        // O NSIS exige /D por último e sem aspas, mesmo com espaços.
        .raw_arg("/S")
        .raw_arg(format!("/D={dir}"))
        .spawn()?;
    match wait(&mut c, Duration::from_secs(600))? {
        Some(s) if s.success() => Ok(()),
        s => Err(Error::Other(format!("instalador: {s:?}"))),
    }
}
#[cfg(not(windows))]
fn run_installer(_: &Path, _: &Path) -> Result<()> {
    Err(Error::NoPackage(Kind::Installer.label()))
}

/// O instalador já registrou a versão nova na lista de programas.
fn registered_version(v: &semver::Version) {
    if cfg!(windows) {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\RustClipper";
        let mut c = Command::new("reg");
        c.args(["add", key, "/v", "DisplayVersion", "/d", &v.to_string(), "/f"]);
        let _ = detached(&mut c).status();
    }
}

// ---- validação ------------------------------------------------------------

fn wait(c: &mut Child, limit: Duration) -> std::io::Result<Option<std::process::ExitStatus>> {
    let end = Instant::now() + limit;
    loop {
        if let Some(s) = c.try_wait()? {
            return Ok(Some(s));
        }
        if Instant::now() >= end {
            c.kill()?;
            c.wait()?;
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Testa a versão nova com o programa ainda fechado e depois em uso.
fn validate(dirs: &AppDirs, t: &mut Transaction, locks: &mut Option<Locks>) -> Result<()> {
    t.enter(dirs, Stage::Validating)?;
    let program = t.installation.program();
    let mut c = Command::new(&program);
    c.arg("self-check");
    let status = wait(
        detached(&mut c).spawn().as_mut().map_err(|e| Error::Other(format!("abrir: {e}")))?,
        CHECK_LIMIT,
    )?;
    if !status.is_some_and(|s| s.success()) || !healthy(dirs, t, false) {
        return Err(Error::Other(format!("a versão nova não abriu ({status:?})")));
    }
    if !t.restart {
        return Ok(());
    }
    locks.take();
    let mut daemon = start(&program, t)?;
    let end = Instant::now() + CHECK_LIMIT;
    while !healthy(dirs, t, true) {
        let died = daemon.try_wait()?.is_some();
        if died || Instant::now() >= end {
            let mut quit = Command::new(&program);
            quit.arg("quit");
            if !died && detached(&mut quit).status().is_err() {
                daemon.kill()?;
            }
            wait(&mut daemon, Duration::from_secs(30))?;
            // Sem as travas a restauração não pode mexer nos arquivos.
            *locks = Locks::acquire(dirs, Duration::from_secs(30));
            if locks.is_none() {
                return Err(Error::Other("a versão nova não fechou".into()));
            }
            return Err(Error::Other("a versão nova não respondeu".into()));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

/// Abre o processo de captura e, se ela estava aberta, a interface.
fn start(program: &Path, t: &Transaction) -> Result<Child> {
    let mut c = Command::new(program);
    c.arg("daemon");
    let child = detached(&mut c).spawn()?;
    if t.gui {
        let mut g = Command::new(program);
        g.args(["open", "--page", "updates"]);
        detached(&mut g).spawn()?;
    }
    Ok(child)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use semver::Version;
    use std::os::unix::fs::PermissionsExt;

    fn portable(dir: &Path, version: &str, files: &[(&str, &str)]) {
        std::fs::create_dir_all(dir).unwrap();
        let names: Vec<_> = files.iter().map(|(n, _)| n.split('/').next().unwrap()).chain([MARKER]).collect();
        for (n, d) in files {
            let p = dir.join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, d).unwrap();
        }
        let m = serde_json::json!({"schema":1,"format":"portable","version":version,"files":names});
        std::fs::write(dir.join(MARKER), m.to_string()).unwrap();
    }

    fn zip_dir(dir: &Path, out: &Path) {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(out).unwrap());
        fn walk(z: &mut zip::ZipWriter<std::fs::File>, d: &Path, prefix: &str) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let n = format!("{prefix}/{}", e.file_name().to_string_lossy());
                if e.path().is_dir() {
                    walk(z, &e.path(), &n);
                } else {
                    z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
                    z.write_all(&std::fs::read(e.path()).unwrap()).unwrap();
                }
            }
        }
        walk(&mut z, dir, "RustClipper");
        z.finish().unwrap();
    }

    fn listing(dir: &Path) -> Vec<(String, String)> {
        let mut v = vec![];
        fn walk(v: &mut Vec<(String, String)>, d: &Path, base: &Path) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                if e.path().is_dir() {
                    walk(v, &e.path(), base);
                } else {
                    let n = e.path().strip_prefix(base).unwrap().display().to_string();
                    v.push((n, std::fs::read_to_string(e.path()).unwrap()));
                }
            }
        }
        walk(&mut v, dir, dir);
        v.sort();
        v
    }

    #[test]
    fn portable_swap_keeps_foreign_files_and_undoes_itself() {
        let d = tempfile::tempdir().unwrap();
        let app = d.path().join("app");
        portable(
            &app,
            "1.0.0",
            &[("RustClipper.exe", "velho"), ("a.dll", "1"), ("sai.dll", "x"), ("plugins/p", "1")],
        );
        std::fs::write(app.join("notas.txt"), "do usuário").unwrap();
        let before = listing(&app);
        let new = d.path().join("new");
        portable(&new, "1.1.0", &[("RustClipper.exe", "novo"), ("a.dll", "2"), ("plugins/q", "2")]);
        let zip = d.path().join("p.zip");
        zip_dir(&new, &zip);

        let i = Installation { kind: Kind::Portable, root: app.clone() };
        let to = Version::new(1, 1, 0);
        let mut s = Swap::prepare(&i, &zip, &d.path().join("b")).unwrap();
        assert_eq!(listing(&app).len(), before.len() + 4, "a preparação não toca na instalação");
        s.replace(&to).unwrap();
        s.restore(&Version::new(1, 0, 0)).unwrap();
        assert_eq!(listing(&app), before);

        let mut s = Swap::prepare(&i, &zip, &d.path().join("b")).unwrap();
        s.replace(&to).unwrap();
        s.discard();
        let mut wanted = listing(&new);
        wanted.push(("notas.txt".into(), "do usuário".into()));
        wanted.sort();
        assert_eq!(listing(&app), wanted);
    }

    #[test]
    fn interrupted_swap_can_be_undone() {
        let d = tempfile::tempdir().unwrap();
        let app = d.path().join("app");
        portable(&app, "1.0.0", &[("RustClipper.exe", "velho"), ("a.dll", "1")]);
        let before = listing(&app);
        let new = d.path().join("new");
        portable(&new, "1.1.0", &[("RustClipper.exe", "novo"), ("a.dll", "2")]);
        let zip = d.path().join("p.zip");
        zip_dir(&new, &zip);
        let i = Installation { kind: Kind::Portable, root: app.clone() };
        let mut s = Swap::prepare(&i, &zip, &d.path().join("b")).unwrap();
        // Um arquivo some no meio da troca.
        std::fs::remove_file(app.join(STAGING).join("new/a.dll")).unwrap();
        std::fs::remove_dir_all(app.join(STAGING).join("new")).unwrap();
        assert!(s.replace(&Version::new(1, 1, 0)).is_err());
        s.restore(&Version::new(1, 0, 0)).unwrap();
        assert_eq!(listing(&app), before);
    }

    #[test]
    fn appimage_is_replaced_in_one_step() {
        let d = tempfile::tempdir().unwrap();
        let (app, link, new) = (d.path().join("App"), d.path().join("atalho"), d.path().join("novo"));
        std::fs::write(&app, "velho").unwrap();
        std::fs::set_permissions(&app, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink(&app, &link).unwrap();
        std::fs::write(&new, "novo").unwrap();
        // Aberto por um atalho: troca o arquivo real, não o atalho.
        let i = Installation { kind: Kind::Appimage, root: link.clone() };
        let mut s = Swap::prepare(&i, &new, &d.path().join("b")).unwrap();
        s.replace(&Version::new(1, 1, 0)).unwrap();
        assert_eq!(std::fs::read(&app).unwrap(), b"novo");
        assert_eq!(std::fs::metadata(&app).unwrap().permissions().mode() & 0o777, 0o755);
        assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
        s.restore(&Version::new(1, 0, 0)).unwrap();
        assert_eq!(std::fs::read(&app).unwrap(), b"velho");
    }
}

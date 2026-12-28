//! Extração do pacote portátil.

use crate::error::{Error, Result};
use std::io::Read;
use std::path::{Component, Path};

const MAX_FILES: usize = 5_000;
const MAX_UNPACKED: u64 = 2 << 30;

/// Extrai um .zip cujo conteúdo está em uma única pasta, sem essa pasta.
/// Recusa caminhos que saiam de `dest`, links e conteúdo grande demais.
pub fn unzip(zip: &Path, dest: &Path) -> Result<()> {
    let bad = |e: String| Error::Corrupt(e);
    let mut z = zip::ZipArchive::new(std::fs::File::open(zip)?).map_err(|e| bad(e.to_string()))?;
    if z.len() > MAX_FILES {
        return Err(bad("arquivos demais".into()));
    }
    let mut left = MAX_UNPACKED;
    let mut top: Option<std::ffi::OsString> = None;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| bad(e.to_string()))?;
        let name = f.name().map_err(|e| bad(e.to_string()))?.into_owned();
        let path = f.enclosed_name().ok_or_else(|| bad(format!("caminho {name}")))?;
        if f.is_symlink() || name.contains(['\\', ':']) {
            return Err(bad(format!("entrada {name}")));
        }
        let mut parts = path.components();
        let Some(Component::Normal(first)) = parts.next() else { return Err(bad(format!("caminho {name}"))) };
        if top.get_or_insert_with(|| first.to_owned()) != first {
            return Err(bad("mais de uma pasta".into()));
        }
        let inside = parts.as_path();
        if inside.as_os_str().is_empty() {
            if !f.is_dir() {
                return Err(bad(format!("entrada {name}")));
            }
            continue;
        }
        let to = dest.join(inside);
        if f.is_dir() {
            std::fs::create_dir_all(&to)?;
            continue;
        }
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d)?;
        }
        let mut out = std::fs::OpenOptions::new().write(true).create_new(true).open(&to)?;
        // O tamanho declarado pode mentir; conta-se o que sai.
        let n = std::io::copy(&mut (&mut f).take(left + 1), &mut out).map_err(|e| bad(e.to_string()))?;
        if n > left {
            return Err(Error::TooLarge);
        }
        left -= n;
        out.sync_all()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn make(path: &Path, entries: &[(&str, &[u8])]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (n, d) in entries {
            z.start_file(*n, SimpleFileOptions::default()).unwrap();
            z.write_all(d).unwrap();
        }
        z.finish().unwrap();
    }

    #[test]
    fn extraction_stays_inside_the_folder() {
        let d = tempfile::tempdir().unwrap();
        let zip = d.path().join("a.zip");
        make(&zip, &[("App/a.exe", b"1"), ("App/sub/b.dll", b"22")]);
        let out = d.path().join("ok");
        std::fs::create_dir(&out).unwrap();
        unzip(&zip, &out).unwrap();
        assert_eq!(std::fs::read(out.join("sub/b.dll")).unwrap(), b"22");

        for (i, bad) in
            ["../fora", "App/../../fora", "/abs", "App\\..\\fora", "C:/x", "solto"].iter().enumerate()
        {
            make(&zip, &[("App/a", b"1"), (bad, b"x")]);
            let out = d.path().join(i.to_string());
            std::fs::create_dir(&out).unwrap();
            assert!(unzip(&zip, &out).is_err(), "{bad}");
            assert!(!d.path().join("fora").exists());
        }
        std::fs::write(&zip, b"nao e zip").unwrap();
        assert!(unzip(&zip, d.path()).is_err());
    }
}

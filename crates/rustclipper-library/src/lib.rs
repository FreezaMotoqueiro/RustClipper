//! Índice da galeria em SQLite. Os arquivos continuam sendo a fonte da
//! verdade: o banco pode ser apagado e refeito a partir das pastas.

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};
use rustclipper_core::naming::{MediaKind, sanitize};
use rustclipper_media::info::{self, MediaInfo};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: i64,
    pub path: PathBuf,
    pub kind: MediaKind,
    pub game: String,
    /// Segundos desde 1970.
    pub created: i64,
    pub duration: i64,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub size: u64,
    pub favorite: bool,
    pub protected: bool,
}

impl Item {
    pub fn file_name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }
    pub fn is_video(&self) -> bool {
        matches!(self.kind, MediaKind::Recording | MediaKind::Replay | MediaKind::Edited)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    Newest,
    Oldest,
    Name,
    NameDesc,
    Longest,
    Shortest,
    Largest,
    Smallest,
    Game,
    GameDesc,
}

impl Sort {
    pub const ALL: [(Self, &'static str); 10] = [
        (Self::Newest, "newest"),
        (Self::Oldest, "oldest"),
        (Self::Name, "name"),
        (Self::NameDesc, "name_desc"),
        (Self::Longest, "longest"),
        (Self::Shortest, "shortest"),
        (Self::Largest, "largest"),
        (Self::Smallest, "smallest"),
        (Self::Game, "game"),
        (Self::GameDesc, "game_desc"),
    ];
    pub fn key(self) -> &'static str {
        Self::ALL.iter().find(|(s, _)| *s == self).map_or("newest", |(_, k)| k)
    }
    pub fn parse(key: &str) -> Self {
        Self::ALL.iter().find(|(_, k)| *k == key).map_or(Self::Newest, |(s, _)| *s)
    }
    /// Campos ordenáveis, cada um com a ordem crescente e a decrescente.
    pub const FIELDS: [(&'static str, Self, Self); 5] = [
        ("date", Self::Oldest, Self::Newest),
        ("name", Self::Name, Self::NameDesc),
        ("game", Self::Game, Self::GameDesc),
        ("duration", Self::Shortest, Self::Longest),
        ("size", Self::Smallest, Self::Largest),
    ];

    fn sql(self) -> &'static str {
        match self {
            Self::Newest => "created DESC, id DESC",
            Self::Oldest => "created, id",
            Self::Name => "name COLLATE NOCASE, id",
            Self::NameDesc => "name COLLATE NOCASE DESC, id DESC",
            Self::Longest => "duration DESC, id",
            Self::Shortest => "duration, id",
            Self::Largest => "size DESC, id",
            Self::Smallest => "size, id",
            Self::Game => "game COLLATE NOCASE, created DESC, id",
            Self::GameDesc => "game COLLATE NOCASE DESC, created DESC, id",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Query {
    /// Procurado no nome do arquivo, jogo, codec e resolução (`1920x1080`).
    pub text: String,
    pub kind: Option<MediaKind>,
    pub game: Option<String>,
    /// Só vídeos: gravações, replays e editados.
    pub videos: bool,
    pub favorites: bool,
    pub min_duration: i64,
    pub since: i64,
    pub sort: Sort,
}

/// Migrações em ordem; a posição + 1 é a versão resultante do esquema.
const MIGRATIONS: &[&str] = &[
    "CREATE TABLE media (
        id INTEGER PRIMARY KEY,
        path TEXT NOT NULL UNIQUE,
        name TEXT NOT NULL,
        kind TEXT NOT NULL,
        game TEXT NOT NULL,
        created INTEGER NOT NULL,
        duration INTEGER NOT NULL DEFAULT 0,
        codec TEXT NOT NULL DEFAULT '',
        width INTEGER NOT NULL DEFAULT 0,
        height INTEGER NOT NULL DEFAULT 0,
        fps REAL NOT NULL DEFAULT 0,
        size INTEGER NOT NULL DEFAULT 0,
        favorite INTEGER NOT NULL DEFAULT 0
    );
    CREATE INDEX media_created ON media(created);
    CREATE INDEX media_game ON media(game);",
    "ALTER TABLE media ADD COLUMN protected INTEGER NOT NULL DEFAULT 0;",
];

const EXTENSIONS: &[&str] = &["mp4", "mkv", "mov", "webm", "gif", "png", "jpg", "jpeg", "webp"];

pub struct Library {
    db: Connection,
    thumbs: PathBuf,
}

fn migrate(db: &mut Connection) -> Result<()> {
    let version: usize = db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?.max(0) as usize;
    if version > MIGRATIONS.len() {
        bail!("a biblioteca foi criada por uma versão mais nova do RustClipper");
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let tx = db.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}

fn row(r: &Row) -> rusqlite::Result<Item> {
    Ok(Item {
        id: r.get("id")?,
        path: PathBuf::from(r.get::<_, String>("path")?),
        kind: MediaKind::parse(&r.get::<_, String>("kind")?).unwrap_or(MediaKind::Recording),
        game: r.get("game")?,
        created: r.get("created")?,
        duration: r.get("duration")?,
        codec: r.get("codec")?,
        width: r.get("width")?,
        height: r.get("height")?,
        fps: r.get("fps")?,
        size: r.get::<_, i64>("size")? as u64,
        favorite: r.get("favorite")?,
        protected: r.get("protected")?,
    })
}

fn text(p: &Path) -> Result<&str> {
    p.to_str().with_context(|| format!("nome de arquivo sem codificação válida: {}", p.display()))
}

fn is_partial(name: &str) -> bool {
    name.contains(".rcpart.")
}

/// Resultado de uma exclusão em lote.
#[derive(Debug, Default)]
pub struct Removal {
    pub permanent: bool,
    pub deleted: usize,
    pub freed: u64,
    pub protected: usize,
    pub failed: Vec<(Option<Item>, String)>,
    /// Algum arquivo saiu do disco e continua no índice; falta reindexar.
    pub stale: bool,
}

impl Library {
    pub fn open(db_path: &Path, thumbs: &Path) -> Result<Self> {
        if let Some(d) = db_path.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::create_dir_all(thumbs)?;
        let connect = || -> Result<Connection> {
            let mut db = Connection::open(db_path)?;
            db.busy_timeout(std::time::Duration::from_secs(5))?;
            db.pragma_update(None, "journal_mode", "WAL")?;
            db.pragma_update(None, "synchronous", "NORMAL")?;
            migrate(&mut db)?;
            Ok(db)
        };
        let db = match connect() {
            Ok(db) => db,
            Err(e) if is_corrupt(&e) => {
                // O índice é descartável; guarda o antigo e recomeça.
                tracing::error!("biblioteca corrompida, recriando: {e:#}");
                std::fs::rename(db_path, db_path.with_extension("corrompido"))?;
                for suffix in ["-wal", "-shm"] {
                    let mut p = db_path.as_os_str().to_owned();
                    p.push(suffix);
                    let _ = std::fs::remove_file(p);
                }
                connect()?
            }
            Err(e) => return Err(e),
        };
        Ok(Self { db, thumbs: thumbs.into() })
    }

    /// Registra um arquivo recém-criado ou atualiza um existente, preservando
    /// favorito e proteção.
    pub fn add(&self, path: &Path, kind: MediaKind, game: &str, info: &MediaInfo) -> Result<i64> {
        let meta = std::fs::metadata(path)?;
        let created = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs() as i64);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        Ok(self.db.query_row(
            "INSERT INTO media (path,name,kind,game,created,duration,codec,width,height,fps,size)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
             ON CONFLICT(path) DO UPDATE SET name=?2, kind=?3, game=?4, created=?5, duration=?6,
                codec=?7, width=?8, height=?9, fps=?10, size=?11
             RETURNING id",
            params![
                text(path)?,
                name,
                kind.as_str(),
                game,
                created,
                info.duration,
                info.video_codec.as_deref().unwrap_or_default(),
                info.width,
                info.height,
                info.fps,
                meta.len() as i64
            ],
            |r| r.get(0),
        )?)
    }

    fn filter(q: &Query) -> (String, Vec<rusqlite::types::Value>) {
        let mut sql = String::from(" WHERE 1");
        let mut args: Vec<rusqlite::types::Value> = vec![];
        for word in q.text.split_whitespace() {
            let escaped = word.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_");
            args.push(format!("%{escaped}%").into());
            let n = args.len();
            sql += &format!(
                " AND (name LIKE ?{n} ESCAPE '\\' OR game LIKE ?{n} ESCAPE '\\' OR codec LIKE ?{n} ESCAPE '\\'
                 OR width || 'x' || height LIKE ?{n} ESCAPE '\\')"
            );
        }
        if let Some(k) = q.kind {
            args.push(k.as_str().to_string().into());
            sql += &format!(" AND kind = ?{}", args.len());
        }
        if q.videos {
            sql += " AND kind IN ('recording','replay','edited')";
        }
        if let Some(g) = &q.game {
            args.push(g.clone().into());
            sql += &format!(" AND game = ?{}", args.len());
        }
        if q.favorites {
            sql += " AND favorite";
        }
        if q.min_duration > 0 {
            args.push(q.min_duration.into());
            sql += &format!(" AND duration >= ?{}", args.len());
        }
        if q.since > 0 {
            args.push(q.since.into());
            sql += &format!(" AND created >= ?{}", args.len());
        }
        (sql, args)
    }

    pub fn count(&self, q: &Query) -> Result<usize> {
        let (sql, args) = Self::filter(q);
        let n: i64 =
            self.db.query_row(&format!("SELECT count(*) FROM media{sql}"), params_from_iter(args), |r| {
                r.get(0)
            })?;
        Ok(n as usize)
    }

    /// Uma página de resultados; a galeria só pede o que está visível.
    pub fn list(&self, q: &Query, offset: usize, limit: usize) -> Result<Vec<Item>> {
        let (sql, args) = Self::filter(q);
        let sql = format!("SELECT * FROM media{sql} ORDER BY {} LIMIT {limit} OFFSET {offset}", q.sort.sql());
        let mut st = self.db.prepare_cached(&sql)?;
        let items = st.query_map(params_from_iter(args), row)?.collect::<rusqlite::Result<_>>()?;
        Ok(items)
    }

    pub fn get(&self, id: i64) -> Result<Option<Item>> {
        Ok(self.db.query_row("SELECT * FROM media WHERE id=?1", [id], row).optional()?)
    }

    fn need(&self, id: i64) -> Result<Item> {
        self.get(id)?.context("o arquivo não está mais na biblioteca")
    }

    pub fn by_path(&self, path: &Path) -> Result<Option<Item>> {
        let p = path.to_string_lossy();
        Ok(self.db.query_row("SELECT * FROM media WHERE path=?1", [p], row).optional()?)
    }

    pub fn games(&self) -> Result<Vec<(String, usize)>> {
        let mut st =
            self.db.prepare("SELECT game, count(*) FROM media GROUP BY game ORDER BY game COLLATE NOCASE")?;
        let v = st
            .query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as usize)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    pub fn total_size(&self) -> Result<u64> {
        Ok(self.db.query_row("SELECT coalesce(sum(size),0) FROM media", [], |r| r.get::<_, i64>(0))? as u64)
    }

    pub fn set_favorite(&self, id: i64, on: bool) -> Result<()> {
        self.db.execute("UPDATE media SET favorite=?2 WHERE id=?1", params![id, on])?;
        Ok(())
    }
    pub fn set_protected(&self, id: i64, on: bool) -> Result<()> {
        self.db.execute("UPDATE media SET protected=?2 WHERE id=?1", params![id, on])?;
        Ok(())
    }

    fn relocate(&self, item: &Item, target: &Path) -> Result<PathBuf> {
        if target.exists() {
            bail!(
                "já existe um arquivo chamado {}",
                target.file_name().unwrap_or_default().to_string_lossy()
            );
        }
        rustclipper_media::mux::move_file(&item.path, target)?;
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        self.db.execute(
            "UPDATE media SET path=?2, name=?3 WHERE id=?1",
            params![item.id, text(target)?, name],
        )?;
        Ok(target.into())
    }

    /// Renomeia mantendo a extensão e a pasta.
    pub fn rename(&self, id: i64, stem: &str) -> Result<PathBuf> {
        let item = self.need(id)?;
        let ext = item.path.extension().unwrap_or_default().to_string_lossy().into_owned();
        let target = item.path.with_file_name(format!("{}.{ext}", sanitize(stem)));
        if target == item.path {
            return Ok(target);
        }
        self.relocate(&item, &target)
    }

    pub fn move_to(&self, id: i64, dir: &Path) -> Result<PathBuf> {
        let item = self.need(id)?;
        std::fs::create_dir_all(dir)?;
        self.relocate(&item, &dir.join(item.path.file_name().context("nome")?))
    }

    /// Aponta um item para o novo lugar de um arquivo movido ou renomeado por
    /// fora, preservando favorito e proteção.
    pub fn relink(&self, id: i64, path: &Path) -> Result<Item> {
        let item = self.need(id)?;
        anyhow::ensure!(path.is_file(), "{} não é um arquivo", path.display());
        let tx = self.db.unchecked_transaction()?;
        // A busca por arquivos novos pode ter criado outro registro para ele.
        if let Some(other) = self.by_path(path)?.filter(|o| o.id != id) {
            self.forget(other.id)?;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        self.db
            .execute("UPDATE media SET path=?2, name=?3 WHERE id=?1", params![item.id, text(path)?, name])?;
        tx.commit()?;
        self.need(id)
    }

    /// Envia para a lixeira ou, se pedido, apaga de vez.
    pub fn delete(&self, id: i64, permanent: bool) -> Result<()> {
        let item = self.need(id)?;
        if item.protected {
            bail!("{} está protegido", item.file_name());
        }
        self.remove(&item, permanent)?;
        self.forget(id)
    }

    /// Só o arquivo. Um link simbólico é removido sem tocar no destino, e uma
    /// pasta nunca é apagada.
    fn remove(&self, item: &Item, permanent: bool) -> Result<()> {
        let meta = match std::fs::symlink_metadata(&item.path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        if meta.is_dir() {
            bail!("{} é uma pasta", item.path.display());
        }
        if permanent {
            std::fs::remove_file(&item.path)?;
        } else {
            trash::delete(&item.path).map_err(|e| anyhow::anyhow!("lixeira: {e}"))?;
        }
        Ok(())
    }

    /// Exclui vários itens; a falha de um não impede os outros. O registro só
    /// sai do índice depois do arquivo.
    pub fn delete_all(&self, ids: &[i64], permanent: bool) -> Removal {
        let mut out = Removal { permanent, ..Default::default() };
        for &id in ids {
            let item = match self.get(id) {
                Ok(Some(i)) => i,
                Ok(None) => continue,
                Err(e) => {
                    out.failed.push((None, format!("{e:#}")));
                    continue;
                }
            };
            if item.protected {
                out.protected += 1;
                continue;
            }
            if let Err(e) = self.remove(&item, permanent) {
                tracing::warn!(path = %item.path.display(), permanent, "não excluído: {e:#}");
                out.failed.push((Some(item), format!("{e:#}")));
                continue;
            }
            out.deleted += 1;
            out.freed += item.size;
            if let Err(e) = self.forget(id) {
                tracing::error!(path = %item.path.display(), "excluído, mas ainda no índice: {e:#}");
                out.stale = true;
            }
        }
        out
    }

    fn forget(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM media WHERE id=?1", [id])?;
        let _ = std::fs::remove_file(self.thumbnail_path(id));
        Ok(())
    }

    /// Sincroniza com as pastas: inclui arquivos novos e esquece os que
    /// sumiram. `root` inacessível não apaga nada do índice.
    pub fn reindex(&self, root: &Path) -> Result<(usize, usize)> {
        // Vídeos indexados sem duração são lidos de novo: a leitura pode ter
        // falhado quando o arquivo ainda não estava pronto.
        let mut st = self.db.prepare(
            "SELECT id, path, size,
                    kind IN ('recording','replay','edited') AND (duration <= 0 OR width <= 0) FROM media",
        )?;
        let known: Vec<(i64, String, i64, bool)> = st
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut removed = 0;
        let mut incomplete: HashSet<PathBuf> = HashSet::new();
        let mut seen: HashSet<PathBuf> = HashSet::new();
        for (id, path, size, unread) in known {
            let p = PathBuf::from(path);
            match std::fs::metadata(&p) {
                Ok(m) if m.len() as i64 == size => {
                    if unread {
                        incomplete.insert(p);
                    } else {
                        seen.insert(p);
                    }
                }
                Ok(_) => {}
                // Só esquece quando a pasta raiz existe; um disco desconectado
                // não pode apagar favoritos e proteções.
                Err(e)
                    if e.kind() == std::io::ErrorKind::NotFound
                        && (!p.starts_with(root) || root.is_dir()) =>
                {
                    if p.parent().is_some_and(Path::is_dir) || p.starts_with(root) {
                        self.forget(id)?;
                        removed += 1;
                    }
                }
                Err(_) => {}
            }
        }
        let mut added = 0;
        for game in dirs(root) {
            let title = game.file_name().unwrap_or_default().to_string_lossy().into_owned();
            for sub in dirs(&game) {
                let Some(kind) =
                    MediaKind::from_folder(&sub.file_name().unwrap_or_default().to_string_lossy())
                else {
                    continue;
                };
                for f in std::fs::read_dir(&sub).into_iter().flatten().flatten() {
                    let p = f.path();
                    let ext = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                    let empty = f.metadata().map(|m| m.len() == 0).unwrap_or(true);
                    if seen.contains(&p)
                        || empty
                        || is_partial(&f.file_name().to_string_lossy())
                        || !EXTENSIONS.contains(&ext.as_str())
                    {
                        continue;
                    }
                    let info = match info::read(&p) {
                        Ok(i) => i,
                        Err(_) if incomplete.contains(&p) => continue,
                        Err(e) => {
                            tracing::warn!(path = %p.display(), "indexado sem metadados: {e:#}");
                            MediaInfo::default()
                        }
                    };
                    if info.duration <= 0 && incomplete.contains(&p) {
                        continue;
                    }
                    match self.add(&p, kind, &title, &info) {
                        Ok(_) => added += 1,
                        Err(e) => tracing::warn!(path = %p.display(), "não indexado: {e:#}"),
                    }
                }
            }
        }
        Ok((added, removed))
    }

    pub fn thumbnail_path(&self, id: i64) -> PathBuf {
        self.thumbs.join(format!("{id}.jpg"))
    }

    /// Itens que a limpeza automática removeria para respeitar o limite: os
    /// mais antigos que não são favoritos nem protegidos.
    pub fn over_limit(&self, limit: u64) -> Result<Vec<Item>> {
        let mut total = self.total_size()?;
        let mut st = self
            .db
            .prepare("SELECT * FROM media WHERE NOT favorite AND NOT protected ORDER BY created, id")?;
        let mut out = vec![];
        for item in st.query_map([], row)? {
            if total <= limit {
                break;
            }
            let item = item?;
            total = total.saturating_sub(item.size);
            out.push(item);
        }
        Ok(out)
    }
}

/// Gera a miniatura de um vídeo ou imagem a partir de um único keyframe.
pub fn make_thumbnail(source: &Path, duration: i64, out: &Path) -> Result<()> {
    use rustclipper_core::settings::ImageFormat;
    let mut g = rustclipper_media::frames::Grabber::open(source, 480)?;
    let frame = g.at(duration / 5, false).or_else(|_| g.at(0, false))?;
    let tmp = out.with_extension("tmp");
    rustclipper_media::screenshot::save_frame(&frame, ImageFormat::Jpeg, 82, &tmp)?;
    std::fs::rename(&tmp, out)?;
    Ok(())
}

fn dirs(p: &Path) -> Vec<PathBuf> {
    let it = std::fs::read_dir(p).into_iter().flatten().flatten();
    it.filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect()
}

fn is_corrupt(e: &anyhow::Error) -> bool {
    use rusqlite::ErrorCode::{DatabaseCorrupt, NotADatabase};
    e.downcast_ref::<rusqlite::Error>()
        .and_then(|e| e.sqlite_error_code())
        .is_some_and(|c| matches!(c, DatabaseCorrupt | NotADatabase))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lib(dir: &Path) -> Library {
        Library::open(&dir.join("db.sqlite3"), &dir.join("thumbs")).unwrap()
    }
    fn file(root: &Path, game: &str, kind: MediaKind, name: &str, size: usize) -> PathBuf {
        let d = root.join(game).join(kind.folder());
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join(name);
        std::fs::write(&p, vec![1u8; size]).unwrap();
        p
    }
    fn info(secs: i64) -> MediaInfo {
        MediaInfo {
            duration: secs * 1_000_000_000,
            width: 1920,
            height: 1080,
            fps: 60.0,
            video_codec: Some("H.264".into()),
            audio: vec![],
        }
    }

    #[test]
    fn search_sort_and_flags() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("v");
        let l = lib(dir.path());
        let a = l
            .add(
                &file(&root, "Ação 100%", MediaKind::Replay, "um_dois.mp4", 10),
                MediaKind::Replay,
                "Ação 100%",
                &info(30),
            )
            .unwrap();
        let b = l
            .add(
                &file(&root, "Outro", MediaKind::Recording, "umXdois.mkv", 99),
                MediaKind::Recording,
                "Outro",
                &info(300),
            )
            .unwrap();
        let find = |q: Query| l.list(&q, 0, 50).unwrap().iter().map(|i| i.id).collect::<Vec<_>>();
        let t = |s: &str| Query { text: s.into(), ..Default::default() };
        assert_eq!(find(t("um_dois")), [a], "curingas do SQL são literais");
        assert_eq!(find(t("100%")), [a]);
        assert_eq!(find(t("1920x1080 outro")), [b]);
        assert_eq!(find(Query { sort: Sort::Largest, ..Default::default() }), [b, a]);
        // As duas direções de cada campo são exatamente inversas.
        for (field, up, down) in Sort::FIELDS {
            let mut v = find(Query { sort: up, ..Default::default() });
            v.reverse();
            assert_eq!(v, find(Query { sort: down, ..Default::default() }), "{field}");
        }
        let shot = file(&root, "Outro", MediaKind::Screenshot, "tela.png", 1);
        let shot = l.add(&shot, MediaKind::Screenshot, "Outro", &info(0)).unwrap();
        assert!(!find(Query { videos: true, ..Default::default() }).contains(&shot));
        assert_eq!(l.by_path(&root.join("Outro/Screenshots/tela.png")).unwrap().unwrap().id, shot);
        l.forget(shot).unwrap();
        assert_eq!(find(Query { min_duration: 60_000_000_000, ..Default::default() }), [b]);
        l.set_favorite(a, true).unwrap();
        assert_eq!(find(Query { favorites: true, ..Default::default() }), [a]);
        assert_eq!(l.total_size().unwrap(), 109);
        assert_eq!(
            l.over_limit(20).unwrap().iter().map(|i| i.id).collect::<Vec<_>>(),
            [b],
            "favorito é preservado"
        );
        l.set_protected(b, true).unwrap();
        assert!(l.delete(b, true).is_err());
        assert!(l.over_limit(0).unwrap().is_empty());
    }

    #[test]
    fn rename_never_overwrites_or_escapes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("v");
        let l = lib(dir.path());
        let p = file(&root, "J", MediaKind::Replay, "a.mp4", 5);
        file(&root, "J", MediaKind::Replay, "b.mp4", 7);
        let id = l.add(&p, MediaKind::Replay, "J", &info(1)).unwrap();
        assert!(l.rename(id, "b").is_err());
        let n = l.rename(id, "../../fora").unwrap();
        assert_eq!(n.parent(), p.parent());
        assert!(n.exists() && !p.exists());
        assert_eq!(l.get(id).unwrap().unwrap().path, n);
    }

    #[test]
    fn index_can_be_rebuilt_and_missing_files_are_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        rustclipper_media::init().unwrap();
        let root = dir.path().join("v");
        let p = file(&root, "Jogo", MediaKind::Screenshot, "x.png", 5);
        file(&root, "Jogo", MediaKind::Recording, "x.rcpart.mkv", 5);
        file(&root, "Jogo", MediaKind::Recording, "reservado.mp4", 0);
        file(&root, "Jogo", MediaKind::Recording, "notas.txt", 5);
        std::fs::write(dir.path().join("db.sqlite3"), b"isto nao e um banco de dados sqlite, nem de longe")
            .unwrap();
        let l = lib(dir.path());
        assert_eq!(l.reindex(&root).unwrap(), (1, 0));
        assert_eq!(l.reindex(&root).unwrap(), (0, 0));
        std::fs::rename(&root, dir.path().join("desconectado")).unwrap();
        assert_eq!(l.reindex(&root).unwrap(), (0, 0), "unidade ausente não apaga o índice");
        std::fs::rename(dir.path().join("desconectado"), &root).unwrap();
        std::fs::remove_file(p).unwrap();
        assert_eq!(l.reindex(&root).unwrap(), (0, 1));
    }

    #[test]
    fn deletion_is_reported_item_by_item() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("v");
        let l = lib(dir.path());
        let add = |name: &str, size| {
            let p = file(&root, "J", MediaKind::Recording, name, size);
            (l.add(&p, MediaKind::Recording, "J", &info(1)).unwrap(), p)
        };
        let (a, pa) = add("a.mp4", 10);
        let (b, pb) = add("b.mp4", 20);
        let (gone, pg) = add("sumiu.mp4", 5);
        std::fs::remove_file(pg).unwrap();
        // No lugar do arquivo há uma pasta com conteúdo: nada recursivo.
        let (d, pd) = add("pasta.mp4", 7);
        std::fs::remove_file(&pd).unwrap();
        std::fs::create_dir(&pd).unwrap();
        std::fs::write(pd.join("dentro"), b"x").unwrap();
        l.set_protected(b, true).unwrap();
        std::fs::write(l.thumbnail_path(a), b"x").unwrap();

        let r = l.delete_all(&[a, b, gone, d, 999], true);
        assert_eq!((r.deleted, r.protected, r.failed.len(), r.stale), (2, 1, 1, false));
        assert!(!pa.exists() && pb.exists() && pd.join("dentro").exists());
        assert!(!l.thumbnail_path(a).exists());
        assert!(l.get(a).unwrap().is_none() && l.get(gone).unwrap().is_none());
        // O que falhou continua no índice.
        assert!(l.get(d).unwrap().is_some() && l.get(b).unwrap().unwrap().protected);
    }

    #[cfg(unix)]
    #[test]
    fn deleting_a_link_keeps_its_target() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("v");
        let l = lib(dir.path());
        let target = dir.path().join("original.mp4");
        std::fs::write(&target, b"abc").unwrap();
        let link = file(&root, "J", MediaKind::Replay, "link.mp4", 1);
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let id = l.add(&link, MediaKind::Replay, "J", &info(1)).unwrap();
        assert_eq!(l.delete_all(&[id], true).deleted, 1);
        assert!(target.exists() && std::fs::symlink_metadata(&link).is_err());
    }

    #[test]
    fn a_moved_file_can_be_found_again() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("v");
        let l = lib(dir.path());
        let p = file(&root, "J", MediaKind::Replay, "a.mp4", 5);
        let id = l.add(&p, MediaKind::Replay, "J", &info(1)).unwrap();
        l.set_favorite(id, true).unwrap();
        let new = p.with_file_name("ação nova.mp4");
        std::fs::rename(&p, &new).unwrap();
        // O arquivo já tinha sido reencontrado como se fosse outro.
        l.add(&new, MediaKind::Replay, "J", &info(1)).unwrap();
        let i = l.relink(id, &new).unwrap();
        assert!(i.favorite && i.path == new);
        assert_eq!(l.count(&Query::default()).unwrap(), 1);
        assert!(l.relink(id, &root).is_err());
    }

    #[test]
    fn migrates_old_databases_keeping_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.sqlite3");
        let db = Connection::open(&path).unwrap();
        db.execute_batch(MIGRATIONS[0]).unwrap();
        db.pragma_update(None, "user_version", 1).unwrap();
        db.execute(
            "INSERT INTO media (path,name,kind,game,created,favorite) VALUES ('/a','a','replay','J',1,1)",
            [],
        )
        .unwrap();
        drop(db);
        let l = lib(dir.path());
        let i = &l.list(&Query::default(), 0, 9).unwrap()[0];
        assert!(i.favorite && !i.protected);
    }

    #[test]
    fn thousands_of_items_page_quickly() {
        let dir = tempfile::tempdir().unwrap();
        let mut l = lib(dir.path());
        let tx = l.db.transaction().unwrap();
        for i in 0..20_000 {
            tx.execute(
                "INSERT INTO media (path,name,kind,game,created,size) VALUES (?1,?1,'replay',?2,?3,1)",
                params![format!("/v/{i}.mp4"), format!("Jogo {}", i % 40), i],
            )
            .unwrap();
        }
        tx.commit().unwrap();
        let t = std::time::Instant::now();
        let q = Query { text: "19".into(), ..Default::default() };
        assert!(l.count(&q).unwrap() > 100);
        assert_eq!(l.list(&q, 0, 60).unwrap().len(), 60);
        assert!(t.elapsed().as_millis() < 500, "{:?}", t.elapsed());
    }
}

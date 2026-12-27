//! Buffer circular do Instant Replay.
//!
//! O histórico é uma fila de *segmentos*. Cada segmento começa em um keyframe
//! e contém todos os pacotes (vídeo e áudio) recebidos até o próximo. O
//! descarte acontece por segmento inteiro, portanto o começo do histórico é
//! sempre decodificável. Os dados são compartilhados: um salvamento guarda
//! referências (`Arc`) e o descarte só libera memória ou disco quando ninguém
//! mais usa o segmento.
//!
//! Segmentos fechados podem ser transferidos para arquivos de cache por uma
//! thread própria (`Spiller`), sem bloquear quem entrega os pacotes.

use crate::packet::{Packet, SECOND, StreamInfo, TrackKind};
use crate::settings::ReplayStorage;
use bytes::Bytes;
use crossbeam_channel::{Sender, TrySendError, bounded};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[derive(Debug, Clone)]
pub struct Policy {
    pub duration: i64,
    pub storage: ReplayStorage,
    pub ram_limit: u64,
    pub disk_limit: u64,
}

/// Arquivo de cache de um segmento; é apagado quando a última referência some.
#[derive(Debug)]
struct SegmentFile {
    path: PathBuf,
    bytes: u64,
    disk_used: Arc<AtomicU64>,
}

impl Drop for SegmentFile {
    fn drop(&mut self) {
        self.disk_used.fetch_sub(self.bytes, Ordering::Relaxed);
        if let Err(e) = std::fs::remove_file(&self.path) {
            tracing::warn!(path = %self.path.display(), "removendo segmento: {e}");
        }
    }
}

#[derive(Debug, Clone)]
enum Body {
    Ram(Arc<Vec<Packet>>),
    /// Metadados em RAM (com `data` vazio) e conteúdo no arquivo, em ordem.
    Disk { meta: Arc<Vec<(Packet, usize)>>, file: Arc<SegmentFile> },
}

/// Segmento fechado.
#[derive(Debug)]
pub struct Segment {
    pub info: Arc<StreamInfo>,
    pub start: i64,
    pub end: i64,
    pub bytes: u64,
    body: Mutex<Body>,
    spilling: AtomicBool,
}

impl Segment {
    pub fn on_disk(&self) -> bool {
        matches!(*self.body.lock(), Body::Disk { .. })
    }

    /// Pacotes do segmento, lendo do disco quando necessário.
    pub fn packets(&self) -> std::io::Result<Vec<Packet>> {
        // Clona só a referência; a leitura acontece sem segurar a trava.
        let body = self.body.lock().clone();
        match body {
            Body::Ram(p) => Ok(p.as_ref().clone()),
            Body::Disk { meta, file } => {
                let mut raw = Vec::with_capacity(self.bytes as usize);
                File::open(&file.path)?.read_to_end(&mut raw)?;
                let raw = Bytes::from(raw);
                let mut at = 0;
                meta.iter()
                    .map(|(p, len)| {
                        if at + len > raw.len() {
                            return Err(std::io::Error::other("segmento de replay truncado"));
                        }
                        let mut p = p.clone();
                        p.data = raw.slice(at..at + len);
                        at += len;
                        Ok(p)
                    })
                    .collect()
            }
        }
    }
}

/// Trecho pronto para multiplexar. Todos os segmentos têm o mesmo `StreamInfo`.
#[derive(Debug, Clone)]
pub struct Clip {
    pub info: Arc<StreamInfo>,
    segments: Vec<Arc<Segment>>,
    /// Início efetivo (keyframe) e início pedido.
    pub start: i64,
    pub wanted_start: i64,
    pub end: i64,
}

impl Clip {
    pub fn duration(&self) -> i64 {
        self.end - self.start
    }

    /// Entrega os pacotes em ordem de chegada com os timestamps iniciando em
    /// zero. O áudio anterior ao primeiro keyframe e tudo posterior ao fim são
    /// descartados.
    pub fn for_each<E: From<std::io::Error>>(
        &self,
        mut f: impl FnMut(Packet) -> Result<(), E>,
    ) -> Result<(), E> {
        for seg in &self.segments {
            for mut p in seg.packets()? {
                let inside = match p.kind {
                    TrackKind::Video => seg.start >= self.start && p.pts >= self.start,
                    TrackKind::Audio => p.pts >= self.start,
                };
                if !inside || p.pts >= self.end {
                    continue;
                }
                p.pts -= self.start;
                p.dts -= self.start;
                f(p)?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Usage {
    pub available: i64,
    pub ram_bytes: u64,
    pub disk_bytes: u64,
    pub segments: usize,
    /// Verdadeiro quando um limite configurado impediu guardar a duração toda.
    pub limited: bool,
}

struct Spiller {
    tx: Sender<Arc<Segment>>,
    dir: PathBuf,
    disk_used: Arc<AtomicU64>,
    failed: Arc<AtomicBool>,
}

impl Spiller {
    fn new(dir: PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let (tx, rx) = bounded::<Arc<Segment>>(16);
        let disk_used = Arc::new(AtomicU64::new(0));
        let failed = Arc::new(AtomicBool::new(false));
        let (d, used, fail) = (dir.clone(), disk_used.clone(), failed.clone());
        std::thread::Builder::new().name("replay-cache".into()).spawn(move || {
            let mut n = 0u64;
            for seg in rx {
                // Só o buffer e esta fila seguram o segmento: já foi descartado.
                if Arc::strong_count(&seg) == 1 {
                    continue;
                }
                n += 1;
                match write_segment(&d.join(format!("{n:08}.seg")), &seg, &used) {
                    Ok(()) => fail.store(false, Ordering::Relaxed),
                    Err(e) => {
                        tracing::error!("gravando cache de replay: {e}");
                        fail.store(true, Ordering::Relaxed);
                        // Permanece em RAM; uma nova tentativa é possível.
                        seg.spilling.store(false, Ordering::Release);
                    }
                }
            }
        })?;
        Ok(Self { tx, dir, disk_used, failed })
    }
}

fn write_segment(path: &Path, seg: &Segment, used: &Arc<AtomicU64>) -> std::io::Result<()> {
    let Body::Ram(packets) = seg.body.lock().clone() else { return Ok(()) };
    let write = || -> std::io::Result<()> {
        let mut w = BufWriter::with_capacity(1 << 20, File::create(path)?);
        for p in packets.iter() {
            w.write_all(&p.data)?;
        }
        w.flush()
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(path);
        return Err(e);
    }
    let meta = packets
        .iter()
        .map(|p| (Packet { data: Bytes::new(), ..p.clone() }, p.data.len()))
        .collect();
    used.fetch_add(seg.bytes, Ordering::Relaxed);
    let file = Arc::new(SegmentFile { path: path.into(), bytes: seg.bytes, disk_used: used.clone() });
    *seg.body.lock() = Body::Disk { meta: Arc::new(meta), file };
    Ok(())
}

impl Drop for Spiller {
    fn drop(&mut self) {
        // Só tem efeito se nenhum salvamento ainda usa arquivos da pasta.
        let _ = std::fs::remove_dir(&self.dir);
    }
}

pub struct ReplayBuffer {
    policy: Policy,
    info: Option<Arc<StreamInfo>>,
    segments: VecDeque<Arc<Segment>>,
    open: Vec<Packet>,
    open_bytes: u64,
    last_end: i64,
    limited: bool,
    spiller: Option<Spiller>,
}

impl ReplayBuffer {
    /// `cache_dir` deve ser exclusiva deste buffer.
    pub fn new(policy: Policy, cache_dir: &Path) -> std::io::Result<Self> {
        let spiller = match policy.storage {
            ReplayStorage::Ram => None,
            _ => Some(Spiller::new(cache_dir.to_path_buf())?),
        };
        Ok(Self {
            policy,
            info: None,
            segments: VecDeque::new(),
            open: Vec::new(),
            open_bytes: 0,
            last_end: 0,
            limited: false,
            spiller,
        })
    }

    pub fn set_duration(&mut self, duration: i64) {
        self.policy.duration = duration;
        self.trim();
    }

    /// Troca os parâmetros do fluxo, preservando o histórico anterior.
    pub fn set_info(&mut self, info: Arc<StreamInfo>) {
        if self.info.as_ref() != Some(&info) {
            self.close_open();
            self.info = Some(info);
        }
    }

    /// Formato atual do fluxo, quando já conhecido.
    pub fn info(&self) -> Option<Arc<StreamInfo>> {
        self.info.clone()
    }

    pub fn push(&mut self, p: Packet) {
        if self.info.is_none() {
            return;
        }
        if p.kind == TrackKind::Video && p.keyframe {
            self.close_open();
        } else if self.open.is_empty() {
            // Nada é decodificável antes do primeiro keyframe.
            return;
        }
        if p.kind == TrackKind::Video {
            self.last_end = self.last_end.max(p.end());
        }
        self.open_bytes += p.data.len() as u64;
        self.open.push(p);
        self.trim();
    }

    fn close_open(&mut self) {
        let Some(seg) = self.take_open_segment() else { return };
        self.open.clear();
        self.open_bytes = 0;
        self.segments.push_back(Arc::new(seg));
        self.schedule_spill();
    }

    fn take_open_segment(&self) -> Option<Segment> {
        let video = || self.open.iter().filter(|p| p.kind == TrackKind::Video);
        Some(Segment {
            info: self.info.clone()?,
            start: self.open.first()?.pts,
            end: video().map(Packet::end).max()?,
            bytes: self.open_bytes,
            // Clonar pacotes copia apenas as referências aos dados.
            body: Mutex::new(Body::Ram(Arc::new(self.open.clone()))),
            spilling: AtomicBool::new(false),
        })
    }

    fn schedule_spill(&mut self) {
        let Some(sp) = &self.spiller else { return };
        let keep_in_ram = match self.policy.storage {
            ReplayStorage::Disk => 0,
            _ => self.policy.ram_limit,
        };
        let mut ram = 0u64;
        // Do mais novo para o mais antigo: os recentes ficam em RAM.
        for seg in self.segments.iter().rev() {
            if seg.on_disk() {
                continue;
            }
            ram += seg.bytes;
            if ram > keep_in_ram && !seg.spilling.swap(true, Ordering::AcqRel) {
                if let Err(TrySendError::Full(s) | TrySendError::Disconnected(s)) =
                    sp.tx.try_send(seg.clone())
                {
                    s.spilling.store(false, Ordering::Release);
                    break;
                }
            }
        }
    }

    fn trim(&mut self) {
        let horizon = self.last_end - self.policy.duration;
        // Mantém o segmento que contém o horizonte e mais um, porque o áudio
        // do início pode ter chegado antes do keyframe correspondente.
        while self.segments.len() > 2 && self.segments[2].start <= horizon {
            self.segments.pop_front();
        }
        let hard = match self.policy.storage {
            ReplayStorage::Ram => self.policy.ram_limit,
            ReplayStorage::Disk => self.policy.disk_limit,
            ReplayStorage::Hybrid => self.policy.ram_limit + self.policy.disk_limit,
        };
        let mut total: u64 = self.segments.iter().map(|s| s.bytes).sum::<u64>() + self.open_bytes;
        if total > hard {
            while total > hard && self.segments.len() > 1 {
                total -= self.segments.pop_front().map_or(0, |s| s.bytes);
            }
            self.limited = true;
        } else if self.usage_available() >= self.policy.duration {
            self.limited = false;
        }
    }

    fn usage_available(&self) -> i64 {
        let start = self.segments.front().map(|s| s.start).or(self.open.first().map(|p| p.pts));
        start.map_or(0, |s| (self.last_end - s).max(0))
    }

    pub fn usage(&self) -> Usage {
        let ram = self.segments.iter().filter(|s| !s.on_disk()).map(|s| s.bytes).sum::<u64>();
        Usage {
            available: self.usage_available().min(self.policy.duration),
            ram_bytes: ram + self.open_bytes,
            disk_bytes: self.spiller.as_ref().map_or(0, |s| s.disk_used.load(Ordering::Relaxed)),
            segments: self.segments.len(),
            limited: self.limited || self.spiller.as_ref().is_some_and(|s| s.failed.load(Ordering::Relaxed)),
        }
    }

    /// Fim do último frame recebido; indica se o instante do comando já chegou.
    pub fn last_end(&self) -> i64 {
        self.last_end
    }

    /// Referencia os últimos `duration` ns até `end`. Devolve um clipe por
    /// época, do mais antigo para o mais novo, porque épocas diferentes não
    /// cabem no mesmo arquivo sem recodificar.
    pub fn snapshot(&self, duration: i64, end: i64) -> Vec<Clip> {
        let end = end.min(self.last_end);
        let wanted = end - duration;
        let mut all: Vec<Arc<Segment>> = self.segments.iter().cloned().collect();
        all.extend(self.take_open_segment().map(Arc::new));

        let mut clips: Vec<Clip> = Vec::new();
        for (i, seg) in all.iter().enumerate() {
            if seg.start >= end || seg.end <= wanted {
                continue;
            }
            let end = end.min(seg.end);
            match clips.last_mut() {
                Some(c) if c.info == seg.info => {
                    c.segments.push(seg.clone());
                    c.end = end;
                }
                _ => {
                    let mut segments = vec![];
                    if let Some(prev) = i.checked_sub(1).map(|p| &all[p])
                        && prev.info == seg.info
                    {
                        segments.push(prev.clone());
                    }
                    segments.push(seg.clone());
                    clips.push(Clip {
                        info: seg.info.clone(),
                        segments,
                        start: seg.start,
                        wanted_start: wanted.max(seg.start),
                        end,
                    });
                }
            }
        }
        // Sobras menores que meio segundo de uma época anterior não são úteis.
        let last = clips.len().saturating_sub(1);
        let mut i = 0;
        clips.retain(|c| {
            i += 1;
            i - 1 == last || c.duration() >= SECOND / 2
        });
        clips
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packet::TrackInfo;
    use proptest::prelude::*;

    const FRAME: i64 = SECOND / 10;

    fn info(tag: &str) -> Arc<StreamInfo> {
        Arc::new(StreamInfo {
            tracks: vec![TrackInfo { kind: TrackKind::Video, caps: tag.into(), title: "v".into() }],
            epoch: 0,
        })
    }
    fn policy(secs: i64, storage: ReplayStorage) -> Policy {
        Policy { duration: secs * SECOND, storage, ram_limit: 1 << 30, disk_limit: 1 << 30 }
    }
    fn video(n: i64, gop: i64, size: usize) -> Packet {
        Packet {
            track: 0,
            kind: TrackKind::Video,
            pts: n * FRAME,
            dts: n * FRAME,
            duration: FRAME,
            keyframe: n % gop == 0,
            data: Bytes::from(vec![n as u8; size]),
        }
    }
    fn audio(n: i64) -> Packet {
        Packet { track: 1, kind: TrackKind::Audio, keyframe: true, ..video(n, 1, 4) }
    }
    fn collect(c: &Clip) -> Vec<Packet> {
        let mut v = vec![];
        c.for_each::<std::io::Error>(|p| {
            v.push(p);
            Ok(())
        })
        .unwrap();
        v
    }
    fn buffer(p: Policy, dir: &Path) -> ReplayBuffer {
        let mut b = ReplayBuffer::new(p, &dir.join("ring")).unwrap();
        b.set_info(info("a"));
        b
    }

    #[test]
    fn keeps_the_requested_window_and_starts_on_a_keyframe() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = buffer(policy(15, ReplayStorage::Ram), dir.path());
        for n in 0..1000 {
            b.push(video(n, 10, 100));
            b.push(audio(n));
        }
        assert_eq!(b.usage().available, 15 * SECOND);
        assert!(b.usage().segments <= 19, "{:?}", b.usage());
        let clip = &b.snapshot(15 * SECOND, i64::MAX)[0];
        let p = collect(clip);
        let first = p.iter().find(|p| p.kind == TrackKind::Video).unwrap();
        assert!(first.keyframe && first.pts == 0);
        assert!(p.iter().all(|p| p.pts >= 0));
        assert!(clip.duration() >= 15 * SECOND && clip.duration() <= 16 * SECOND);
        assert_eq!(p.iter().filter(|p| p.kind == TrackKind::Audio).count() as i64, clip.duration() / FRAME);
    }

    #[test]
    fn short_history_returns_only_what_exists() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = buffer(policy(300, ReplayStorage::Ram), dir.path());
        assert!(b.snapshot(300 * SECOND, i64::MAX).is_empty());
        (0..400).for_each(|n| b.push(video(n, 10, 10)));
        assert_eq!(b.snapshot(300 * SECOND, i64::MAX)[0].duration(), 40 * SECOND);
    }

    #[test]
    fn stops_at_the_command_instant() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = buffer(policy(60, ReplayStorage::Ram), dir.path());
        (0..300).for_each(|n| b.push(video(n, 10, 10)));
        let c = &b.snapshot(5 * SECOND, 20 * SECOND)[0];
        assert_eq!((c.start, c.end), (15 * SECOND, 20 * SECOND));
        assert_eq!(collect(c).len(), 50);
    }

    #[test]
    fn audio_that_arrived_before_the_keyframe_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = buffer(policy(15, ReplayStorage::Ram), dir.path());
        // O codificador de vídeo atrasa 5 frames em relação ao áudio.
        for n in 0..600 {
            if n >= 5 {
                b.push(video(n - 5, 10, 10));
            }
            b.push(audio(n));
        }
        let c = &b.snapshot(15 * SECOND, i64::MAX)[0];
        let first = collect(c).into_iter().filter(|p| p.kind == TrackKind::Audio).map(|p| p.pts).min();
        assert_eq!(first, Some(0));
    }

    #[test]
    fn spills_to_disk_shares_segments_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let ring = dir.path().join("ring");
        let mut b = buffer(policy(20, ReplayStorage::Disk), dir.path());
        for n in 0..400 {
            b.push(video(n, 10, 1000));
            if n % 10 == 0 {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(b.usage().disk_bytes > 100_000, "{:?}", b.usage());
        let saves: Vec<Clip> = (0..10).map(|_| b.snapshot(20 * SECOND, i64::MAX).remove(0)).collect();
        // O buffer segue andando e descarta tudo o que os salvamentos usam.
        (400..1000).for_each(|n| b.push(video(n, 10, 1000)));
        for c in &saves {
            let p = collect(c);
            assert_eq!(p.len() as i64, c.duration() / FRAME);
            let base = c.start / FRAME;
            assert!(p.iter().all(|p| p.data.iter().all(|x| *x == (base + p.pts / FRAME) as u8)));
        }
        drop(saves);
        drop(b);
        std::thread::sleep(std::time::Duration::from_millis(200));
        let left = std::fs::read_dir(&ring).map(|d| d.count()).unwrap_or(0);
        assert_eq!(left, 0, "cache não foi limpo");
    }

    #[test]
    fn hybrid_keeps_recent_segments_in_ram() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = policy(60, ReplayStorage::Hybrid);
        p.ram_limit = 50_000;
        let mut b = buffer(p, dir.path());
        for n in 0..500 {
            b.push(video(n, 10, 1000));
            if n % 10 == 0 {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(b.segments.front().unwrap().on_disk());
        assert!(!b.segments.back().unwrap().on_disk());
        assert!(b.usage().ram_bytes <= 70_000);
        assert_eq!(collect(&b.snapshot(60 * SECOND, i64::MAX)[0]).len(), 500);
    }

    #[test]
    fn hard_limit_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = policy(60, ReplayStorage::Ram);
        p.ram_limit = 100_000;
        let mut b = buffer(p, dir.path());
        (0..500).for_each(|n| b.push(video(n, 10, 1000)));
        let u = b.usage();
        assert!(u.limited && u.ram_bytes <= 100_000 && u.available < 60 * SECOND);
    }

    #[test]
    fn parameter_change_splits_into_epochs() {
        let dir = tempfile::tempdir().unwrap();
        let mut b = buffer(policy(60, ReplayStorage::Ram), dir.path());
        (0..100).for_each(|n| b.push(video(n, 10, 10)));
        b.set_info(info("b"));
        (100..200).for_each(|n| b.push(video(n, 10, 10)));
        let clips = b.snapshot(60 * SECOND, i64::MAX);
        assert_eq!(clips.iter().map(|c| c.duration() / SECOND).collect::<Vec<_>>(), [10, 10]);
        assert_ne!(clips[0].info, clips[1].info);
    }

    proptest! {
        #[test]
        fn window_holds_for_any_gop(gop in 1i64..40, secs in 15i64..60, frames in 1i64..1500) {
            let dir = tempfile::tempdir().unwrap();
            let mut b = buffer(policy(secs, ReplayStorage::Ram), dir.path());
            (0..frames).for_each(|n| b.push(video(n, gop, 1)));
            let c = &b.snapshot(secs * SECOND, i64::MAX)[0];
            let have = frames * FRAME;
            prop_assert!(c.duration() >= have.min(secs * SECOND));
            prop_assert!(c.duration() <= (secs * SECOND + gop * FRAME).min(have));
            prop_assert_eq!(collect(c).len() as i64, c.duration() / FRAME);
        }
    }
}

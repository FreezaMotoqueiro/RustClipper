//! Gravação convencional: recebe os mesmos pacotes do replay e escreve em MKV,
//! que continua legível se o programa ou o computador parar no meio.

use crate::gstutil;
use crate::mux::MuxWriter;
use anyhow::Result;
use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use rustclipper_core::packet::{Packet, StreamEvent, StreamInfo, TrackKind};
use rustclipper_core::settings::Container;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering::Relaxed};

#[derive(Debug, Clone, Copy, Default)]
pub struct Limits {
    /// Zero desativa.
    pub split_ns: i64,
    pub split_bytes: u64,
}

#[derive(Debug, Clone)]
pub enum RecorderEvent {
    /// Parte concluída no disco, pronta para o remux.
    PartDone {
        path: PathBuf,
        duration: i64,
    },
    Failed(String),
    Finished,
}

/// O keyframe pedido no instante do comando sai do próximo frame que entra no
/// codificador, capturado pouco antes do comando.
const KEYFRAME_SLACK: i64 = 150_000_000;

/// Quanto áudio guardar enquanto não há vídeo sendo gravado: precisa cobrir o
/// atraso do codificador de vídeo.
const AUDIO_AHEAD: i64 = 3_000_000_000;

enum Msg {
    Stream(StreamEvent),
    Pause(i64),
    Resume(i64),
    Stop(i64),
}

pub struct Recorder {
    tx: Sender<Msg>,
    pub written_ns: Arc<AtomicI64>,
    pub written_bytes: Arc<AtomicU64>,
    overflow: Arc<AtomicBool>,
    pub paused: bool,
}

pub type NextPath = Box<dyn FnMut() -> Result<PathBuf> + Send>;

impl Recorder {
    /// `next_path` fornece o arquivo de cada parte. `start` é o instante do
    /// comando: frames anteriores a ele são ignorados.
    pub fn start(
        start: i64,
        limits: Limits,
        next_path: NextPath,
    ) -> std::io::Result<(Self, Receiver<RecorderEvent>)> {
        // Cerca de 10 s de pacotes a 60 FPS com áudio; absorve pausas do disco.
        let (tx, rx) = bounded(1500);
        let (etx, erx) = crossbeam_channel::unbounded();
        let written_ns = Arc::new(AtomicI64::new(0));
        let written_bytes = Arc::new(AtomicU64::new(0));
        let mut w = Writer {
            next_path,
            limits,
            info: None,
            out: None,
            done_ns: 0,
            start,
            pause: None,
            skip: 0,
            audio_from: 0,
            ahead: VecDeque::new(),
            events: etx,
            ns: written_ns.clone(),
            bytes: written_bytes.clone(),
        };
        std::thread::Builder::new().name("recorder".into()).spawn(move || {
            if let Err(e) = w.run(rx) {
                // Fecha o que já existe; o conteúdo gravado é preservado.
                w.close();
                let _ = w.events.send(RecorderEvent::Failed(format!("{e:#}")));
            }
            let _ = w.events.send(RecorderEvent::Finished);
        })?;
        let overflow = Arc::new(AtomicBool::new(false));
        Ok((Self { tx, written_ns, written_bytes, overflow, paused: false }, erx))
    }

    /// Nunca bloqueia a captura. Se o disco não acompanha, os pacotes são
    /// descartados até o próximo keyframe e o problema é sinalizado.
    pub fn push(&self, ev: &StreamEvent) {
        if self.overflow.load(Relaxed) {
            match ev {
                StreamEvent::Packet(p) if p.kind == TrackKind::Video && p.keyframe && self.tx.len() < 700 => {
                    self.overflow.store(false, Relaxed)
                }
                StreamEvent::Packet(_) => return,
                StreamEvent::Info(_) => {}
            }
        }
        if let Err(TrySendError::Full(_)) = self.tx.try_send(Msg::Stream(ev.clone())) {
            self.overflow.store(true, Relaxed);
        }
    }

    pub fn overloaded(&self) -> bool {
        self.overflow.load(Relaxed)
    }
    pub fn pause(&mut self) {
        self.paused = true;
        let _ = self.tx.send(Msg::Pause(gstutil::clock_now()));
    }
    pub fn resume(&mut self) {
        self.paused = false;
        let _ = self.tx.send(Msg::Resume(gstutil::clock_now()));
    }
    /// Pede o encerramento; `Finished` chega quando os arquivos estão fechados.
    pub fn stop(&self) {
        let _ = self.tx.send(Msg::Stop(gstutil::clock_now()));
    }
}

struct Output {
    writer: MuxWriter,
    path: PathBuf,
    /// Instante de captura correspondente ao zero do arquivo.
    zero: i64,
    end: i64,
    bytes: u64,
}

struct Writer {
    next_path: NextPath,
    limits: Limits,
    info: Option<Arc<StreamInfo>>,
    out: Option<Output>,
    done_ns: i64,
    start: i64,
    /// Fim do último frame antes da pausa, enquanto não chega o keyframe novo.
    pause: Option<Pause>,
    /// Total já removido por pausas desta parte.
    skip: i64,
    /// Áudio capturado antes deste instante pertence ao intervalo pausado.
    audio_from: i64,
    /// O áudio sai do codificador antes do vídeo do mesmo instante. Espera
    /// aqui até o vídeo alcançá-lo, para começar e terminar junto com ele.
    ahead: VecDeque<Packet>,
    events: Sender<RecorderEvent>,
    ns: Arc<AtomicI64>,
    bytes: Arc<AtomicU64>,
}

struct Pause {
    from: i64,
    until: Option<i64>,
}

impl Writer {
    fn run(&mut self, rx: Receiver<Msg>) -> Result<()> {
        let mut stop_at = None;
        loop {
            let msg = match stop_at {
                // Depois do comando de parada, espera os frames que ainda
                // estão no codificador, mas não indefinidamente.
                Some(_) => match rx.recv_timeout(std::time::Duration::from_millis(1500)) {
                    Ok(m) => m,
                    Err(_) => break,
                },
                None => match rx.recv() {
                    Ok(m) => m,
                    Err(_) => break,
                },
            };
            match msg {
                Msg::Stream(StreamEvent::Info(i)) => {
                    if self.info.as_ref() != Some(&i) {
                        // Resolução ou codec mudou: continua em outro arquivo.
                        self.close();
                        self.info = Some(i);
                    }
                }
                Msg::Stream(StreamEvent::Packet(p)) => {
                    if let Some(limit) = stop_at
                        && p.kind == TrackKind::Video
                        && p.pts >= limit
                    {
                        break;
                    }
                    self.packet(p)?;
                }
                Msg::Pause(t) => self.pause = Some(Pause { from: t, until: None }),
                Msg::Resume(t) => {
                    if let Some(p) = &mut self.pause {
                        p.until = Some(t);
                    }
                }
                Msg::Stop(t) => {
                    let paused = self.pause.as_ref().is_some_and(|p| p.until.is_none());
                    if paused {
                        break;
                    }
                    stop_at = Some(t);
                }
            }
        }
        self.close();
        Ok(())
    }

    fn packet(&mut self, p: Packet) -> Result<()> {
        if p.kind == TrackKind::Audio {
            if self.out.is_none() || self.pause.is_some() {
                let oldest = p.pts - AUDIO_AHEAD;
                while self.ahead.front().is_some_and(|a| a.pts < oldest) {
                    self.ahead.pop_front();
                }
            }
            self.ahead.push_back(p);
        } else {
            self.video(p)?;
        }
        self.release_audio()
    }

    /// Grava o áudio que o vídeo já alcançou.
    fn release_audio(&mut self) -> Result<()> {
        let Some(o) = &self.out else { return Ok(()) };
        let reached = o.zero + self.skip + o.end;
        let (ready, ahead) = std::mem::take(&mut self.ahead).into_iter().partition(|a| a.pts < reached);
        self.ahead = ahead;
        let ready: VecDeque<Packet> = ready;
        for p in ready {
            // Pertence ao intervalo pausado ou é anterior ao começo.
            if p.pts >= self.audio_from {
                self.write(p)?;
            }
        }
        Ok(())
    }

    fn video(&mut self, p: Packet) -> Result<()> {
        let key = p.keyframe;
        if let Some(pause) = &self.pause {
            let resumed = pause.until.is_some_and(|t| key && p.pts >= (t - KEYFRAME_SLACK).max(pause.from));
            if resumed {
                if let Some(o) = &self.out {
                    // O keyframe entra exatamente onde o vídeo parou.
                    self.skip = p.pts - o.zero - o.end;
                    self.audio_from = p.pts;
                }
                self.pause = None;
            } else if p.pts >= pause.from {
                return Ok(());
            }
        }
        if key && self.out.as_ref().is_some_and(|o| self.should_split(o)) {
            self.close();
        }
        if self.out.is_none() {
            let Some(info) = self.info.clone().filter(|_| key && p.pts >= self.start - KEYFRAME_SLACK) else {
                return Ok(());
            };
            let path = (self.next_path)()?;
            let writer = MuxWriter::new(&path, Container::Mkv, &info)?;
            self.skip = 0;
            self.audio_from = p.pts;
            self.out = Some(Output { writer, path, zero: p.pts, end: 0, bytes: 0 });
        }
        self.write(p)
    }

    fn write(&mut self, mut p: Packet) -> Result<()> {
        let Some(o) = &mut self.out else { return Ok(()) };
        if let Some(e) = o.writer.error() {
            anyhow::bail!("{e}");
        }
        let shift = o.zero + self.skip;
        p.pts -= shift;
        p.dts -= shift;
        if p.pts < 0 {
            return Ok(());
        }
        if p.kind == TrackKind::Video {
            o.end = o.end.max(p.end());
        }
        o.bytes += p.data.len() as u64;
        self.bytes.fetch_add(p.data.len() as u64, Relaxed);
        self.ns.store(self.done_ns + o.end, Relaxed);
        o.writer.write(&p)
    }

    fn should_split(&self, o: &Output) -> bool {
        (self.limits.split_ns > 0 && o.end >= self.limits.split_ns)
            || (self.limits.split_bytes > 0 && o.bytes >= self.limits.split_bytes)
    }

    fn close(&mut self) {
        let Some(o) = self.out.take() else { return };
        self.done_ns += o.end;
        if let Err(e) = o.writer.finish(&o.path) {
            let _ = self.events.send(RecorderEvent::Failed(format!("{e:#}")));
        }
        let _ = self.events.send(RecorderEvent::PartDone { path: o.path, duration: o.end });
    }
}

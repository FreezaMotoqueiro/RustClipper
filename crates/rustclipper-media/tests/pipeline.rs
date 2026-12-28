//! Testes de ponta a ponta com fonte sintética: captura → codificação →
//! replay/gravação → arquivo → leitura, corte e exportação.
#![cfg(feature = "synthetic-source")]

use parking_lot::Mutex;
use rustclipper_core::packet::{Packet, SECOND, StreamEvent, TrackKind};
use rustclipper_core::replay::{Policy, ReplayBuffer};
use rustclipper_core::settings::*;
use rustclipper_core::timeline::Range;
use rustclipper_media::audio::{AudioPlan, Input as AudioInput, SourceSpec};
use rustclipper_media::capture::{Capture, CaptureEvent, CaptureSpec, Input, Source};
use rustclipper_media::encoders::{self, Encoder};
use rustclipper_media::export::{Cancel, Cancelled, Job, Mode, Transcode, remux, run};
use rustclipper_media::mux::MuxWriter;
use rustclipper_media::preview::{Listener, Live, Picture, Slot, Tap, Want, to_rgba};
use rustclipper_media::recorder::{Limits, Recorder, RecorderEvent};
use rustclipper_media::{clock_now, gif, info, replay_save};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn encoder(id: &str) -> Encoder {
    rustclipper_media::init().unwrap();
    encoders::list().into_iter().find(|e| e.id == id).unwrap_or_else(|| panic!("{id} ausente"))
}

fn tone(key: &str, hz: u32) -> SourceSpec {
    SourceSpec {
        key: key.into(),
        channel: key.into(),
        title: key.into(),
        input: AudioInput::Tone(hz),
        volume: 0.5,
        muted: false,
        offset_ms: 0,
        filters: MicFilters::default(),
    }
}

fn spec(fps: u32) -> CaptureSpec {
    CaptureSpec {
        input: Input::Single(Source::Synthetic { width: 640, height: 360 }),
        crop: None,
        cursor: false,
        video: Video { fps, ..Default::default() },
        encoder: encoder("x264enc"),
        audio: Some(AudioPlan {
            sources: vec![tone("system", 440), tone("mic", 880)],
            separate: true,
            codec: AudioCodec::Aac,
            bitrate_kbps: 128,
            sample_rate: 48_000,
        }),
    }
}

fn policy(secs: i64, storage: ReplayStorage) -> Policy {
    Policy { duration: secs * SECOND, storage, ram_limit: 1 << 30, disk_limit: 1 << 30 }
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn close(a: i64, b: f64, tolerance: f64) {
    let a = a as f64 / 1e9;
    assert!((a - b).abs() <= tolerance, "duração {a:.3}s, esperado {b:.3}s ±{tolerance}");
}

/// Decodifica o arquivo inteiro com uma ferramenta independente.
fn ffmpeg_accepts(path: &Path) {
    let Ok(out) = std::process::Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0", "-f", "null", "-"])
        .output()
    else {
        eprintln!("ffmpeg ausente; verificação independente ignorada");
        return;
    };
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && err.trim().is_empty(), "{}: {err}", path.display());
}

struct Hub {
    ring: Mutex<ReplayBuffer>,
    recorder: Mutex<Option<Recorder>>,
}

fn start(
    dir: &Path,
    spec: &CaptureSpec,
    storage: ReplayStorage,
) -> (Capture, Arc<Hub>, crossbeam_channel::Receiver<CaptureEvent>) {
    rustclipper_media::init().unwrap();
    let hub = Arc::new(Hub {
        ring: Mutex::new(ReplayBuffer::new(policy(30, storage), &dir.join("ring")).unwrap()),
        recorder: Mutex::new(None),
    });
    let h = hub.clone();
    let (cap, rx) = Capture::start(
        spec,
        Arc::new(move |ev: StreamEvent| {
            if let Some(r) = h.recorder.lock().as_ref() {
                r.push(&ev);
            }
            let mut ring = h.ring.lock();
            match ev {
                StreamEvent::Info(i) => ring.set_info(i),
                StreamEvent::Packet(p) => ring.push(p),
            }
        }),
    )
    .unwrap();
    (cap, hub, rx)
}

fn current_info(hub: &Hub) -> Arc<rustclipper_core::packet::StreamInfo> {
    for _ in 0..100 {
        if let Some(i) = hub.ring.lock().info() {
            return i;
        }
        sleep(20);
    }
    panic!("o fluxo não informou o formato");
}

fn parts(dir: &Path) -> Box<dyn FnMut() -> anyhow::Result<PathBuf> + Send> {
    let dir = dir.to_path_buf();
    let mut n = 0;
    Box::new(move || {
        n += 1;
        Ok(dir.join(format!("part{n}.mkv")))
    })
}

fn wait_done(rx: &crossbeam_channel::Receiver<RecorderEvent>) -> Vec<(PathBuf, i64)> {
    let mut v = vec![];
    loop {
        match rx.recv_timeout(Duration::from_secs(20)).unwrap() {
            RecorderEvent::PartDone { path, duration } => v.push((path, duration)),
            RecorderEvent::Failed(e) => panic!("{e}"),
            RecorderEvent::Finished => return v,
        }
    }
}

#[test]
fn replay_and_recording_share_one_encoder() {
    let dir = tempfile::tempdir().unwrap();
    rustclipper_media::init().unwrap();
    let (cap, hub, _rx) = start(dir.path(), &spec(60), ReplayStorage::Hybrid);

    // O consumidor recém-criado precisa conhecer o formato do fluxo.
    let (mut rec, events) = Recorder::start(clock_now(), Limits::default(), parts(dir.path())).unwrap();
    let info = current_info(&hub);
    rec.push(&StreamEvent::Info(info));
    let started = clock_now();
    // Troca o recorder dentro do hub mantendo acesso à pausa.
    *hub.recorder.lock() = Some(std::mem::replace(
        &mut rec,
        Recorder::start(0, Limits::default(), parts(&dir.path().join("x"))).unwrap().0,
    ));
    cap.force_keyframe();
    sleep(2000);
    hub.recorder.lock().as_mut().unwrap().pause();
    let first = clock_now() - started;
    sleep(1500);
    hub.recorder.lock().as_mut().unwrap().resume();
    cap.force_keyframe();
    let resumed = clock_now();

    // Dez replays seguidos e sobrepostos durante a gravação.
    let now = clock_now();
    let clips: Vec<_> = (0..10).map(|_| hub.ring.lock().snapshot(3 * SECOND, now).remove(0)).collect();
    let saves: Vec<_> = clips
        .into_iter()
        .enumerate()
        .map(|(i, c)| {
            let out = dir.path().join(format!("replay{i}.mp4"));
            std::thread::spawn(move || (replay_save::save(&c, Container::Mp4, &out).unwrap(), out))
        })
        .collect();
    for s in saves {
        let (i, out) = s.join().unwrap();
        close(i.duration, 3.5, 0.65);
        assert_eq!((i.width, i.height, i.audio.len()), (640, 360, 3));
        assert_eq!(i.fps.round(), 60.0);
        ffmpeg_accepts(&out);
    }
    sleep(1500);
    let expected = first + (clock_now() - resumed);
    hub.recorder.lock().as_ref().unwrap().stop();
    let done = wait_done(&events);
    assert_eq!(done.len(), 1);
    let i = info::validate(&done[0].0).unwrap();
    // O começo e a retomada esperam um keyframe, que é pedido na hora.
    close(i.duration, expected as f64 / 1e9, 0.25);
    assert_eq!(i.audio.iter().map(|a| a.title.as_str()).collect::<Vec<_>>(), ["Mix", "system", "mic"]);
    ffmpeg_accepts(&done[0].0);
    // Inclui o começo e a retomada depois da pausa.
    audio_covers(&done[0].0, done[0].1);

    let mp4 = dir.path().join("final.mp4");
    let m = remux(&done[0].0, &mp4, Container::Mp4, &Cancel::default(), &|_| {}).unwrap();
    if (m.duration - i.duration).abs() > SECOND / 10 {
        // Mostra qual trilha ficou maior.
        for f in [&done[0].0, &mp4] {
            let mut c = std::process::Command::new("ffprobe");
            c.args(["-v", "error", "-show_entries", "stream=codec_type,start_time,duration,nb_frames"]);
            println!("{f:?}\n{}", String::from_utf8_lossy(&c.arg(f).output().unwrap().stdout));
        }
    }
    close(m.duration, i.duration as f64 / 1e9, 0.1);
    assert_eq!(m.audio.len(), 3);
    ffmpeg_accepts(&mp4);

    let s = cap.stats();
    assert_eq!(s.lost, 0, "{s:?}");
    let peak = level(&cap);
    assert!((-10.0..0.0).contains(&peak), "{peak}");
    cap.meters.set_muted("system", true);
    sleep(100);
    level(&cap);
    sleep(400);
    assert!(level(&cap) < -60.0);
}

#[test]
fn recording_splits_without_gaps() {
    let dir = tempfile::tempdir().unwrap();
    let (cap, hub, _rx) = start(dir.path(), &spec(30), ReplayStorage::Ram);
    sleep(1200);
    let limits = Limits { split_ns: 2 * SECOND, split_bytes: 0 };
    let (rec, events) = Recorder::start(clock_now(), limits, parts(dir.path())).unwrap();
    let info = current_info(&hub);
    rec.push(&StreamEvent::Info(info));
    let begin = clock_now();
    *hub.recorder.lock() = Some(rec);
    cap.force_keyframe();
    sleep(5000);
    hub.recorder.lock().as_ref().unwrap().stop();
    let total = clock_now() - begin;
    let done = wait_done(&events);
    assert!(done.len() >= 2, "{done:?}");
    close(done.iter().map(|d| d.1).sum(), total as f64 / 1e9, 0.3);
    for (p, _) in &done {
        info::validate(p).unwrap();
        ffmpeg_accepts(p);
    }
}

fn sample(dir: &Path, secs: u64) -> PathBuf {
    let (_cap, hub, _rx) = start(dir, &spec(30), ReplayStorage::Ram);
    sleep(secs * 1000 + 700);
    let clip = hub.ring.lock().snapshot(secs as i64 * SECOND, i64::MAX).remove(0);
    let out = dir.join("amostra.mp4");
    replay_save::save(&clip, Container::Mp4, &out).unwrap();
    out
}

fn transcode_job(ranges: Vec<Range>) -> (Job, Transcode) {
    let t = Transcode {
        encoder: encoder("x264enc"),
        bitrate_kbps: 4000,
        audio_codec: AudioCodec::Aac,
        audio_kbps: 128,
        size: None,
        fps: None,
        crop: None,
        volume: 1.0,
    };
    (Job { ranges, container: Container::Mp4, mode: Mode::Precise(t.clone()), audio_tracks: None }, t)
}

#[test]
fn editing_and_exporting() {
    let dir = tempfile::tempdir().unwrap();
    let src = sample(dir.path(), 5);
    let original = std::fs::read(&src).unwrap();
    let ms = SECOND / 1000;
    let r = |a: i64, b: i64| Range { start: a * ms, end: b * ms };

    // Preciso, removendo o meio: 0,5–1,7 + 2,9–4,1 = 2,4 s.
    let (job, t) = transcode_job(vec![r(500, 1700), r(2900, 4100)]);
    let out = dir.path().join("preciso.mp4");
    let i = run(&src, &out, &job, &Cancel::default(), &|_| {}).unwrap();
    close(i.duration, 2.4, 0.07);
    assert_eq!(i.audio.len(), 3);
    ffmpeg_accepts(&out);

    // Rápido: começa no keyframe anterior e não recodifica.
    let out = dir.path().join("rapido.mkv");
    let fast = Job {
        ranges: vec![r(1500, 3500)],
        container: Container::Mkv,
        mode: Mode::Fast,
        audio_tracks: Some(vec![1]),
    };
    let i = run(&src, &out, &fast, &Cancel::default(), &|_| {}).unwrap();
    assert!(i.duration >= 2 * SECOND - 50 * ms && i.duration <= 3 * SECOND + 100 * ms, "{i:?}");
    assert_eq!(i.audio.len(), 1);
    assert_eq!(i.audio[0].title, "system");
    ffmpeg_accepts(&out);

    // Rápido com dois trechos unidos.
    let out = dir.path().join("rapido2.mp4");
    let fast = Job {
        ranges: vec![r(0, 1000), r(3000, 4000)],
        container: Container::Mp4,
        mode: Mode::Fast,
        audio_tracks: None,
    };
    let i = run(&src, &out, &fast, &Cancel::default(), &|_| {}).unwrap();
    assert!(i.duration >= 1900 * ms && i.duration <= 4100 * ms, "{i:?}");
    ffmpeg_accepts(&out);

    // Recorte, redimensionamento, FPS, sem áudio e outro contêiner.
    let out = dir.path().join("web.webm");
    let web = Transcode {
        encoder: encoder("vp9enc"),
        audio_codec: AudioCodec::Opus,
        size: Some((320, 240)),
        fps: Some(15),
        crop: Some(Rect { x: 80, y: 0, width: 480, height: 360 }),
        ..t
    };
    let job = Job {
        ranges: vec![r(1000, 2000)],
        container: Container::Webm,
        mode: Mode::Precise(web),
        audio_tracks: Some(vec![]),
    };
    let i = run(&src, &out, &job, &Cancel::default(), &|_| {}).unwrap();
    assert_eq!((i.width, i.height, i.audio.len()), (320, 240, 0));
    assert_eq!(i.video_codec.as_deref(), Some("VP9"));
    close(i.duration, 1.0, 0.1);
    ffmpeg_accepts(&out);

    // Cancelar remove só os temporários.
    let (job, _) = transcode_job(vec![r(0, 5000)]);
    let out = dir.path().join("cancelado.mp4");
    let cancel = Cancel::default();
    let c = cancel.clone();
    let e = run(&src, &out, &job, &cancel, &move |_| c.cancel()).unwrap_err();
    assert!(e.is::<Cancelled>(), "{e:#}");
    assert!(!out.exists() && !replay_save::partial_path(&out).exists());

    // GIF em cada pontilhamento.
    for dither in [gif::Dither::None, gif::Dither::Bayer, gif::Dither::FloydSteinberg] {
        let o = gif::GifOptions { width: 240, fps: 15, colors: 128, looped: true, dither, crop: None };
        let out = dir.path().join("a.gif");
        let ranges = [r(1000, 3000)];
        gif::export(&src, &ranges, &o, &out, &Cancel::default(), &|_| {}).unwrap();
        ffmpeg_accepts(&out);
        let real = std::fs::metadata(&out).unwrap().len() as f64;
        let (estimate, preview) = gif::estimate(&src, &ranges, &o, &Cancel::default()).unwrap();
        assert!((0.5..2.0).contains(&(estimate as f64 / real)), "{estimate} x {real}");
        assert!(preview.starts_with(b"GIF89a"));
    }
    assert_eq!(std::fs::read(&src).unwrap(), original, "o original não pode mudar");
}

#[test]
fn truncated_recording_is_recovered() {
    let dir = tempfile::tempdir().unwrap();
    let (cap, hub, _rx) = start(dir.path(), &spec(30), ReplayStorage::Ram);
    sleep(1200);
    let (rec, _events) = Recorder::start(clock_now(), Limits::default(), parts(dir.path())).unwrap();
    rec.push(&StreamEvent::Info(current_info(&hub)));
    *hub.recorder.lock() = Some(rec);
    cap.force_keyframe();
    sleep(4000);
    // Copia o arquivo ainda aberto, como ficaria após uma queda de energia.
    let broken = dir.path().join("interrompido.mkv");
    let data = std::fs::read(dir.path().join("part1.mkv")).unwrap();
    assert!(data.len() > 100_000, "{}", data.len());
    std::fs::write(&broken, &data[..data.len() - 777]).unwrap();
    let out = dir.path().join("recuperado.mp4");
    let i = remux(&broken, &out, Container::Mp4, &Cancel::default(), &|_| {}).unwrap();
    assert!(i.duration > 2 * SECOND, "{i:?}");
    ffmpeg_accepts(&out);
}

#[test]
fn every_software_codec_produces_a_playable_file() {
    let dir = tempfile::tempdir().unwrap();
    rustclipper_media::init().unwrap();
    for (id, container, audio) in [
        ("x265enc", Container::Mp4, AudioCodec::Aac),
        ("svtav1enc", Container::Mp4, AudioCodec::Opus),
        ("svtav1enc", Container::Webm, AudioCodec::Opus),
        ("vp9enc", Container::Webm, AudioCodec::Opus),
        ("x264enc", Container::Mov, AudioCodec::Aac),
        ("x264enc", Container::Mkv, AudioCodec::Flac),
    ] {
        let mut s = spec(30);
        s.encoder = encoder(id);
        s.video.codec = s.encoder.codec;
        if let Some(a) = &mut s.audio {
            a.codec = audio;
            a.separate = false;
        }
        let (cap, hub, _rx) = start(dir.path(), &s, ReplayStorage::Ram);
        sleep(2500);
        drop(cap);
        let clip = hub.ring.lock().snapshot(2 * SECOND, i64::MAX).remove(0);
        let out = dir.path().join(format!("{id}.{}", container.ext()));
        let i = replay_save::save(&clip, container, &out).unwrap_or_else(|e| panic!("{id}: {e:#}"));
        assert_eq!(i.video_codec.as_deref(), Some(s.encoder.codec.label()));
        assert_eq!(i.audio.len(), 1, "{id}");
        assert_eq!(i.audio[0].codec, audio.label());
        ffmpeg_accepts(&out);
    }
}

#[test]
fn b_frames_and_audio_offset_stay_in_sync() {
    let dir = tempfile::tempdir().unwrap();
    rustclipper_media::init().unwrap();
    let mut s = spec(30);
    s.video.b_frames = 2;
    let (_cap, hub, _rx) = start(dir.path(), &s, ReplayStorage::Disk);
    sleep(4000);
    let clip = hub.ring.lock().snapshot(3 * SECOND, i64::MAX).remove(0);
    for c in [Container::Mp4, Container::Mkv] {
        let out = dir.path().join(format!("b.{}", c.ext()));
        let i = replay_save::save(&clip, c, &out).unwrap();
        close(i.duration, clip.duration() as f64 / 1e9, 0.15);
        ffmpeg_accepts(&out);
    }
}

/// Pacotes AAC de 1024 amostras a 48 kHz esperados para a duração.
fn audio_covers(path: &Path, duration: i64) {
    let Some(n) = audio_packets(path) else { return };
    let expected = (duration * 48_000 / 1024 / SECOND) as usize;
    assert!(n.abs_diff(expected) <= 4, "{}: {n} pacotes de áudio, esperados {expected}", path.display());
}

fn capture_packets(ms: u64) -> (Arc<rustclipper_core::packet::StreamInfo>, Vec<Packet>) {
    let seen = Arc::new(Mutex::new((None, vec![])));
    let to = seen.clone();
    let (cap, _rx) = Capture::start(
        &spec(60),
        Arc::new(move |ev: StreamEvent| match ev {
            StreamEvent::Info(i) => to.lock().0 = Some(i),
            StreamEvent::Packet(p) => to.lock().1.push(p),
        }),
    )
    .unwrap();
    sleep(ms);
    drop(cap);
    let (info, packets) = std::mem::take(&mut *seen.lock());
    (info.unwrap(), packets)
}

/// Pacotes da primeira faixa de áudio, contados por uma ferramenta independente.
fn audio_packets(path: &Path) -> Option<usize> {
    let mut c = std::process::Command::new("ffprobe");
    c.args(["-v", "error", "-count_packets", "-select_streams", "a:0"]);
    c.args(["-show_entries", "stream=nb_read_packets", "-of", "csv=p=0"]);
    String::from_utf8(c.arg(path).output().ok()?.stdout).ok()?.trim().trim_end_matches(',').parse().ok()
}

/// Com a máquina ocupada, o áudio pode começar depois do vídeo e ter falhas.
/// O arquivo final não pode ficar mais longo por isso.
#[test]
fn late_or_missing_audio_keeps_the_duration() {
    let dir = tempfile::tempdir().unwrap();
    rustclipper_media::init().unwrap();
    let (info, packets) = capture_packets(3500);
    let video = |p: &&Packet| p.kind == TrackKind::Video;
    let zero = packets.iter().filter(video).find(|p| p.keyframe).unwrap().pts;
    let end = zero + 3 * SECOND;
    for container in [Container::Mkv, Container::Mp4, Container::Mov] {
        let out = dir.path().join(format!("{container:?}"));
        let w = MuxWriter::new(&out, container, &info).unwrap();
        let mut started = [false; 4];
        for p in &packets {
            let at = p.pts - zero;
            let gap = (SECOND..SECOND * 3 / 2).contains(&at);
            if at < 0 || p.end() > end || (p.kind == TrackKind::Audio && (at < 267_000_000 || gap)) {
                continue;
            }
            let mut p = p.clone();
            p.pts -= zero;
            p.dts -= zero;
            if p.kind == TrackKind::Audio && !std::mem::replace(&mut started[p.track], true) {
                // Um leitor pode informar assim o primeiro pacote de áudio.
                p.dts = 0;
            }
            w.write(&p).unwrap();
        }
        w.finish(&out).unwrap();
        close(info::validate(&out).unwrap().duration, 3.0, 0.05);
        ffmpeg_accepts(&out);
    }
    let mp4 = dir.path().join("final.mp4");
    let m = remux(&dir.path().join("Mkv"), &mp4, Container::Mp4, &Cancel::default(), &|_| {}).unwrap();
    close(m.duration, 3.0, 0.05);
    // Nenhum quadro de áudio pode se perder na conversão.
    if let (Some(a), Some(b)) = (audio_packets(&dir.path().join("Mkv")), audio_packets(&mp4)) {
        assert!(a > 90 && a.abs_diff(b) <= 1, "{a} pacotes de áudio no MKV e {b} no MP4");
    }
}

/// O áudio sai do codificador antes do vídeo do mesmo instante. Cada parte da
/// gravação deve ter som do primeiro ao último quadro, sem sobra.
#[test]
fn audio_ahead_of_video_is_not_lost() {
    let dir = tempfile::tempdir().unwrap();
    rustclipper_media::init().unwrap();
    let (info, mut packets) = capture_packets(4000);
    packets.sort_by_key(|p| p.pts + if p.kind == TrackKind::Video { 400_000_000 } else { 0 });
    // Atraso real da primeira faixa de áudio ao abrir a captura; não é perda.
    let first = |kind| packets.iter().filter(|p| p.kind == kind).map(|p| p.pts).min().unwrap();
    println!(
        "áudio começa {} ms depois do vídeo",
        (first(TrackKind::Audio) - first(TrackKind::Video)) / 1_000_000
    );
    let start = first(TrackKind::Audio).max(first(TrackKind::Video)) + SECOND / 2;
    let limits = Limits { split_ns: SECOND, ..Default::default() };
    let (rec, events) = Recorder::start(start, limits, parts(dir.path())).unwrap();
    rec.push(&StreamEvent::Info(info));
    for p in packets {
        rec.push(&StreamEvent::Packet(p));
    }
    rec.stop();
    let done = wait_done(&events);
    assert!(done.len() >= 2, "{} partes", done.len());
    for (path, duration) in &done {
        audio_covers(path, *duration);
        close(info::validate(path).unwrap().duration, *duration as f64 / 1e9, 0.05);
    }
}

fn level(c: &Capture) -> f32 {
    c.meters.read().into_iter().find(|m| m.channel == "system").unwrap().peak[0]
}

fn newer(slot: &Slot, seen: u64) -> Arc<Picture> {
    slot.newer(seen, Duration::from_secs(4)).expect("a prévia não entregou imagem")
}

/// A prévia usa os frames da captura, acompanha o tamanho pedido e, mesmo sem
/// ninguém lendo, não atrasa a codificação.
#[test]
fn preview_never_slows_the_capture() {
    let dir = tempfile::tempdir().unwrap();
    let (cap, _hub, _rx) = start(dir.path(), &spec(60), ReplayStorage::Ram);
    let slot = Arc::new(Slot::default());
    let tap = Tap::attach(&cap.tap, Want { width: 320, height: 320, fps: 30 }, &slot).unwrap();
    let a = newer(&slot, 0);
    assert_eq!((a.width, a.height, a.data.len()), (320, 180, 320 * 180 * 3 / 2));
    let b = newer(&slot, a.seq);
    assert!(b.seq > a.seq && a.data != b.data, "a bola se move");
    let mut rgba = vec![];
    to_rgba(&b, &mut rgba);
    assert!(rgba.chunks(4).any(|p| p[0] > 200) && rgba.chunks(4).any(|p| p[0] < 30));

    let before = cap.stats();
    sleep(2000);
    let after = cap.stats();
    assert!(after.encoded - before.encoded > 100, "{} em 2 s", after.encoded - before.encoded);
    assert_eq!(after.lost, 0);
    assert!(tap.failed().is_none());
    drop(tap);
    let last = slot.newer(b.seq, Duration::ZERO).map_or(b.seq, |p| p.seq);
    sleep(300);
    let end = slot.newer(last, Duration::from_millis(200)).map_or(last, |p| p.seq);
    assert!(end <= last + 2, "sem prévia não há trabalho");
    let n = cap.stats().encoded;
    sleep(300);
    assert!(cap.stats().encoded > n, "a captura continua depois da prévia");

    drop(cap);
    slot.clear();
    let input = Input::Single(Source::Synthetic { width: 640, height: 480 });
    let crop = Some(Rect { x: 100, y: 0, width: 200, height: 400 });
    let live = Live::start(
        &input,
        crop,
        false,
        Want { width: 640, height: 200, fps: 15 },
        &slot,
        &Default::default(),
    )
    .unwrap();
    let p = newer(&slot, 0);
    assert_eq!((p.width, p.height), (100, 200), "recorte e proporção");
    assert!(live.failed().is_none());
}

/// Uma foto durante a captura vem inteira, na resolução da fonte, e não custa
/// quadros à gravação.
#[test]
fn a_photo_never_disturbs_the_recording() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = spec(60);
    let (w, h) = s.input.size().unwrap();
    s.video.resolution = Some((w / 2, h / 2));
    let (cap, _hub, rx) = start(dir.path(), &s, ReplayStorage::Ram);
    assert_eq!((cap.width, cap.height), (w / 2, h / 2));
    let before = cap.stats();
    let began = Instant::now();
    for skip in 0..10 {
        let f = cap.shot.frame(skip % 3).unwrap();
        assert_eq!((f.width, f.height), (w, h), "sem a redução do vídeo");
        assert!(f.rgba.iter().skip(3).step_by(4).all(|a| *a == 255));
        assert!(f.rgba.iter().step_by(4).any(|p| *p > 200), "tem imagem");
    }
    sleep(1000);
    let (after, secs) = (cap.stats(), began.elapsed().as_secs_f64());
    assert_eq!(after.lost, 0);
    assert!((after.encoded - before.encoded) as f64 > secs * 60.0 * 0.85);
    assert!(rx.try_recv().is_err(), "nenhuma falha");
    let point = cap.shot.clone();
    drop(cap);
    assert!(point.frame(0).is_err(), "depois do fim, erro em vez de espera");
}

#[test]
fn meters_follow_the_real_signal() {
    rustclipper_media::init().unwrap();
    let plan = spec(30).audio.unwrap();
    let l = Listener::start(plan).unwrap();
    let read = |channel: &str| {
        l.meters.read();
        sleep(300);
        l.meters.read().into_iter().find(|m| m.channel == channel).unwrap()
    };
    sleep(400);
    // O tom sintético tem amplitude 0,8; com ganho 0,5 o pico é 0,4.
    let m = read("system");
    assert!((m.peak[0] + 7.96).abs() < 0.3 && (m.rms[1] + 10.97).abs() < 0.5, "{m:?}");
    assert!(m.connected && !m.muted && !m.clipped);
    let mix = read("master");
    assert!(mix.peak[0] > m.peak[0] + 3.0, "a mistura soma as fontes: {mix:?}");

    l.meters.set_muted("system", true);
    sleep(100);
    let m = read("system");
    assert!(m.muted && m.peak[0] < -90.0 && (m.gain - 0.5).abs() < 1e-6, "{m:?}");
    assert!(read("mic").peak[0] > -9.0, "os outros canais seguem");
    l.meters.set_muted("system", false);
    l.meters.set_volume("system", 2.0);
    sleep(100);
    assert!(read("system").clipped);
    l.meters.apply(|c| (if c == "mic" { 0.25 } else { 0.0 }, false));
    sleep(100);
    let (s, m) = (read("system"), read("mic"));
    assert!(s.peak[0] < -90.0 && (m.peak[0] + 13.98).abs() < 0.3, "{s:?} {m:?}");
    assert!(l.errors().is_empty());
}

/// Um codificador lento demais perde quadros, mas não acumula atraso: uma
/// gravação iniciada depois precisa começar logo.
#[test]
fn a_slow_encoder_does_not_fall_behind() {
    let last = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let seen = last.clone();
    let (cap, _rx) = Capture::start(
        &CaptureSpec { audio: None, ..spec(60) },
        Arc::new(move |ev| {
            if let StreamEvent::Packet(p) = ev {
                seen.store(clock_now() - p.pts, std::sync::atomic::Ordering::Relaxed);
                sleep(50); // 20 quadros por segundo, para 60 pedidos
            }
        }),
    )
    .unwrap();
    sleep(8000);
    let lag = last.load(std::sync::atomic::Ordering::Relaxed);
    drop(cap);
    assert!(lag < 3 * SECOND, "atraso de {} ms", lag / 1_000_000);
}

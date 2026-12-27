//! Pacotes já codificados, com timestamps no relógio monotônico do sistema.

use bytes::Bytes;
use std::sync::Arc;

pub const SECOND: i64 = 1_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrackKind {
    Video,
    Audio,
}

/// Descrição de uma faixa. `caps` é a representação textual das caps do
/// GStreamer, incluindo os parâmetros do codec (`codec_data`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackInfo {
    pub kind: TrackKind,
    pub caps: String,
    pub title: String,
}

/// Conjunto de faixas de uma captura. Quando os parâmetros mudam (resolução,
/// codec), um novo `StreamInfo` é criado e o histórico passa a ter uma nova
/// "época", que não pode ser misturada com a anterior no mesmo arquivo.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StreamInfo {
    pub tracks: Vec<TrackInfo>,
    /// Muda a cada início de captura: dois períodos com o mesmo formato, mas
    /// separados por uma interrupção, não podem ser unidos como se fossem um.
    pub epoch: i64,
}

#[derive(Debug, Clone)]
pub struct Packet {
    pub track: usize,
    pub kind: TrackKind,
    pub pts: i64,
    pub dts: i64,
    pub duration: i64,
    pub keyframe: bool,
    pub data: Bytes,
}

impl Packet {
    pub fn end(&self) -> i64 {
        self.pts + self.duration
    }
}

/// Mensagem distribuída pelo codificador aos consumidores (replay, gravação,
/// prévia). Os dados são compartilhados por referência.
#[derive(Debug, Clone)]
pub enum StreamEvent {
    Info(Arc<StreamInfo>),
    Packet(Packet),
}

//! Falhas do atualizador, com texto para o usuário em cada uma.

use rustclipper_core::estimate::human_bytes;
use rustclipper_core::i18n::{tr, tr_with};

pub type Result<T> = std::result::Result<T, Error>;

/// `Display` traz o detalhe técnico dos logs; [`Error::text`], a mensagem.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("sem conexão: {0}")]
    Offline(String),
    #[error("limite de consultas do GitHub até {0}")]
    RateLimited(i64),
    #[error("o servidor respondeu HTTP {0}")]
    Http(u16),
    #[error("nenhuma versão publicada")]
    NoRelease,
    #[error("o manifesto {0} não foi publicado")]
    ManifestMissing(String),
    #[error("manifesto recusado: {0}")]
    ManifestInvalid(String),
    #[error("assinatura inválida: {0}")]
    Signature(String),
    #[error("este executável não tem uma chave de verificação")]
    NoKey,
    #[error("o arquivo não corresponde ao manifesto: {0}")]
    Corrupt(String),
    #[error("a atualização exige pelo menos a versão {0}")]
    TooOld(semver::Version),
    #[error("não há pacote para {0}")]
    NoPackage(String),
    #[error("endereço não autorizado: {0}")]
    Address(String),
    #[error("resposta grande demais")]
    TooLarge,
    #[error("faltam {0} bytes livres")]
    Space(u64),
    #[error("sem permissão: {0}")]
    Permission(String),
    #[error("cancelado")]
    Cancelled,
    #[error("autorização recusada")]
    NotAuthorized,
    #[error("o gerenciador de pacotes falhou: {0}")]
    Manager(String),
    #[error("já existe uma atualização em andamento")]
    Busy,
    #[error("{0}")]
    Other(String),
}

impl Error {
    /// Vale a pena tentar de novo mais tarde sem nenhuma mudança?
    pub fn transient(&self) -> bool {
        matches!(self, Self::Offline(_) | Self::RateLimited(_) | Self::Http(500..=599 | 408 | 429))
    }

    pub fn text(&self) -> String {
        match self {
            Self::Offline(_) => tr("update.error.offline").into(),
            Self::RateLimited(t) => {
                let at = chrono::DateTime::from_timestamp(*t, 0)
                    .map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string())
                    .unwrap_or_default();
                tr_with("update.error.rate", &[("time", &at)])
            }
            Self::Http(c) => tr_with("update.error.http", &[("code", &c.to_string())]),
            Self::NoRelease => tr("update.error.none").into(),
            Self::ManifestMissing(_) => tr("update.error.manifest_missing").into(),
            Self::ManifestInvalid(_) => tr("update.error.manifest").into(),
            Self::Signature(_) | Self::Corrupt(_) | Self::Address(_) | Self::TooLarge => {
                tr("update.error.security").into()
            }
            Self::NoKey => tr("update.error.no_key").into(),
            Self::TooOld(v) => tr_with("update.error.too_old", &[("version", &v.to_string())]),
            Self::NoPackage(k) => tr_with("update.error.no_package", &[("kind", k)]),
            Self::Space(n) => tr_with("update.error.space", &[("size", &human_bytes(*n))]),
            Self::Permission(p) => tr_with("update.error.permission", &[("path", p)]),
            Self::Cancelled => tr("update.error.cancelled").into(),
            Self::NotAuthorized => tr("update.error.not_authorized").into(),
            Self::Manager(e) => tr_with("update.error.manager", &[("error", e)]),
            Self::Busy => tr("update.error.busy").into(),
            Self::Other(e) => tr_with("update.error.other", &[("error", e)]),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => {
                Self::Permission(e.to_string())
            }
            std::io::ErrorKind::StorageFull => Self::Space(0),
            _ => Self::Other(e.to_string()),
        }
    }
}
impl From<anyhow::Error> for Error {
    fn from(e: anyhow::Error) -> Self {
        match e.downcast::<std::io::Error>() {
            Ok(io) => io.into(),
            Err(e) => Self::Other(format!("{e:#}")),
        }
    }
}

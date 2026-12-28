//! O que o atualizador lembra entre execuções. Separado das preferências.

use crate::controller::Found;
use crate::github::Cache;
use crate::version::Channel;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "state.json";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub last_success: Option<i64>,
    pub last_attempt: Option<i64>,
    /// Consultas seguidas que falharam.
    pub failures: u32,
    /// O GitHub pediu para não consultar antes deste horário.
    pub not_before: i64,
    pub channel: Channel,
    pub cache: Cache,
    /// Versão oferecida, com o manifesto como recebido.
    pub found: Option<Found>,
    pub skipped: Option<Version>,
    /// Última versão avisada ao usuário.
    pub notified: Option<Version>,
    /// "Lembrar mais tarde": não avisa antes deste horário.
    pub remind_at: i64,
    /// Pacote já baixado e conferido, esperando a instalação.
    pub ready: Option<Version>,
    /// Versões que não funcionaram neste computador: não são instaladas
    /// sozinhas de novo.
    pub failed: Vec<Version>,
}

impl Store {
    pub fn load(dir: &Path) -> Self {
        crate::load_json(&dir.join(FILE)).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) {
        if let Err(e) =
            crate::private_dir(dir).map_err(Into::into).and_then(|()| crate::save_json(&dir.join(FILE), self))
        {
            tracing::warn!("estado do atualizador não gravado: {e:#}");
        }
    }

    /// Horário a partir do qual uma consulta automática é permitida.
    pub fn next_check(&self, interval_hours: u32) -> i64 {
        let interval = interval_hours as i64 * 3600;
        let last = self.last_attempt.unwrap_or(0);
        let wait = if self.failures == 0 {
            interval
        } else {
            // 15 min, 30 min, 1 h... até o intervalo normal.
            interval.min(900 << (self.failures - 1).min(10))
        };
        (last + wait).max(self.not_before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_back_off_up_to_the_interval() {
        let mut s = Store { last_attempt: Some(1000), ..Default::default() };
        assert_eq!(s.next_check(24), 1000 + 86_400);
        let waits: Vec<i64> = (1..=9)
            .map(|n| {
                s.failures = n;
                s.next_check(24) - 1000
            })
            .collect();
        assert_eq!(waits, [900, 1800, 3600, 7200, 14_400, 28_800, 57_600, 86_400, 86_400]);
        s.not_before = 500_000;
        assert_eq!(s.next_check(24), 500_000);
        assert_eq!(Store::default().next_check(24), 86_400);
    }

    #[test]
    fn damaged_or_old_state_is_not_fatal() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(FILE), "{quebrado").unwrap();
        assert!(Store::load(d.path()).last_success.is_none());
        std::fs::write(d.path().join(FILE), r#"{"last_success":5,"campo_novo":1}"#).unwrap();
        assert_eq!(Store::load(d.path()).last_success, Some(5));
    }
}

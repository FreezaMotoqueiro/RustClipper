//! Estados do atualizador e as passagens permitidas entre eles.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Phase {
    #[default]
    Idle,
    /// Consulta o GitHub e confere a assinatura do manifesto.
    Checking,
    UpToDate,
    UpdateAvailable,
    /// Há versão nova, mas esta instalação é atualizada por outro meio.
    UnsupportedInstallation,
    Downloading,
    DownloadPaused,
    VerifyingPackage,
    ReadyToInstall,
    WaitingForRecording,
    WaitingForReplaySave,
    WaitingForExport,
    WaitingForExit,
    /// O gerenciador de pacotes está instalando.
    Installing,
    /// O programa vai fechar para os arquivos serem trocados.
    Restarting,
    /// A versão nova abriu e está sendo conferida.
    ValidatingInstallation,
    Completed,
    Failed,
    RolledBack,
}

impl Phase {
    /// Uma transferência ou instalação está em curso?
    pub fn busy(self) -> bool {
        matches!(
            self,
            Self::Checking
                | Self::Downloading
                | Self::DownloadPaused
                | Self::VerifyingPackage
                | Self::Installing
                | Self::Restarting
                | Self::ValidatingInstallation
        )
    }

    /// Esperando o momento de instalar um pacote já conferido.
    pub fn waiting(self) -> bool {
        matches!(
            self,
            Self::WaitingForRecording
                | Self::WaitingForReplaySave
                | Self::WaitingForExport
                | Self::WaitingForExit
        )
    }

    pub fn can_become(self, next: Self) -> bool {
        use Phase::*;
        let settled = |p| {
            matches!(
                p,
                Idle | UpToDate
                    | UpdateAvailable
                    | UnsupportedInstallation
                    | ReadyToInstall
                    | Completed
                    | Failed
                    | RolledBack
            )
        };
        match next {
            _ if self == next => true,
            Checking => settled(self),
            Idle => self == Checking || settled(self),
            UpToDate | UnsupportedInstallation => self == Checking,
            // Cancelar um download volta a oferecer a versão.
            UpdateAvailable => {
                matches!(self, Idle | Checking | Downloading | DownloadPaused | VerifyingPackage | Failed)
            }
            Downloading => matches!(self, UpdateAvailable | Failed | DownloadPaused | RolledBack),
            DownloadPaused => self == Downloading,
            VerifyingPackage => matches!(self, Downloading | DownloadPaused),
            // A autorização negada ou o adiamento voltam para cá.
            ReadyToInstall => {
                matches!(self, Idle | Checking | VerifyingPackage | Installing | Failed) || self.waiting()
            }
            WaitingForRecording | WaitingForReplaySave | WaitingForExport => {
                matches!(self, ReadyToInstall | Installing) || self.waiting()
            }
            WaitingForExit => self == ReadyToInstall || self.waiting(),
            Installing => self == ReadyToInstall || self.waiting(),
            Restarting => matches!(self, ReadyToInstall | Installing) || self.waiting(),
            ValidatingInstallation => self == Idle,
            Completed | RolledBack => matches!(self, Idle | ValidatingInstallation),
            Failed => self.busy() || self.waiting() || matches!(self, Idle | ReadyToInstall),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Phase::*;

    #[test]
    fn critical_steps_cannot_be_skipped() {
        // Nada instala sem ter sido conferido.
        for p in [Idle, Checking, UpToDate, UpdateAvailable, Downloading, DownloadPaused, Failed] {
            assert!(!p.can_become(Installing), "{p:?}");
            assert!(!p.can_become(Restarting), "{p:?}");
        }
        assert!(!Downloading.can_become(ReadyToInstall));
        assert!(!UpToDate.can_become(Downloading));
        // Uma nova consulta não atropela o que está em andamento.
        for p in [Downloading, DownloadPaused, VerifyingPackage, Installing, Restarting, WaitingForRecording]
        {
            assert!(!p.can_become(Checking), "{p:?}");
        }
        assert!(!Restarting.can_become(UpdateAvailable));
        assert!(!Installing.can_become(UpdateAvailable));
    }

    #[test]
    fn usual_paths_are_open() {
        for path in [
            &[
                Idle,
                Checking,
                UpToDate,
                Checking,
                UpdateAvailable,
                Downloading,
                VerifyingPackage,
                ReadyToInstall,
            ][..],
            &[ReadyToInstall, WaitingForRecording, WaitingForReplaySave, Installing, Restarting],
            &[ReadyToInstall, Installing, ReadyToInstall, WaitingForExit, Restarting],
            &[
                Downloading,
                DownloadPaused,
                Downloading,
                Failed,
                Checking,
                Failed,
                Downloading,
                UpdateAvailable,
            ],
            &[Idle, ValidatingInstallation, Completed, Checking],
            &[Idle, RolledBack, Checking],
        ] {
            for w in path.windows(2) {
                assert!(w[0].can_become(w[1]), "{:?} -> {:?}", w[0], w[1]);
            }
        }
    }
}

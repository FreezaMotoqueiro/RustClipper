//! Cliente usado pela interface e pela linha de comando.

use crate::ipc;
use crate::protocol::{Command, Reply, Status};
use anyhow::{Result, bail};
use rustclipper_core::dirs::AppDirs;
use std::time::{Duration, Instant};

pub struct Client {
    dirs: AppDirs,
    stream: Option<interprocess::local_socket::Stream>,
}

impl Client {
    pub fn new(dirs: AppDirs) -> Self {
        Self { dirs, stream: None }
    }

    /// Envia um comando, reconectando uma vez se o processo tiver reiniciado.
    pub fn call(&mut self, c: &Command) -> Result<(Reply, Vec<u8>)> {
        if let Some(s) = &mut self.stream {
            if ipc::send_command(s, c).is_ok()
                && let Ok(r) = ipc::read_reply(s)
            {
                return check(r);
            }
            self.stream = None;
            // Só consultas podem ser repetidas sem efeito duplicado.
            if !matches!(
                c,
                Command::Status { .. }
                    | Command::GetSettings
                    | Command::Preview { .. }
                    | Command::Meters
                    | Command::UpdateNotes
            ) {
                bail!("a conexão com o mecanismo de captura foi perdida");
            }
        }
        let mut s = ipc::connect(&self.dirs)?;
        ipc::send_command(&mut s, c)?;
        let r = ipc::read_reply(&mut s)?;
        self.stream = Some(s);
        check(r)
    }

    pub fn status(&mut self) -> Result<Status> {
        self.query(false, false, false)
    }

    /// Consulta da interface: avisa que ela está aberta, se está exportando e
    /// se está minimizada.
    pub fn gui_status(&mut self, busy: bool, hidden: bool) -> Result<Status> {
        self.query(true, busy, hidden)
    }

    fn query(&mut self, gui: bool, busy: bool, hidden: bool) -> Result<Status> {
        match self.call(&Command::Status { gui, busy, hidden })?.0 {
            Reply::Status(s) => Ok(*s),
            _ => bail!("resposta inesperada"),
        }
    }

    pub fn is_running(&mut self) -> bool {
        self.status().is_ok()
    }

    /// Inicia o processo de captura se ele ainda não existir.
    pub fn ensure_running(&mut self) -> Result<()> {
        if self.is_running() {
            return Ok(());
        }
        spawn_self(&["daemon"])?;
        let limit = Instant::now() + Duration::from_secs(20);
        while Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(100));
            if self.is_running() {
                return Ok(());
            }
        }
        bail!("o mecanismo de captura não respondeu")
    }
}

fn check((r, blob): (Reply, Vec<u8>)) -> Result<(Reply, Vec<u8>)> {
    match r {
        Reply::Error(e) => bail!("{e}"),
        r => Ok((r, blob)),
    }
}

/// Executa outra instância deste programa, independente deste processo.
pub fn spawn_self(args: &[&str]) -> Result<()> {
    use std::process::{Command as Process, Stdio};
    let mut c = Process::new(rustclipper_core::process::launcher()?);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Grupo próprio: fechar o terminal não encerra a captura.
        c.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = c.spawn()?;
    // Recolhe o processo ao terminar, sem deixar zumbis.
    std::thread::Builder::new().name("child".into()).spawn(move || {
        let _ = child.wait();
    })?;
    Ok(())
}

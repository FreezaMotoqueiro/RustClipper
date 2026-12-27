//! Canal local entre processos: socket Unix em pasta privada do usuário ou
//! named pipe no Windows. Nada é exposto na rede.

use crate::protocol::{Command, Reply};
use anyhow::{Context, Result, bail};
use interprocess::local_socket::prelude::*;
use interprocess::local_socket::{
    GenericFilePath, GenericNamespaced, Listener, ListenerOptions, Name, Stream,
};
use rustclipper_core::dirs::AppDirs;
use std::io::{Read, Write};
use std::path::PathBuf;

const MAX_JSON: u32 = 16 << 20;
const MAX_BLOB: u32 = 64 << 20;

/// Diretórios do aplicativo. `RUSTCLIPPER_HOME` isola uma instância inteira.
pub fn app_dirs() -> Result<AppDirs> {
    match std::env::var_os("RUSTCLIPPER_HOME") {
        Some(root) => Ok(AppDirs::under(&std::path::absolute(PathBuf::from(root))?)),
        None => AppDirs::resolve(),
    }
}

fn socket_path(dirs: &AppDirs) -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR") {
        // Uma instância isolada não pode disputar o endereço da principal.
        Some(d) if std::env::var_os("RUSTCLIPPER_HOME").is_none() => {
            PathBuf::from(d).join("rustclipper.sock")
        }
        _ => dirs.state.join("rustclipper.sock"),
    }
}

fn name(dirs: &AppDirs) -> Result<Name<'static>> {
    if cfg!(windows) {
        // O caminho da pasta do usuário torna o nome único por conta.
        let id = dirs.state.to_string_lossy().replace(['\\', ':', '/'], "-");
        Ok(format!("rustclipper{id}").to_ns_name::<GenericNamespaced>()?)
    } else {
        Ok(socket_path(dirs).to_fs_name::<GenericFilePath>()?)
    }
}

pub fn listen(dirs: &AppDirs) -> Result<Listener> {
    if !cfg!(windows) {
        // Quem chama já tem a trava de instância única: o arquivo é sobra.
        let _ = std::fs::remove_file(socket_path(dirs));
    }
    let l = ListenerOptions::new().name(name(dirs)?).create_sync()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(socket_path(dirs), std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(l)
}

pub fn connect(dirs: &AppDirs) -> Result<Stream> {
    Stream::connect(name(dirs)?).context("o RustClipper não está em execução")
}

fn write_frame(s: &mut impl Write, json: &[u8], blob: &[u8]) -> Result<()> {
    let mut head = Vec::with_capacity(8 + json.len());
    head.extend((json.len() as u32).to_le_bytes());
    head.extend((blob.len() as u32).to_le_bytes());
    head.extend(json);
    s.write_all(&head)?;
    s.write_all(blob)?;
    s.flush()?;
    Ok(())
}

fn read_frame(s: &mut impl Read) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut head = [0u8; 8];
    s.read_exact(&mut head)?;
    let [a, b, c, d, e, f, g, h] = head;
    let (j, b) = (u32::from_le_bytes([a, b, c, d]), u32::from_le_bytes([e, f, g, h]));
    if j > MAX_JSON || b > MAX_BLOB {
        bail!("mensagem grande demais");
    }
    let mut json = vec![0; j as usize];
    s.read_exact(&mut json)?;
    let mut blob = vec![0; b as usize];
    s.read_exact(&mut blob)?;
    Ok((json, blob))
}

pub fn send_command(s: &mut impl Write, c: &Command) -> Result<()> {
    write_frame(s, &serde_json::to_vec(c)?, &[])
}
pub fn read_command(s: &mut impl Read) -> Result<Command> {
    Ok(serde_json::from_slice(&read_frame(s)?.0)?)
}
pub fn send_reply(s: &mut impl Write, r: &Reply, blob: &[u8]) -> Result<()> {
    write_frame(s, &serde_json::to_vec(r)?, blob)
}
pub fn read_reply(s: &mut impl Read) -> Result<(Reply, Vec<u8>)> {
    let (json, blob) = read_frame(s)?;
    Ok((serde_json::from_slice(&json)?, blob))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip_and_reject_garbage() {
        let mut v = vec![];
        send_reply(&mut v, &Reply::Text("olá".into()), &[1, 2, 3]).unwrap();
        let (r, b) = read_reply(&mut v.as_slice()).unwrap();
        assert!(matches!(r, Reply::Text(t) if t == "olá"));
        assert_eq!(b, [1, 2, 3]);
        assert!(read_command(&mut &[255u8; 64][..]).is_err());
        assert!(read_command(&mut &v[..5]).is_err());
    }
}

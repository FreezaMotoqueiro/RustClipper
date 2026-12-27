//! Exporta o ícone desenhado em `icon.rs` para os pacotes.
//! Uso: cargo run -p rustclipper-platform --example export_icons -- packaging/icons

use ico::{IconDir, IconDirEntry, IconImage, ResourceType};
use rustclipper_platform::icon::{State, rgba};
use std::{fs::File, path::PathBuf};

fn main() -> std::io::Result<()> {
    let out = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "packaging/icons".into()));
    std::fs::create_dir_all(&out)?;
    let image = |size| IconImage::from_rgba_data(size, size, rgba(size, State::Idle));
    for size in [16, 24, 32, 48, 64, 128, 256] {
        image(size).write_png(File::create(out.join(format!("{size}.png")))?)?;
    }
    let mut dir = IconDir::new(ResourceType::Icon);
    for size in [16, 24, 32, 48, 64] {
        dir.add_entry(IconDirEntry::encode_as_bmp(&image(size))?);
    }
    dir.add_entry(IconDirEntry::encode_as_png(&image(256))?);
    dir.write(File::create(out.join("rustclipper.ico"))?)
}

//! Commit de origem e, no Windows, ícone e informações de versão.
fn main() {
    println!("cargo::rustc-env=RUSTCLIPPER_COMMIT={}", commit());
    println!("cargo::rerun-if-changed=../../packaging/icons/rustclipper.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../packaging/icons/rustclipper.ico");
    res.set("ProductName", "RustClipper");
    res.set("FileDescription", "RustClipper");
    if let Err(e) = res.compile() {
        println!("cargo::warning=recursos do executável não incluídos: {e}");
    }
}

fn commit() -> String {
    println!("cargo::rerun-if-env-changed=RUSTCLIPPER_COMMIT");
    if let Ok(c) = std::env::var("RUSTCLIPPER_COMMIT")
        && !c.is_empty()
    {
        return c.chars().take(12).collect();
    }
    for f in ["HEAD", "logs/HEAD"] {
        let p = format!("../../.git/{f}");
        // Um caminho ausente faria o cargo recompilar sempre.
        if std::path::Path::new(&p).exists() {
            println!("cargo::rerun-if-changed={p}");
        }
    }
    let out = std::process::Command::new("git").args(["rev-parse", "--short=12", "HEAD"]).output();
    out.ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map_or("?".into(), |s| s.trim().to_string())
}

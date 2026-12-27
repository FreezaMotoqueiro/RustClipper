//! Ícone e informações de versão do executável no Windows.
fn main() {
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

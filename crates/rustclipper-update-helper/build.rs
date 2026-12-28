//! Informações de versão do executável no Windows.
fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../packaging/icons/rustclipper.ico");
    res.set("ProductName", "RustClipper");
    res.set("FileDescription", "RustClipper Updater");
    // Sem isto, o "Updater" no nome faz o Windows pedir administrador.
    res.set_manifest(
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
<trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
<requestedExecutionLevel level="asInvoker" uiAccess="false"/>
</requestedPrivileges></security></trustInfo></assembly>"#,
    );
    if let Err(e) = res.compile() {
        println!("cargo::warning=recursos do executável não incluídos: {e}");
    }
}

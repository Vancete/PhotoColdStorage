//! Icono y datos de versión del ejecutable, y la extensión del Explorador si ya está compilada.
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rustc-check-cfg=cfg(explorer_extension)");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // La genera tools/explorador.ps1. Sin ella la aplicación funciona igual, pero sin el menú
    // para varias fotos a la vez ni el menú principal de Windows 11.
    let built = Path::new(env!("CARGO_MANIFEST_DIR")).join("../work/win11");
    let files = [built.join("layout/ExplorerCommand.dll"), built.join("PhotoColdStorage.Explorer.msix")];
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    for f in &files {
        println!("cargo:rerun-if-changed={}", f.display());
    }
    if files.iter().all(|f| f.is_file()) {
        for f in &files {
            std::fs::copy(f, out.join(f.file_name().expect("nombre"))).expect("copiar la extensión del Explorador");
        }
        println!("cargo:rustc-cfg=explorer_extension");
    } else if std::env::var_os("PCS_REQUIRE_EXTENSION").is_some() {
        panic!("Falta la extensión del Explorador. Ejecuta antes tools/explorador.ps1");
    }
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/images/app.ico");
    r.set("ProductName", "Photo Cold Storage");
    r.set("FileDescription", "Photo Cold Storage");
    r.set("OriginalFilename", "PhotoColdStorage.exe");
    r.set("LegalCopyright", "Apache License 2.0");
    if let Err(e) = r.compile() {
        println!("cargo:warning=sin icono en el ejecutable: {e}");
    }
}

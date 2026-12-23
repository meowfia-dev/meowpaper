//! Embeds the manifest: layered child windows need a program that declares Windows 8 or later.
//! Also makes the video and shader DLLs load on first use. Windows N lacks some of them, and
//! without this meowpaper would not even start there.
fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}\\app.manifest");
    for dll in ["mfplat", "mfreadwrite", "d3d11", "d3dcompiler_47"] {
        println!("cargo:rustc-link-arg=/DELAYLOAD:{dll}.dll");
    }
    println!("cargo:rustc-link-lib=delayimp");
}

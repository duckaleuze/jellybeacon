//! Gives the Windows program its icon and details. Does nothing elsewhere.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=assets/jellybeacon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("assets/jellybeacon.ico")
        .set("ProductName", "Jellybeacon")
        .set("FileDescription", "Jellybeacon")
        .set("LegalCopyright", "GPL-3.0-only")
        .compile()
        .expect("couldn't add the icon");
}

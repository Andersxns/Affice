// On Windows, embed the app icon and version information in affice.exe. Code signing checks the
// product name and version, so they must stay "Affice" and the workspace version.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=../../build/icon.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../build/icon.ico");
        res.set("ProductName", "Affice");
        res.set("FileDescription", "Affice");
        res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        res.compile().expect("could not embed the Windows resources");
    }
}

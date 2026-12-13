//! With feature `windowed` on Windows (the installer's build), put the app
//! icon and the version into the exe. Every other build does nothing here.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon/palace.ico");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    if windows && std::env::var_os("CARGO_FEATURE_WINDOWED").is_some() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon/palace.ico");
        res.set("ProductName", "Memory Palace");
        res.set("FileDescription", "Memory Palace");
        if let Err(e) = res.compile() {
            panic!("the exe's icon and version could not be compiled: {e}");
        }
    }
}

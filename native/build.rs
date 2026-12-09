//! Puts the app's icon (assets/app.ico) into the exe, so File Explorer, the
//! desktop and Start menu shortcuts and the installer show it. winresource's
//! own pattern: build.rs runs on the host, so the target is read from
//! CARGO_CFG_TARGET_OS (https://github.com/benjaminri/winresource).

fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.compile().expect("embed the app icon (needs the Windows SDK's rc.exe)");
    }
}

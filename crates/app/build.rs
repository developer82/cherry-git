//! Embeds an `Info.plist` into the macOS executable.
//!
//! macOS names the application (the bold application menu next to the Apple
//! menu, "About"/"Quit" items, the Dock) after the bundle's `CFBundleName`.
//! An executable run outside an `.app` bundle (for example with `cargo run`)
//! has no bundle, so macOS falls back to the executable name `cherry-git`.
//! A plist in the executable's `__TEXT,__info_plist` section serves as the
//! bundle information in that case.

use std::path::PathBuf;

/// Shown as the application name.
const APP_NAME: &str = "Cherry Git";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let (Some(out_dir), Ok(version)) = (
        std::env::var_os("OUT_DIR"),
        std::env::var("CARGO_PKG_VERSION"),
    ) else {
        panic!("cargo did not set OUT_DIR or CARGO_PKG_VERSION");
    };
    let plist = PathBuf::from(out_dir).join("Info.plist");
    if let Err(error) = std::fs::write(&plist, info_plist(APP_NAME, &version)) {
        panic!("failed to write {}: {error}", plist.display());
    }
    // `-sectcreate` takes the path as one comma-separated linker argument.
    let Some(path) = plist.to_str().filter(|path| !path.contains(',')) else {
        panic!("cannot pass {} to the linker", plist.display());
    };
    println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{path}");
}

/// The bundle information for an executable named `cherry-git`.
fn info_plist(name: &str, version: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>{name}</string>
    <key>CFBundleDisplayName</key>
    <string>{name}</string>
    <key>CFBundleExecutable</key>
    <string>cherry-git</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>{version}</string>
    <key>CFBundleVersion</key>
    <string>{version}</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
"#
    )
}

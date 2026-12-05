//! Build-time metadata and, on macOS, an embedded `Info.plist`.
//!
//! Records, as compile-time environment variables read by `bootstrap`:
//! - `CHERRY_GIT_BUILD_NUMBER`: the `CHERRY_GIT_BUILD_NUMBER` environment
//!   variable (set by CI), or else the short commit hash, with `-dirty`
//!   when the working tree has uncommitted changes; empty without `git`.
//! - `CHERRY_GIT_BUILD_DATE`: the `CHERRY_GIT_BUILD_DATE` environment
//!   variable, or else the UTC date (`YYYY-MM-DD`) of `SOURCE_DATE_EPOCH`
//!   (reproducible builds) or of the build.
//! - `CHERRY_GIT_RUSTC_VERSION`: the compiler's version (`rustc 1.95.0`).
//! - `CHERRY_GIT_SLINT_VERSION`: the Slint version locked in `Cargo.lock`.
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
    record_build_metadata();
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

/// Records the build number, date, compiler, and Slint version (see the
/// module documentation). Every value may be empty; the app hides those.
fn record_build_metadata() {
    for variable in [
        "CHERRY_GIT_BUILD_NUMBER",
        "CHERRY_GIT_BUILD_DATE",
        "SOURCE_DATE_EPOCH",
    ] {
        println!("cargo:rerun-if-env-changed={variable}");
    }
    let workspace = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default())
        .join("..")
        .join("..");
    // A new commit (or branch switch) changes the hash. `.git` is a file in
    // a worktree; then the hash may lag until the next clean build.
    let git_dir = workspace.join(".git");
    for watched in ["HEAD", "index"] {
        let path = git_dir.join(watched);
        if path.is_file() {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
    let lock = workspace.join("Cargo.lock");
    println!("cargo:rerun-if-changed={}", lock.display());

    let build_number =
        env_value("CHERRY_GIT_BUILD_NUMBER").unwrap_or_else(|| git_build_number(&workspace));
    let build_date = env_value("CHERRY_GIT_BUILD_DATE").unwrap_or_else(build_date);
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let rustc_version = command_output(std::process::Command::new(rustc).arg("--version"))
        // `rustc 1.95.0 (hash date)` → `rustc 1.95.0`.
        .map(|version| version.split(" (").next().unwrap_or_default().to_owned())
        .unwrap_or_default();
    let slint_version = std::fs::read_to_string(&lock)
        .ok()
        .and_then(|text| locked_version(&text, "slint"))
        .unwrap_or_default();
    println!("cargo:rustc-env=CHERRY_GIT_BUILD_NUMBER={build_number}");
    println!("cargo:rustc-env=CHERRY_GIT_BUILD_DATE={build_date}");
    println!("cargo:rustc-env=CHERRY_GIT_RUSTC_VERSION={rustc_version}");
    println!("cargo:rustc-env=CHERRY_GIT_SLINT_VERSION={slint_version}");
}

/// A non-empty, single-line environment variable.
fn env_value(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty() && !value.contains(['\n', '\r']))
}

/// The trimmed standard output of a successful command.
fn command_output(command: &mut std::process::Command) -> Option<String> {
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    let text = text.trim();
    (!text.is_empty() && !text.contains('\n')).then(|| text.to_owned())
}

/// `a1b2c3d`, or `a1b2c3d-dirty` with uncommitted changes; empty when
/// `git` or the repository is not available.
fn git_build_number(workspace: &std::path::Path) -> String {
    let git = |args: &[&str]| {
        let mut command = std::process::Command::new("git");
        command.arg("-C").arg(workspace).args(args);
        command
    };
    let Some(hash) = command_output(&mut git(&["rev-parse", "--short=7", "HEAD"])) else {
        return String::new();
    };
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"])
        .output()
        .is_ok_and(|output| output.status.success() && !output.stdout.is_empty());
    if dirty { format!("{hash}-dirty") } else { hash }
}

/// The UTC date of `SOURCE_DATE_EPOCH`, or of now.
fn build_date() -> String {
    let seconds = env_value("SOURCE_DATE_EPOCH")
        .and_then(|value| value.parse::<u64>().ok())
        .or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()
                .map(|elapsed| elapsed.as_secs())
        });
    seconds.map(civil_date).unwrap_or_default()
}

/// `YYYY-MM-DD` of a Unix time (days-to-civil, Howard Hinnant).
fn civil_date(seconds: u64) -> String {
    let days = i64::try_from(seconds / 86_400).unwrap_or_default() + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The version of package `name` in `Cargo.lock` text.
fn locked_version(lock: &str, name: &str) -> Option<String> {
    let wanted = format!("name = \"{name}\"");
    let mut lines = lock.lines();
    while let Some(line) = lines.next() {
        if line.trim() == wanted {
            let version = lines.next()?.trim();
            return version
                .strip_prefix("version = \"")
                .and_then(|rest| rest.strip_suffix('"'))
                .map(str::to_owned);
        }
    }
    None
}

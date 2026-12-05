//! Bundles the release notes (`docs/release_notes_v*.md`) into the
//! library for the About dialog's changelog.

use std::fmt::Write as _;
use std::path::PathBuf;

fn main() {
    let Some(manifest_dir) = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from) else {
        panic!("cargo did not set CARGO_MANIFEST_DIR");
    };
    let Some(out_dir) = std::env::var_os("OUT_DIR").map(PathBuf::from) else {
        panic!("cargo did not set OUT_DIR");
    };
    let docs = manifest_dir.join("../../docs");
    println!("cargo:rerun-if-changed={}", docs.display());

    let mut notes: Vec<(String, PathBuf)> = std::fs::read_dir(&docs)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter_map(|entry| {
                    let name = entry.file_name().into_string().ok()?;
                    let version = name
                        .strip_prefix("release_notes_v")?
                        .strip_suffix(".md")?
                        .to_owned();
                    Some((version, entry.path()))
                })
                .collect()
        })
        .unwrap_or_default();
    notes.sort();

    let mut code = String::from("/// Bundled release notes: (version, Markdown).\n");
    code.push_str("pub(crate) const RELEASE_NOTES: &[(&str, &str)] = &[\n");
    for (version, path) in notes {
        let Ok(path) = path.canonicalize() else {
            panic!("cannot resolve {}", path.display());
        };
        let Some(path) = path.to_str() else {
            panic!("release notes path is not UTF-8: {}", path.display());
        };
        let _ = writeln!(code, "    ({version:?}, include_str!({path:?})),");
    }
    code.push_str("];\n");
    let target = out_dir.join("release_notes.rs");
    if let Err(error) = std::fs::write(&target, code) {
        panic!("failed to write {}: {error}", target.display());
    }
}

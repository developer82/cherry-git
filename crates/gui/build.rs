//! Compiles the Slint UI into Rust code at build time.

fn main() {
    // Element debug info lets GUI tests locate elements (e.g. by accessible
    // label) through the Slint testing backend. Only debug-profile builds
    // (dev, tests, coverage) carry it; release builds stay lean.
    let debug_build = std::env::var("PROFILE").is_ok_and(|profile| profile == "debug");
    // Bundles the gettext translations under `translations/<lang>/LC_MESSAGES/`
    // into the binary; the language is selected at run time.
    let config = slint_build::CompilerConfiguration::new()
        .with_debug_info(debug_build)
        .with_bundled_translations("translations");

    if let Err(error) = slint_build::compile_with_config("ui/app.slint", config) {
        // Build scripts report failure by panicking; surface the compiler error.
        panic!("failed to compile Slint UI: {error}");
    }
}

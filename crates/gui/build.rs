//! Compiles the Slint UI into Rust code at build time.

fn main() {
    if let Err(error) = slint_build::compile("ui/app.slint") {
        // Build scripts report failure by panicking; surface the compiler error.
        panic!("failed to compile Slint UI: {error}");
    }
}

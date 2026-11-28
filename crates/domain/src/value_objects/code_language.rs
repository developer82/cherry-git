//! Programming and markup languages of repository files, by file name.

/// The language of the file at `path` (a repository path with `/`
/// separators), or `None` when it is not recognized.
#[must_use]
pub fn language_for_path(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    if let Some(language) = language_for_file_name(&lower) {
        return Some(language);
    }
    let (stem, extension) = lower.rsplit_once('.')?;
    if stem.is_empty() {
        // A dotfile such as `.gitignore`.
        return None;
    }
    language_for_extension(extension)
}

fn language_for_file_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "dockerfile" | "containerfile" => "Dockerfile",
        "makefile" | "gnumakefile" => "Makefile",
        "cmakelists.txt" => "CMake",
        "cargo.lock" => "TOML",
        _ => return None,
    })
}

fn language_for_extension(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "rs" => "Rust",
        "slint" => "Slint",
        "c" | "h" => "C",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => "C++",
        "cs" => "C#",
        "go" => "Go",
        "java" => "Java",
        "kt" | "kts" => "Kotlin",
        "swift" => "Swift",
        "m" | "mm" => "Objective-C",
        "py" | "pyi" => "Python",
        "rb" => "Ruby",
        "php" => "PHP",
        "js" | "mjs" | "cjs" | "jsx" => "JavaScript",
        "ts" | "mts" | "cts" | "tsx" => "TypeScript",
        "vue" => "Vue",
        "svelte" => "Svelte",
        "html" | "htm" => "HTML",
        "css" | "scss" | "sass" | "less" => "CSS",
        "json" | "jsonc" => "JSON",
        "toml" => "TOML",
        "yml" | "yaml" => "YAML",
        "xml" | "xaml" | "plist" => "XML",
        "md" | "markdown" | "mdx" => "Markdown",
        "rst" | "adoc" | "txt" => "Text",
        "sh" | "bash" | "zsh" | "fish" => "Shell",
        "ps1" | "psm1" => "PowerShell",
        "bat" | "cmd" => "Batch",
        "sql" => "SQL",
        "lua" => "Lua",
        "dart" => "Dart",
        "scala" => "Scala",
        "hs" => "Haskell",
        "ex" | "exs" => "Elixir",
        "erl" => "Erlang",
        "clj" | "cljs" => "Clojure",
        "zig" => "Zig",
        "nim" => "Nim",
        "r" => "R",
        "jl" => "Julia",
        "pl" | "pm" => "Perl",
        "proto" => "Protocol Buffers",
        "gradle" => "Gradle",
        "nix" => "Nix",
        "po" | "pot" => "Gettext",
        "svg" => "SVG",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "ico" | "bmp" | "icns" | "tiff" => "Image",
        "ttf" | "otf" | "woff" | "woff2" => "Font",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_languages_by_extension_ignoring_case() {
        assert_eq!(language_for_path("crates/gui/src/app.rs"), Some("Rust"));
        assert_eq!(language_for_path("ui/app.slint"), Some("Slint"));
        assert_eq!(language_for_path("README.MD"), Some("Markdown"));
        assert_eq!(language_for_path("web/App.tsx"), Some("TypeScript"));
        assert_eq!(language_for_path("icons/logo.PNG"), Some("Image"));
    }

    #[test]
    fn recognizes_well_known_file_names() {
        assert_eq!(language_for_path("Dockerfile"), Some("Dockerfile"));
        assert_eq!(language_for_path("build/Makefile"), Some("Makefile"));
        assert_eq!(language_for_path("Cargo.lock"), Some("TOML"));
    }

    #[test]
    fn unknown_files_and_dotfiles_have_no_language() {
        assert_eq!(language_for_path("LICENSE"), None);
        assert_eq!(language_for_path(".gitignore"), None);
        assert_eq!(language_for_path("data.bin"), None);
    }
}

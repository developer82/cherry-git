//! Spotting commands that need a real terminal: they open an editor, a
//! pager, or a full-screen program, or wait for typed answers. Such
//! commands are run in the terminal even when the user clicks "Run".

/// Whether `command` (any shell's syntax) needs an interactive terminal.
/// Each part of a command chain is checked.
#[must_use]
pub fn needs_terminal(command: &str) -> bool {
    command
        .split(['&', '|', ';', '\n'])
        .any(|part| segment_needs_terminal(&part.split_whitespace().collect::<Vec<_>>()))
}

fn segment_needs_terminal(words: &[&str]) -> bool {
    let words = match words.first() {
        Some(&"sudo") => return true,
        Some(&"env" | &"command" | &"exec" | &"time" | &"nohup") => &words[1..],
        _ => words,
    };
    // Skip variable assignments (`FOO=1 command`).
    let words = &words[words
        .iter()
        .position(|word| !word.contains('=') || word.starts_with('-'))
        .unwrap_or(words.len())..];
    let Some((&program, arguments)) = words.split_first() else {
        return false;
    };
    let program = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let program = program.strip_suffix(".exe").unwrap_or(program);
    match program {
        "vi" | "vim" | "nvim" | "nano" | "emacs" | "pico" | "micro" | "less" | "more" | "most"
        | "man" | "top" | "htop" | "btop" | "watch" | "tig" | "lazygit" | "ssh" | "mysql"
        | "psql" | "sqlite3" | "python" | "python3" | "node" | "irb" | "fzf" | "tmux"
        | "screen" | "notepad" | "edit" => arguments.is_empty() || !is_script_run(program),
        "git" => git_needs_terminal(arguments),
        "gh" => gh_needs_terminal(arguments),
        _ => false,
    }
}

/// Interpreters only need a terminal without a script to run.
fn is_script_run(program: &str) -> bool {
    matches!(program, "python" | "python3" | "node" | "irb")
}

fn git_needs_terminal(arguments: &[&str]) -> bool {
    // Skip global options such as `-C dir` or `-c key=value`.
    let mut index = 0;
    while let Some(argument) = arguments.get(index) {
        match *argument {
            "-C" | "-c" | "--git-dir" | "--work-tree" => index += 2,
            option if option.starts_with('-') => index += 1,
            _ => break,
        }
    }
    let Some((&subcommand, rest)) = arguments.get(index..).and_then(<[_]>::split_first) else {
        return false;
    };
    let has = |flags: &[&str]| rest.iter().any(|argument| flags.contains(argument));
    let has_message = rest.iter().any(|argument| {
        matches!(
            *argument,
            "-m" | "-F" | "--file" | "--no-edit" | "-C" | "--fixup" | "--reuse-message"
        ) || argument.starts_with("--message")
            || (argument.starts_with('-') && !argument.starts_with("--") && argument.contains('m'))
            || argument.starts_with("--fixup=")
            || argument.starts_with("--file=")
    });
    match subcommand {
        "commit" => !has_message,
        "tag" => has(&["-a", "--annotate", "-s", "--sign"]) && !has_message,
        "rebase" => has(&["-i", "--interactive", "--edit-todo"]),
        "add" | "checkout" | "restore" | "reset" | "stash" | "clean" => {
            has(&["-p", "--patch", "-i", "--interactive"])
        }
        "mergetool" | "difftool" | "citool" | "gui" | "gitk" => true,
        "merge" | "revert" | "cherry-pick" | "pull" => has(&["-e", "--edit"]),
        "config" => has(&["-e", "--edit"]),
        "notes" => matches!(rest.first(), Some(&"add" | &"edit" | &"append")) && !has_message,
        _ => false,
    }
}

fn gh_needs_terminal(arguments: &[&str]) -> bool {
    match arguments {
        [_, "create", rest @ ..] | [_, "edit", rest @ ..] => !rest.iter().any(|argument| {
            matches!(
                *argument,
                "--fill" | "-f" | "--body" | "-b" | "--body-file" | "-F" | "--web" | "-w"
            ) || argument.starts_with("--body")
        }),
        ["auth", "login", ..] => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_git_commands_run_in_background() {
        for command in [
            "git status",
            "git log --oneline -5",
            "git commit -m \"fix\"",
            "git commit --amend --no-edit",
            "git commit -am 'x'",
            "git rebase main",
            "git add -A",
            "git tag v1",
            "git tag -a v1 -m 'release'",
            "git -C sub status",
            "git merge feature",
            "git notes add -m hi",
            "cargo test && git push",
            "python3 script.py",
            "gh pr create --fill",
            "gh pr list",
            "",
            "git",
        ] {
            assert!(!needs_terminal(command), "{command}");
        }
    }

    #[test]
    fn editors_pagers_and_interactive_git_need_terminal() {
        for command in [
            "git commit",
            "git commit --amend",
            "git rebase -i HEAD~3",
            "git add -p",
            "git stash --patch",
            "git tag -a v1",
            "git mergetool",
            "git merge --edit feature",
            "git config --edit",
            "git notes edit",
            "git -c core.pager=less commit",
            "git log | less",
            "vim README.md",
            "/usr/bin/nano file",
            "sudo rm -rf build",
            "env FOO=1 tig",
            "python",
            "ssh host",
            "gh pr create",
            "gh auth login",
        ] {
            assert!(needs_terminal(command), "{command}");
        }
    }
}

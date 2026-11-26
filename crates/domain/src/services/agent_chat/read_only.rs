//! Spotting commands that only read the repository (they change nothing),
//! so the agent chat may run them without asking even when auto-run is
//! off.

/// Whether every part of `command` only reads: read-only git commands and
/// text filters, with no output redirection or command substitution.
#[must_use]
pub fn is_read_only(command: &str) -> bool {
    let command = command.trim();
    if command.is_empty()
        || command.contains('>')
        || command.contains('`')
        || command.contains("$(")
        || command.contains('\n')
    {
        return false;
    }
    command
        .split(['&', '|', ';'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .all(|part| segment_read_only(&part.split_whitespace().collect::<Vec<_>>()))
}

fn segment_read_only(words: &[&str]) -> bool {
    let Some((&program, arguments)) = words.split_first() else {
        return false;
    };
    match program {
        "git" => git_read_only(arguments),
        "head" | "tail" | "wc" | "grep" | "sort" | "uniq" | "cut" | "cat" | "echo" | "ls"
        | "pwd" => true,
        _ => false,
    }
}

fn git_read_only(arguments: &[&str]) -> bool {
    // Global options that only change output.
    let mut index = 0;
    while let Some(argument) = arguments.get(index) {
        match *argument {
            "--no-pager" | "-P" | "--no-optional-locks" => index += 1,
            "-C" => index += 2,
            _ => break,
        }
    }
    let Some((&subcommand, rest)) = arguments.get(index..).and_then(<[_]>::split_first) else {
        return false;
    };
    if rest
        .iter()
        .any(|argument| argument.starts_with("--output") || *argument == "-o")
    {
        return false;
    }
    let only = |allowed: &[&str]| {
        rest.iter().all(|argument| {
            !argument.starts_with('-')
                || allowed.contains(argument)
                || allowed
                    .iter()
                    .any(|flag| flag.ends_with('=') && argument.starts_with(flag))
        })
    };
    match subcommand {
        "log" | "show" | "diff" | "status" | "blame" | "shortlog" | "describe" | "rev-parse"
        | "rev-list" | "ls-files" | "ls-tree" | "cat-file" | "merge-base" | "name-rev" | "grep"
        | "whatchanged" | "range-diff" | "for-each-ref" | "show-ref" | "count-objects"
        | "cherry" => true,
        // Listing only: names given without flags would create or delete.
        "branch" => {
            only(&[
                "-a",
                "-r",
                "-v",
                "-vv",
                "--all",
                "--remotes",
                "--list",
                "-l",
                "--merged",
                "--no-merged",
                "--contains",
                "--no-contains",
                "--show-current",
                "--sort=",
                "--format=",
                "--points-at",
            ]) && (rest.is_empty() || rest.iter().any(|argument| argument.starts_with('-')))
        }
        "tag" => {
            rest.is_empty()
                || (only(&[
                    "-l",
                    "--list",
                    "-n",
                    "--contains",
                    "--merged",
                    "--no-merged",
                    "--sort=",
                    "--points-at",
                ]) && rest
                    .iter()
                    .any(|argument| matches!(*argument, "-l" | "--list")))
        }
        "remote" => rest.is_empty() || matches!(rest, ["-v"] | ["show", ..] | ["get-url", ..]),
        "stash" => matches!(rest.first(), Some(&"list" | &"show")),
        "worktree" => matches!(rest.first(), Some(&"list")),
        "reflog" => {
            rest.is_empty() || matches!(rest.first(), Some(&"show")) || rest[0].starts_with('-')
        }
        "config" => rest.iter().any(|argument| {
            matches!(
                *argument,
                "--get" | "--get-all" | "--list" | "-l" | "--get-regexp"
            )
        }),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspection_commands_are_read_only() {
        for command in [
            "git --no-pager log --oneline --no-decorate main..feature/x",
            "git --no-pager diff --stat main...feature/x",
            "git diff main...feature/x",
            "git status --short",
            "git show HEAD --stat",
            "git branch -a",
            "git branch",
            "git branch --merged main",
            "git tag",
            "git tag -l 'v*'",
            "git remote -v",
            "git stash list",
            "git log --oneline | head -20",
            "git -C sub log -1 && git status",
            "git config --get user.name",
            "git reflog -5",
            "git worktree list",
        ] {
            assert!(is_read_only(command), "{command}");
        }
    }

    #[test]
    fn changing_or_unknown_commands_are_not() {
        for command in [
            "",
            "git commit -m x",
            "git push",
            "git fetch",
            "git branch new-branch",
            "git branch -d old",
            "git branch -D old",
            "git tag v1",
            "git stash",
            "git diff --output=patch.txt",
            "git log > out.txt",
            "git log $(rm -rf x)",
            "git log `whoami`",
            "git status; rm file",
            "git remote add x url",
            "git config user.name x",
            "git checkout main",
            "npm test",
            "git",
            "git reflog expire --all",
            "git log\nrm x",
        ] {
            assert!(!is_read_only(command), "{command}");
        }
    }
}

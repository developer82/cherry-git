//! Spotting commands that destroy data or are hard to undo.

/// How dangerous a suggested command is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandRisk {
    /// Nothing known to be destructive.
    Normal,
    /// The command may destroy data or rewrite shared history.
    Destructive(DestructiveReason),
}

/// Why a command counts as destructive (shown to the user).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DestructiveReason {
    /// Deletes files or folders recursively or by force.
    DeletesFiles,
    /// Throws away uncommitted changes.
    DiscardsChanges,
    /// Rewrites history on a remote.
    ForcePush,
    /// Deletes a branch, tag, or stash that may not be recoverable.
    DeletesReferences,
    /// Changes disks, partitions, or the whole system.
    System,
}

/// The risk of running `command` (any shell's syntax). Each part of a
/// command chain (`&&`, `||`, `;`, `|`) is checked.
#[must_use]
pub fn classify_risk(command: &str) -> CommandRisk {
    let lowered = command.to_lowercase();
    lowered
        .split(['&', '|', ';', '\n'])
        .find_map(|part| {
            let words: Vec<&str> = part.split_whitespace().collect();
            segment_risk(&words)
        })
        .map_or(CommandRisk::Normal, CommandRisk::Destructive)
}

fn segment_risk(words: &[&str]) -> Option<DestructiveReason> {
    let words = strip_prefix_commands(words);
    let (&program, arguments) = words.split_first()?;
    let program = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let program = program.strip_suffix(".exe").unwrap_or(program);
    match program {
        "rm" | "remove-item" | "ri" | "del" | "erase" | "rd" | "rmdir" => {
            file_deletion_risk(program, arguments)
        }
        "git" => git_risk(arguments),
        "dd" if arguments.iter().any(|argument| argument.starts_with("of=")) => {
            Some(DestructiveReason::System)
        }
        "format" | "diskpart" | "fdisk" | "parted" | "shutdown" | "reboot" | "format-volume"
        | "clear-disk" => Some(DestructiveReason::System),
        _ if program.starts_with("mkfs") => Some(DestructiveReason::System),
        "chmod" | "chown" if has_flag(arguments, &["-r", "--recursive"]) => {
            Some(DestructiveReason::System)
        }
        _ => None,
    }
}

/// Drops `sudo`, `doas`, `env`, `time`, and `command` wrappers.
fn strip_prefix_commands<'a, 'b>(mut words: &'b [&'a str]) -> &'b [&'a str] {
    while let Some((&first, rest)) = words.split_first() {
        if matches!(
            first,
            "sudo" | "doas" | "env" | "time" | "command" | "nohup"
        ) {
            words = rest;
        } else {
            break;
        }
    }
    words
}

fn file_deletion_risk(program: &str, arguments: &[&str]) -> Option<DestructiveReason> {
    let destructive = match program {
        "rm" => {
            arguments.iter().any(|argument| {
                argument.starts_with('-')
                    && !argument.starts_with("--")
                    && (argument.contains('r') || argument.contains('f'))
            }) || has_flag(arguments, &["--recursive", "--force"])
        }
        "remove-item" | "ri" => arguments
            .iter()
            .any(|argument| argument.starts_with("-r") || argument.starts_with("-fo")),
        // cmd: del /s /q, rd /s.
        _ => arguments
            .iter()
            .any(|argument| matches!(*argument, "/s" | "/q" | "/f")),
    };
    destructive.then_some(DestructiveReason::DeletesFiles)
}

fn git_risk(arguments: &[&str]) -> Option<DestructiveReason> {
    let arguments = skip_git_options(arguments);
    let (&subcommand, rest) = arguments.split_first()?;
    match subcommand {
        "reset" if has_flag(rest, &["--hard", "--merge", "--keep"]) => {
            Some(DestructiveReason::DiscardsChanges)
        }
        "clean"
            if rest
                .iter()
                .any(|argument| is_short_flag_with(argument, 'f'))
                || has_flag(rest, &["--force"]) =>
        {
            Some(DestructiveReason::DeletesFiles)
        }
        "checkout"
            if rest.contains(&"--")
                || rest.contains(&".")
                || has_flag(rest, &["-f", "--force"]) =>
        {
            Some(DestructiveReason::DiscardsChanges)
        }
        // `-S`/`--staged` alone only unstages; anything touching the
        // working tree discards changes.
        "restore"
            if !has_flag(rest, &["--staged", "-s"]) || has_flag(rest, &["--worktree", "-w"]) =>
        {
            Some(DestructiveReason::DiscardsChanges)
        }
        "push"
            if rest.iter().any(|argument| {
                is_short_flag_with(argument, 'f')
                    || argument.starts_with("--force")
                    || argument.starts_with("--delete")
                    || argument.starts_with('+')
                    || argument.starts_with(":")
            }) || has_flag(rest, &["-d", "--mirror"]) =>
        {
            Some(DestructiveReason::ForcePush)
        }
        // The command is lowercased, so `-D` reads as `-d`.
        "branch" if has_flag(rest, &["-d", "--delete"]) => {
            Some(DestructiveReason::DeletesReferences)
        }
        "tag" if has_flag(rest, &["-d", "--delete"]) => Some(DestructiveReason::DeletesReferences),
        "stash"
            if rest
                .first()
                .is_some_and(|action| matches!(*action, "drop" | "clear")) =>
        {
            Some(DestructiveReason::DeletesReferences)
        }
        "filter-branch" | "filter-repo" => Some(DestructiveReason::ForcePush),
        "update-ref" if has_flag(rest, &["-d"]) => Some(DestructiveReason::DeletesReferences),
        "reflog" if rest.first() == Some(&"expire") => Some(DestructiveReason::DeletesReferences),
        "gc" if rest.iter().any(|argument| argument.starts_with("--prune")) => {
            Some(DestructiveReason::DeletesReferences)
        }
        _ => None,
    }
}

/// Skips options before the subcommand (`git -C dir reset`).
fn skip_git_options<'a, 'b>(mut arguments: &'b [&'a str]) -> &'b [&'a str] {
    while let Some((&first, rest)) = arguments.split_first() {
        if matches!(first, "-c" | "-C" | "--git-dir" | "--work-tree") {
            arguments = rest.get(1..).unwrap_or_default();
        } else if first.starts_with('-') {
            arguments = rest;
        } else {
            break;
        }
    }
    arguments
}

fn has_flag(arguments: &[&str], flags: &[&str]) -> bool {
    arguments.iter().any(|argument| flags.contains(argument))
}

/// `-f`, `-fd`, `-xdf`, … (a single-dash flag group containing `letter`).
fn is_short_flag_with(argument: &str, letter: char) -> bool {
    argument.starts_with('-')
        && !argument.starts_with("--")
        && argument.len() > 1
        && argument[1..]
            .chars()
            .all(|character| character.is_ascii_alphabetic())
        && argument.contains(letter)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reason(command: &str) -> Option<DestructiveReason> {
        match classify_risk(command) {
            CommandRisk::Normal => None,
            CommandRisk::Destructive(reason) => Some(reason),
        }
    }

    #[test]
    fn everyday_commands_are_normal() {
        for command in [
            "git status",
            "git log --oneline -5",
            "git reset --soft HEAD~1",
            "git push origin main",
            "git checkout -b feature",
            "git switch main",
            "git restore --staged src/lib.rs",
            "git branch -a",
            "git stash list",
            "ls -la",
            "rm notes.txt",
            "Get-ChildItem -Force",
            "dir /b",
            "chmod +x run.sh",
            "",
        ] {
            assert_eq!(reason(command), None, "{command}");
        }
    }

    #[test]
    fn recursive_or_forced_deletion_is_destructive() {
        for command in [
            "rm -rf build",
            "rm -r build",
            "sudo rm -f /etc/hosts",
            "/bin/rm --recursive x",
            "Remove-Item -Recurse -Force .\\build",
            "rd /s /q build",
            "del /q *.log",
            "git clean -fdx",
            "git clean --force",
        ] {
            assert_eq!(
                reason(command),
                Some(DestructiveReason::DeletesFiles),
                "{command}"
            );
        }
    }

    #[test]
    fn discarding_changes_is_destructive() {
        for command in [
            "git reset --hard origin/main",
            "git checkout -- .",
            "git checkout .",
            "git restore src/lib.rs",
            "git -C repo reset --hard",
        ] {
            assert_eq!(
                reason(command),
                Some(DestructiveReason::DiscardsChanges),
                "{command}"
            );
        }
    }

    #[test]
    fn rewriting_remotes_is_destructive() {
        for command in [
            "git push --force",
            "git push -f origin main",
            "git push --force-with-lease",
            "git push origin +main",
            "git push origin :old",
            "git push --delete origin old",
            "git filter-branch --tree-filter x",
        ] {
            assert_eq!(
                reason(command),
                Some(DestructiveReason::ForcePush),
                "{command}"
            );
        }
    }

    #[test]
    fn deleting_references_is_destructive() {
        for command in [
            "git branch -D feature",
            "git branch --delete feature",
            "git tag -d v1",
            "git stash drop",
            "git stash clear",
            "git reflog expire --all",
            "git gc --prune=now",
            "git update-ref -d refs/heads/x",
        ] {
            assert_eq!(
                reason(command),
                Some(DestructiveReason::DeletesReferences),
                "{command}"
            );
        }
    }

    #[test]
    fn system_changes_are_destructive() {
        for command in [
            "dd if=img of=/dev/sda",
            "mkfs.ext4 /dev/sdb1",
            "format D:",
            "shutdown -h now",
            "chmod -R 777 /",
            "Format-Volume -DriveLetter D",
        ] {
            assert_eq!(
                reason(command),
                Some(DestructiveReason::System),
                "{command}"
            );
        }
    }

    #[test]
    fn every_part_of_a_chain_is_checked() {
        assert_eq!(
            reason("git fetch && git reset --hard origin/main"),
            Some(DestructiveReason::DiscardsChanges)
        );
        assert_eq!(
            reason("echo hi; rm -rf tmp"),
            Some(DestructiveReason::DeletesFiles)
        );
        assert_eq!(reason("git status | head"), None);
    }
}

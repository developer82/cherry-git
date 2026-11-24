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
        // Deleting or overwriting files, however few: they do not go to a
        // trash and cannot be brought back.
        "rm" | "remove-item" | "ri" | "del" | "erase" | "rd" | "rmdir" | "unlink" | "shred"
        | "srm" | "truncate" | "clear-content" | "clc" => Some(DestructiveReason::DeletesFiles),
        "find" => find_risk(arguments),
        // `xargs [options] command …` runs the command on every input line.
        "xargs" => segment_risk(
            &arguments[arguments
                .iter()
                .position(|argument| !argument.starts_with('-'))
                .unwrap_or(arguments.len())..],
        ),
        "git" => git_risk(arguments),
        "docker" | "podman" => container_risk(arguments),
        "dd" if arguments.iter().any(|argument| argument.starts_with("of=")) => {
            Some(DestructiveReason::System)
        }
        "format" | "diskpart" | "fdisk" | "parted" | "wipefs" | "shutdown" | "reboot" | "halt"
        | "poweroff" | "format-volume" | "clear-disk" | "stop-computer" | "restart-computer" => {
            Some(DestructiveReason::System)
        }
        _ if program.starts_with("mkfs") => Some(DestructiveReason::System),
        "chmod" | "chown" | "chgrp" if has_flag(arguments, &["-r", "--recursive"]) => {
            Some(DestructiveReason::System)
        }
        _ => None,
    }
}

/// `find … -delete`, or `find … -exec rm …` (any destructive command run
/// on what it finds).
fn find_risk(arguments: &[&str]) -> Option<DestructiveReason> {
    if arguments.contains(&"-delete") {
        return Some(DestructiveReason::DeletesFiles);
    }
    arguments
        .iter()
        .enumerate()
        .filter(|(_, argument)| matches!(**argument, "-exec" | "-execdir" | "-ok" | "-okdir"))
        .find_map(|(index, _)| segment_risk(&arguments[index + 1..]))
}

/// Removing containers, images, or volumes (their data is gone).
fn container_risk(arguments: &[&str]) -> Option<DestructiveReason> {
    let destructive = arguments
        .iter()
        .any(|argument| matches!(*argument, "rm" | "rmi" | "prune"));
    destructive.then_some(DestructiveReason::DeletesFiles)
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

fn git_risk(arguments: &[&str]) -> Option<DestructiveReason> {
    let arguments = skip_git_options(arguments);
    let (&subcommand, rest) = arguments.split_first()?;
    match subcommand {
        "reset" if has_flag(rest, &["--hard", "--merge", "--keep"]) => {
            Some(DestructiveReason::DiscardsChanges)
        }
        // Anything but a dry run deletes untracked files.
        "clean"
            if !rest
                .iter()
                .any(|argument| is_short_flag_with(argument, 'n'))
                && !has_flag(rest, &["--dry-run"]) =>
        {
            Some(DestructiveReason::DeletesFiles)
        }
        // `--cached` only stops tracking; otherwise the files are deleted.
        "rm" if !has_flag(rest, &["--cached"]) => Some(DestructiveReason::DeletesFiles),
        "worktree"
            if rest
                .first()
                .is_some_and(|action| matches!(*action, "remove" | "prune")) =>
        {
            Some(DestructiveReason::DeletesFiles)
        }
        "switch" if has_flag(rest, &["-f", "--force", "--discard-changes"]) => {
            Some(DestructiveReason::DiscardsChanges)
        }
        // Aborting a merge, rebase, … throws away its work in progress.
        "merge" | "rebase" | "cherry-pick" | "revert" | "am" if has_flag(rest, &["--abort"]) => {
            Some(DestructiveReason::DiscardsChanges)
        }
        "submodule" if rest.first() == Some(&"deinit") => Some(DestructiveReason::DiscardsChanges),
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
        "branch" if has_flag(rest, &["-d", "--delete", "-f", "--force"]) => {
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
        "reflog"
            if rest
                .first()
                .is_some_and(|action| matches!(*action, "expire" | "delete")) =>
        {
            Some(DestructiveReason::DeletesReferences)
        }
        "remote"
            if rest
                .first()
                .is_some_and(|action| matches!(*action, "remove" | "rm" | "prune")) =>
        {
            Some(DestructiveReason::DeletesReferences)
        }
        "prune" => Some(DestructiveReason::DeletesReferences),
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
            "git stash pop",
            "git rm --cached secrets.env",
            "git clean -n",
            "git clean --dry-run -d",
            "git branch -m old new",
            "git merge feature",
            "git rebase main",
            "find . -name '*.rs'",
            "xargs -0 echo",
            "docker ps",
            "ls -la",
            "Get-ChildItem -Force",
            "dir /b",
            "chmod +x run.sh",
            "",
        ] {
            assert_eq!(reason(command), None, "{command}");
        }
    }

    #[test]
    fn deleting_files_is_destructive() {
        for command in [
            "rm notes.txt",
            "rm -i a b",
            "unlink old.txt",
            "shred -u key.pem",
            "truncate -s 0 app.log",
            "Remove-Item notes.txt",
            "del notes.txt",
            "rmdir empty",
            "Clear-Content app.log",
            "find . -name '*.tmp' -delete",
            "find . -name '*.o' -exec rm {} +",
            "git ls-files -z | xargs -0 rm -f",
            "git rm src/old.rs",
            "git clean -d",
            "git worktree remove ../wt",
            "docker system prune -a",
            "docker rm -f web",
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
            "git switch -f main",
            "git switch --discard-changes main",
            "git merge --abort",
            "git rebase --abort",
            "git submodule deinit -f lib",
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
            "git branch -f main HEAD~3",
            "git remote remove upstream",
            "git reflog delete HEAD@{1}",
            "git prune",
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
            "wipefs -a /dev/sdb",
            "poweroff",
            "Restart-Computer",
            "chgrp -R staff /srv",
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

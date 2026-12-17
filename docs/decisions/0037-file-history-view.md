# ADR 0037: File history, comparisons, timeline, and opening files remotely

- Status: Accepted. Amended by ADR 0039: comparisons, files, and blames are drawn by Monaco where a web view is available; the Slint views described here are the fallback.
- Date: 2026-12-07

## Context

The file tree's context menu needed GitLens-style items: **Open Changes**
(with the previous revision, a picked commit, or a branch or tag), **File
History** (files and folders), **Open Timeline**, and **Open Remotely**
(upstream, a picked branch or tag, or a permalink to the checked-out
commit). Comparisons must work for renamed files, untracked files, and refs
where the file does not exist, and history must be readable for large
repositories without blocking the UI.

## Decision

- **Domain:** `FileRevision`/`FileSide`/`FileComparison` describe the two
  versions compared (`left: None` = the file was added);
  `FileHistoryEntry` and `BlameLine` hold git's answers. Pure services:
  `previous_revision` (GitLens rule: a dirty file compares its last commit
  with the disk, a clean one its last two commits, following renames),
  `text_diff` (line diff with git-style hunks), `blame_age_level`, and
  `layout_timeline` (author lanes, capped at eight plus "Others"; dot sizes
  and bar heights relative to the largest commit; weekly, monthly, or
  yearly ticks). `FileHistoryPreference` (view and timeline range) is
  stored in `UserSettings` and the `[file_history]` settings table.
- **One port, `FileHistorySource`**, implemented by `GitCli`:
  `git log --follow -M --raw --numstat -z` (no `--follow` for folders,
  whose counts are summed) in pages of 500, `cat-file blob` of
  `<rev>:./<path>` after `rev-parse --verify <rev>^{commit}`, and
  `blame --line-porcelain`. Every call sets `GIT_LITERAL_PATHSPECS=1`, and
  revisions that are empty, start with `-`, or hold control characters are
  refused before git runs.
- **Comparisons are computed in the app** (`CompareFile`: two
  `ReadFileVersion`s and `text_diff` with the `similar` crate and a 500 ms
  deadline) instead of `git diff <a> <b> -- <path>`. Each side is read the
  same way whatever it is (working file, commit, branch, tag, `<id>^` for a
  commit's parent at its old path), so renames, untracked files, and a
  missing side (shown as empty) need no special cases. Text limits are the
  quick editor's (`TextDocument::decode`: 2 MB, no binary, UTF-8).
  Folder history reuses `LoadChangeDetails`/`LoadFileDiff`.
- **UI:** one `FileView` screen, cross-faded over the main screen like the
  Readme view (`file-reveal`), with three modes (compare, history,
  timeline) behind `FileViewBridge`; a shared `RevisionPickerDialog` lists
  commits, or branches and tags under headings, filtered in Rust. The
  `FileViewController` (UI thread) runs every read on the repository
  worker with generation counters and cancellation tokens; whether the
  file is dirty is read from git (`LoadChangeDetails` of the working tree)
  with each load so the "Uncommitted changes" row follows commits. The file
  tree only forwards menu requests through a hook (`FileViewRequest`).
- **Opening remotely** extends `LocateRemoteFile` with
  `RemoteFileTarget { Upstream, Branch, Tag, Commit }`; tag and commit
  links use the main remote, and Azure DevOps gets `GT`/`GC` versions.

## Alternatives considered

- **`git diff` between revisions:** respects `diff.*` settings but needs a
  rename-aware pathspec per side, cannot compare with untracked files or a
  ref missing the file without extra cases, and its output for two blobs
  has no stable headers.
- **A submenu of history "views":** VS Code's GitLens and JetBrains both
  show one history with switchable detail views; separate menu items would
  multiply entry points for the same list.
- **A new `ActiveView` for the file view:** it would join the sidebar's
  screen switching; an overlay keeps the screen the user was on.

## Consequences

- Comparisons ignore git's diff configuration (`diff.algorithm`,
  `diff.ignoreSubmodules`, textconv drivers); a very slow diff is cut short
  and shown as one change.
- Each history load also reads the working tree's changes (one more git
  process).
- File and Blame views have no syntax highlighting, and long lines are
  clipped.

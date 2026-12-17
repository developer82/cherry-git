# ADR 0036: Diff view options (full file, side by side)

- Status: Accepted. Amended by ADR 0039: diffs are drawn by Monaco where a web view is available; the Slint views described here are the fallback.
- Date: 2026-12-07

## Context

Diff panes (the Changes screen and the commit details in the inspector)
showed only the changed parts of a file (git's default three lines of
context) in one unified column. Users asked to see the whole file with the
changes, and a side-by-side layout. The Changes screen's hunk buttons
(stage, unstage, discard) apply a hunk only if the file still has exactly
that hunk (`HunkId` = header + body as git printed it).

## Decision

- **Domain:** `DiffContext { Changes, FullFile }`, `DiffLayout { Unified,
  SideBySide }`, and `DiffViewPreference` combining them, stored in
  `UserSettings.diff_view` and persisted in a `[diff]` settings table
  (`full_file`, `layout`) without a schema version bump.
- **Ports take the context:** `WorkingCopy::diff` and
  `GitRepository::file_diff` gain a `DiffContext` argument. Full context is
  git's `--unified=1000000` (more than the 5,000 lines a diff keeps).
- **Working-copy full-file diffs read two diffs.** One full-context hunk
  would make per-hunk staging impossible, so the usual diff is still read
  for the hunks, and a full-context diff for the lines.
  `parse::full_file_diff` drops the full diff's single header and inserts
  each usual hunk header before the line where that hunk starts (matched by
  the old and new line counts before it). Both diffs come from the same
  edit script, so they line up; if they do not, the usual diff is shown.
  Hunks are offered only when their header and body are shown completely
  under the 5,000-line limit. Commit diffs (read-only) use the full-context
  diff alone.
- **Side by side is presentation.** `presenters::split_diff::side_by_side`
  pairs each run of deleted lines with the run of added lines after it.
  Rows are built only while the side-by-side layout is chosen; changing
  the layout re-presents the diff without running git, and changing the
  context reads the shown diff again (the old one stays until it arrives).
- **UI:** a `DiffOptionsBridge` global holds the choice; `DiffOptions`
  (a "Full file" toggle chip and a `SegmentedControl`) sits in both diff
  headers. `DiffBody` keeps the unified and side-by-side views alive and
  fades between them; the hidden one gets no rows. `SplitDiffView` draws two
  stacked columns of fixed-height rows in one `ScrollView`, so both sides
  scroll together. Hunk buttons are shared (`HunkButtons`).

## Alternatives considered

- **Fill gaps from file contents** (`git show` of both sides) around the
  usual diff: needs the old and new blobs for every target (index,
  working tree, stash, commit) and re-implements line numbering; two diffs
  are simpler.
- **Full-context diff only, hunk buttons off in full-file mode:** loses
  staging in exactly the view that shows the most context.
- **Independent horizontal scrolling per side:** two synchronized
  `ScrollView`s add coupling for little gain; one scroll keeps rows aligned.

## Consequences

- Full-file working-copy diffs run two git processes.
- Large files hit the 5,000-line limit sooner, and their later hunks have
  no buttons.
- Side by side doubles the rows built for a diff while it is shown.

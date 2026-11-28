# ADR 0024: Dashboard and repository insights

- Status: Accepted
- Date: 2026-11-27

## Context

Users asked for a **Dashboard** screen with statistics about the open
repository, listed above **Changes** in the sidebar. These product decisions
were made for the first version:

- It covers overview, activity, contributors (including AI-assisted
  commits), code and files, branches and releases, commit quality, and
  working habits. It does not show remote hosting statistics (pull requests,
  CI), because those need a hosting API and credentials.
- Code ownership and the bus factor are computed from `git blame` only when
  the user asks, because blaming every file is slow on large repositories.
  The computation runs in the background and can be stopped.
- A range picker (30 days / 90 days / 1 year / all) changes the statistics;
  the all-time totals do not depend on it.
- The dashboard is read-only. Picking a branch or tag shows it in the
  History; there are no clean-up actions.

Constraints: git is used only through the installed CLI (ADR 0006), no
blocking work may run on the UI thread, every platform is supported, and the
domain stays pure and testable.

## Decision

- **Read once, summarize many times.** The `RepositoryInsightsSource` port
  (application) reads raw facts into the domain entity `InsightData`:
  history with per-file line counts, `HEAD` files with sizes and LFS state,
  the largest historic blobs, branches compared with the default branch,
  tags, the latest tag on `HEAD`, object totals, and a sample of signature
  states. The pure domain services in `services::insights` summarize these
  facts for a `ReportWindow` (range, today, buckets) into a
  `DashboardReport`. Changing the range or the working-hours filter only
  summarizes the data again; git is not run again.
- **Time zones.** Days, chart buckets, and "today" use the viewer's UTC
  offset, which comes from the new `LocalClock::utc_offset_minutes`
  (default: UTC). Hours of the day (punch card, working hours) use each
  author's own offset, so they reflect when that person worked.
- **Git commands** (adapter `git/insights.rs`, parsers in
  `git/insights_parse.rs`, all `-z` or NUL-separated):
  - **History:** `log HEAD --use-mailmap -M --numstat -z` with a
    NUL-separated custom format that includes `Co-authored-by` trailers.
  - **Commit count:** `rev-list --count HEAD`.
  - **Signatures:** `log --format=%G?` over the newest 500 commits only.
  - **Files:** `ls-tree -r -l -z HEAD`, plus `check-attr -z --stdin filter`
    for Git LFS.
  - **Historic blobs:** `rev-list --objects --all` piped through
    `cat-file --batch-check`.
  - **Branches:** `for-each-ref`, `--merged`, and
    `rev-list --left-right --count`.
  - **Latest tag:** `describe --tags --abbrev=0`.
  - **Object totals:** `count-objects -v`.
  - **Ownership:** `blame --line-porcelain -w HEAD -- <path>`.
- **Limits.**
  - At most 50,000 commits are loaded. The dashboard says when older
    commits are left out, and the totals still come from `rev-list --count`.
  - Signatures are checked on a 500-commit sample, because verifying a
    signature may start gpg once per commit.
  - At most 30 branches are compared with the default branch, one process
    each.
  - Ownership blames at most 5,000 text files of 512 KiB or less, outside
    LFS. Files git cannot blame are skipped.
  - Commits that change more than 20 files are ignored for change coupling.
- **Threads.** `DashboardController` (GUI) owns all state on the UI thread.
  Reads, summaries, and blames run on a dedicated `dashboard-worker` thread,
  so a long `git log` never delays other git work. Every run carries a
  generation number and a `CancellationToken`. Opening another repository,
  refreshing, or shutting down cancels the run, and its late result is
  ignored. Ownership progress is shared through atomics and drawn by a UI
  timer.
- **Freshness.** Nothing is read while the dashboard is hidden. A new `HEAD`
  marks the data stale; it is read again the next time the dashboard is
  shown. A failed read is not retried automatically; the user retries with
  **Refresh** or **Try again**.
- **No Git output noise.** The dashboard's `GitCli` is not connected to the
  Git output feed, because one blame per file would flood it.
- **Presentation.** The presenter converts the report into a view model:
  short counts, percentages, fractions for bars, and chart outlines as path
  commands in a 1000 × 1000 view box. The Slint UI does all wording (months,
  plurals, "days ago") with `@tr`. Lists are separate `DashboardBridge`
  models that are updated in place.
- **Motion.** Charts grow in when they appear. A one-shot `Timer` flips an
  `appeared` flag after the first frame, because a value set while an
  element is created shows its final state at once. Time charts stay left
  to right in right-to-left languages, like diffs.

## Alternatives considered

- **A git library (gitoxide or libgit2) instead of the CLI.** Rejected, to
  stay consistent with ADR 0006. The CLI already handles mailmap, renames,
  and LFS attributes the way users expect.
- **Computing blame automatically.** Rejected, because it is too slow on
  large repositories. Counting commits per author was rejected as a stand-in
  for ownership, because it measures activity, not what code exists today.
- **Reading all refs (`--all`) for the statistics.** Rejected, because
  remote and stale branches would skew "the project's" activity. `HEAD` is
  what the user is looking at.
- **One big Slint struct with nested arrays.** Rejected, because replacing
  it rebuilds every chart row and restarts their animations.

## Consequences

- The first view of a very large repository takes time: one history pass
  plus a `rev-list --objects --all`. Cards show skeletons in the meantime.
- Statistics follow `HEAD`, so switching branches changes them.
- AI assistance is recognized only for the agents the app knows (author or
  co-author name, or e-mail domain). Other tools are not counted.
- Non-UTF-8 paths are shown with replacement characters, and blaming them
  may fail; such files are skipped.

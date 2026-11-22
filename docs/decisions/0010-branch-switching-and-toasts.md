# ADR 0010: Branch switching and toast notifications

- Status: Accepted
- Date: 2026-11-22

## Context

The toolbar's branch chip should open a menu listing local and remote
branches, with a search field, and switch to the picked branch. Switching is
the first operation that changes a repository, and it has outcomes the user
must hear about (success, git refusing, git failing). Two product decisions
shape it:

- With uncommitted changes, the user decides in a dialog: cancel, switch and
  carry the changes over (only when git would allow it), or stash and switch.
- Results and errors are shown as **toasts**: header (optional), body, icon
  (optional), `dismissable` (closes on its own), and optional actions (a
  toast with actions stays until the user picks one).

Constraints: no blocking work on the UI thread; every user-facing text must
be translatable, but Slint 1.19 only translates `@tr` strings in `.slint`
files; animated elements must not be rebuilt when their model changes.

## Decision

- **Layers.**
  - `domain`: `BranchTarget` (`Local` / `Remote`), its resolution to a
    `SwitchKind` (`Existing` local branch, or `Track` = create a local
    branch tracking the remote one when no local branch of that name
    exists), and `SwitchMode` (`Plain` / `StashFirst`).
  - `application`: a separate **`BranchCheckout` port** for working-tree
    changes (changed paths, paths differing from `HEAD`, switch, create
    tracking branch, stash all), keeping `GitRepository` read-only.
    `PrepareBranchSwitch` (query) finds the changed files the target also
    changes; git refuses a plain switch while there are any, so the dialog
    hides **Switch** then. `SwitchBranch` (command) stashes first when asked,
    then switches.
  - `infrastructure`: `GitCli` implements the port with `git diff
    --name-only`, `git ls-files --others`, `git switch --no-guess -- <name>`,
    `git switch --track -c <local> -- <remote>`, and `git stash push
    --include-untracked -- .` (the explicit `.` is required: with
    `--literal-pathspecs`, which the runner always sets, git leaves untracked
    files out of the stash). Names starting with `-` are rejected.
  - `gui`: `BranchSwitchController` (menu rows, dialog, switching) and
    `ToastController`. Both live on the UI thread; git runs on the
    repository worker. After a switch (or a failed one) the repository is
    reopened so every view shows the new state.
- **Toasts are generic but translatable.** Rust names a `ToastMessage` (plus
  an argument such as a branch name), a `ToastIcon`, and `ToastActionKind`s;
  the `ToastTexts` Slint global turns them into `@tr` strings. The `Toast`
  component itself only shows the strings, icon, and buttons it is given.
- **Toast lifecycle.** `ToastQueue` (pure state) assigns ids and closes in
  two steps: `dismiss` marks a toast as leaving (exit animation), `remove`
  drops it when the component reports the animation finished. Each step
  returns how the list changed, and the controller applies it to a
  `VecModel` in place, so other toasts keep their animation state. At most
  four toasts show; a fifth dismisses the oldest one without actions.
  Auto-dismiss (5 s, paused on hover) and the exit timer are Slint `Timer`s.
  A toast with actions never auto-dismisses; one without actions has a close
  button.
- **Retry starts over.** A failed switch offers Retry and Dismiss. Retry
  repeats the change check rather than the failed command, because a failed
  stash-first switch may already have stashed the changes.

## Alternatives considered

- **Add write methods to `GitRepository`.** Simpler wiring, but every
  read-only consumer and fake would gain write operations.
- **Let git decide and only report refusals.** No dialog; the user would
  learn about conflicts only from an error, with no stash option.
- **Translated strings passed from Rust.** Would need a second translation
  mechanism next to Slint's bundled gettext catalogs.
- **Flexbox (`DirectionalRow`) toast layout.** A wrapped body text makes the
  row's height depend on its width, which Slint 1.19 reports as a binding
  loop; the toast uses `Locale.rtl`-aware absolute positions around a
  fixed-width text column instead.

## Consequences

- The toolbar's other actions are still placeholders; their results can use
  the same toast system.
- Remote names containing `/` are not supported when deriving the local
  branch name (`origin/feature/x` → `feature/x`).
- The stash created by **Stash & switch** is named "Before switching to
  <branch>" (git data, not translated) and is not popped automatically.

# ADR 0038: Branch profiles

- Status: Accepted
- Date: 2026-12-07

## Context

Teams want important branches (for example `main` or a release branch) to
look different while they are checked out, so nobody commits or pushes to
them by mistake, and some branches should ask before they are pushed.
Users give a local branch a *profile*: a name, a color, an icon, an
optional subject, and whether pushing asks for confirmation.

## Decision

- **Storage.** Profiles live in the shared `.gitconfig` (ADR 0017), one
  section per branch, keyed by the branch name, in list order:

  ```ini
  [cherrygit-profile "main"]
  	name = "Production"
  	color = "#d32f2f"
  	icon = "warning"
  	subject = "Deploys on push"
  	confirm-push = true
  ```

  Changes rewrite only these sections (`replace_sections`) and stage the
  file, like description links (ADR 0027). Adding needs repository
  settings to be on. A branch has at most one profile.
- **Domain.** `BranchProfile` validates the branch (non-empty), the name
  (non-empty, at most 60 characters), the subject (at most 200), and the
  color (`#rrggbb`); text is kept on one line. `ProfileIcon` is a fixed set
  of 16 icons with stable ids written to the file. Profiles read from the
  file are always shown: an unreadable color or icon falls back to a
  default and a missing name to the branch name.
- **Readable text.** `readable_text_tone` (domain) picks black or white
  text, whichever has the higher WCAG contrast ratio against the profile
  color; the chosen tone always reaches at least 4.5:1. The GUI maps the
  tone to near-black or white.
- **Banner.** The checked-out branch's profile is shown above the main
  content (above the history's column header and every other screen), so
  it is visible whatever screen is open. It is recomputed whenever the
  repository reloads (checkout, file watcher) from the cached profiles,
  then again once the profiles are read again. It slides open and closed
  (`Theme.profile-banner-duration`) and leaves the tree once closed.
- **Push gate.** `OperationController::push` is the single path for every
  push (toolbar, menu, Commit & Push, Sync, and force push after a
  rejection). When the branch's profile asks for confirmation it opens a
  dialog with the profile and pushes only when accepted; the retry action
  calls `push_now`, so a confirmed push is not asked again. The profile is
  looked up through a closure injected at startup from the repository
  settings controller, which owns the loaded profiles.
- **Editing.** The Profiles page adds and deletes profiles. Branch choices
  are the local branches without a profile; colors come from 12 preset
  swatches or a `#rrggbb` field; a live preview shows the result.

## Alternatives considered

- **Store profiles per clone** (`.git/config` or app data). Private, but
  every teammate would set them up again and a push confirmation meant to
  protect a shared branch would not reach the team.
- **A full color picker** (hue/saturation square). More work and less
  consistent across a team than presets plus a hex field.
- **Ask only for toolbar pushes.** Simpler, but Commit & Sync would push a
  protected branch without asking.
- **Show the banner only on the Changes screen.** It has no title, and the
  history is where most work starts; one place above every screen is
  simpler and always visible.

## Consequences

- A renamed or deleted branch keeps its profile; the page marks it as
  having no local branch, and it can be deleted.
- Profiles match exact branch names; there are no patterns (such as
  `release/*`).
- Profiles cannot be edited in place yet: delete and add again.
- Profile colors are not adjusted for the theme; the text tone keeps them
  readable in both.

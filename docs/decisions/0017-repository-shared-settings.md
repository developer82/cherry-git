# ADR 0017: Repository shared settings and tag folders

- Status: Accepted
- Date: 2026-11-26

## Context

Teams want settings that travel with the repository: git behavior (pull,
merge, diff defaults), editor rules for the diff view, and Cherry Git data
such as tag folders. They must be committed so every clone gets them.

Git never reads a committed file on its own: repository configuration lives
in `.git/config`, which is not versioned. Sharing needs each clone to add
`include.path = ../.gitconfig` (relative paths resolve from `.git/`). Git
deliberately does not do this automatically, because configuration can name
programs to run (`core.fsmonitor`, `core.hooksPath`, `core.sshCommand`,
`!` aliases, filter/diff/merge drivers, credential helpers, nested
includes): including a repository-controlled file lets anyone who can push
run code on every clone.

`.editorconfig` is the EditorConfig standard for editors, not git
configuration. Unknown keys in it are ignored by other tools.

## Decision

- **Files.** Shared settings live in `.gitconfig` and `.editorconfig` at
  the repository root. Repository settings are *enabled* when either file
  exists; there is no disable. Enabling creates missing files with defaults
  (`DEFAULT_SHARED_GITCONFIG`, `DEFAULT_EDITOR_CONFIG`), stages them, and
  never commits.
- **Include on trust.** Enabling adds the include to this clone. Other
  clones see a banner ("shared Git settings that this clone doesn't use
  yet") and apply the file from the Repository Settings dialog, which lists
  every key Cherry Git does not manage and marks those that can run
  programs (`classify_key`). If such keys appear after the include exists
  (for example after a pull), the banner warns again; "Stop applying"
  removes only the `../.gitconfig` include.
- **Allow-list.** The dialog edits only `SharedGitSetting` keys: pull/push/
  fetch, merge/rebase, diff/blame, commit template, submodules, and
  `core.autocrlf` (with a hint that `.gitattributes` is better). Values are
  validated (`normalize`); paths must stay inside the repository. Personal
  keys (`user.*`, signing, credentials) are never offered.
- **Effective values.** `git config --list --show-scope --show-origin -z`
  (git ≥ 2.26) shows each setting's value in this clone and where it comes
  from; a different value outside the shared file is reported as an
  override.
- **Editing.** Git keys are written with `git config --file .gitconfig`
  (keeps comments, git's quoting). `.editorconfig` is edited by a
  line-preserving parser that changes only the `[*]` section; other
  sections are left for hand editing. Every change is staged.
- **Cherry Git data.** Stored in `[cherrygit*]` sections of `.gitconfig`,
  which git ignores:

  ```ini
  [cherrygit-tags]
  	folder = "Releases"
  	folder = "Releases/2026"
  [cherrygit-tag-folder "Releases/2026"]
  	pattern = "v2026.*"
  	tag = "v2026.1"
  ```

  Folders nest (`/` separates names; names cannot contain `/ " \`). A tag
  shows in the folder it was filed in, else in the deepest folder whose
  glob pattern matches (earliest on a tie), else at the top. Entries for
  tags this clone lacks are kept (another clone may have them); "Clean Up
  Missing Tags" removes them. Deleting a folder moves its contents up.
  Cherry Git rewrites only these sections; the rest of the file is kept.
  Description links (`[cherrygit-link "<name>"]`) are stored the same way;
  see ADR 0027.
- **Diff view.** The working tree's `.editorconfig` files (nearest wins,
  `root = true` stops the search) give each diffed file its rules: tabs
  expand to `tab_width`, added lines with trailing whitespace are marked,
  line-ending, final-newline, and byte-order-mark problems are noted, and
  `max_line_length` draws a guide.
- **Layers.** Domain: `Glob`, `EditorConfigFile`, `SharedGitSetting`,
  `TagFolderTree`. Application: ports `RepositoryConfig` (git CLI) and
  `RepositoryFiles` (file system, refusing paths and symlinks that leave the
  repository), queries `LoadRepositorySettings`, `LoadTagFolders`,
  `LoadEditorRules`, commands `EnableSharedSettings`,
  `SetSharedSettingsApplied`, `SetSharedGitSetting`, `SetEditorProperty`,
  `ChangeTagFolders`. GUI: `RepoSettingsController` and the
  `RepoSettingsBridge` global.

## Alternatives considered

- **Pass shared values with `git -c` on every command.** No include
  needed, but command-line git and other tools would not see the settings,
  and Cherry Git would have to filter every command.
- **Include automatically.** Convenient, but runs untrusted configuration
  without consent.
- **A separate `.cherrygit` file** for Cherry Git data. Cleaner separation,
  but one more file at the root; git already ignores unknown sections.
- **Tag folders from tag-name prefixes** (`release/v1`). Needs no storage
  but cannot organize existing tags.

## Consequences

- Enabling changes the working tree (two staged files) and this clone's
  `.git/config`.
- In linked worktrees the include resolves to the main worktree's
  `.gitconfig`.
- Older git (< 2.26) lacks `--show-scope`; effective values then fail to
  load and the dialog reports an error.

# ADR 0035: File operations in the file tree's context menu

- Status: Accepted
- Date: 2026-12-07

## Context

Users asked for a right-click menu on the sidebar file tree (ADR 0034) with
the usual file actions: Open, Copy, Cut, Delete, Rename, Reveal in
Finder/Explorer, Discard changes, and two AI items (add the file to the
agent's context, and explain its changes in a new agent session).

The app could already read and write single files (`RepositoryFiles`),
discard changes (`ChangeFiles`), open a folder in the file manager
(`FolderOpener`), write clipboard text (`Clipboard`), and pin files in the
side agent chat (`ContextItem::File`). It could not copy, move, rename, or
trash files and folders, or show a file selected in the file manager.

## Decision

- **New `FileEntries` port** (`exists`, `copy`, `rename`, `trash`) in
  `application`, implemented by `infrastructure::FsFileEntries`. It refuses
  paths that leave the repository, and treats a symbolic link as a link: it
  is copied, renamed, or trashed itself, never followed. A new port keeps
  the many `RepositoryFiles` fakes unchanged.
- **Naming rules in `domain::services::file_entries`**: name checks (empty,
  separators, `.`/`..`), "name copy" / "name copy 2" for copies, keeping a
  file's extension last. The `ManageFileEntries` use case adds the rules
  that need the file system (taken names, case-only renames, moving a
  folder into itself).
- **In-app clipboard for Cut/Copy/Paste.** Cut and Copy remember the entries
  in the file tree controller, and **Paste** copies or moves them inside
  the repository. The system clipboard is not used for files: putting file
  references on it needs native code on every OS (NSPasteboard file URLs,
  `CF_HDROP`, `text/uri-list`), and pasting files from outside the
  repository would bypass the repository boundary checks. **Copy Path**
  and **Copy Relative Path** put the absolute or repository path on the
  system clipboard as text.
- **Remote file URLs** reuse the remote URL parsing behind commit links
  (`domain::services::commit_link`): `file_web_url` builds the per-host
  address and `split_remote_branch` splits `origin/feature/x` at the
  longest matching remote name. A `RemoteLocator` port (remotes, a
  remote's URL, the checked-out branch's upstream) is implemented by
  `GitCli`, and the `LocateRemoteFile` query runs on the repository worker.
  The default branch is the upstream, not the snapshot's main remote,
  because the branch may live on a fork; without an upstream the branch
  picker opens.
- **Delete moves to the Trash** through the `trash` crate (MIT). On macOS
  its `NSFileManager` method is used rather than the Finder AppleScript
  default, which would ask the user for automation permission. Deleting
  asks first (`ConfirmKind::TrashEntry`).
- **Reveal** adds `FolderOpener::reveal`, whose default opens the folder
  holding the item. The system adapter runs `open -R` on macOS and
  `explorer /select,` on Windows. Linux has no file-manager-neutral way to
  select an item, so `xdg-open` opens the parent folder.
- **Rename in place.** The row's name becomes a `TextInput`. Name rules are
  checked as you type, a taken name is reported when Enter is pressed, and
  the problem shows as text under the tree.
- **Neighbours through closures** (`FileTreeLinks`): editor tabs follow
  renamed or moved files and close when their file is trashed (except tabs
  with unsaved changes), discarding goes through `ChangesController` (same
  confirmation, refresh, and error handling as the Changes view), and the
  AI items reach the side agent chat through a hook set after it is built.
  **AI: Explain changes** starts a new chat with only that file pinned
  (`SideAgentController::ask_in_new_chat`).
- **Right-click selection**: Slint's `ContextMenuArea` takes the right
  button press, so the row cannot be selected when the menu opens. Each
  menu item selects its row when it is chosen instead.

## Alternatives considered

- **OS file clipboard**: interoperable with Finder and Explorer, but needs
  per-OS native code and `unsafe` FFI (the workspace forbids `unsafe`).
- **Permanent delete**: no new dependency, but a mistake cannot be undone
  outside git, and untracked files cannot be recovered at all.
- **A rename dialog** (like the tag folder dialog): simpler focus handling,
  but slower to use than renaming in the row, which is what file managers
  and editors do.
- **Opening a terminal agent tab for "Explain changes"**: terminal agents
  have no way to take an opening prompt yet; the side chat already pins
  files and runs prompts.

## Consequences

- One new runtime dependency (`trash`), listed in `docs/oss.md`.
- Pasting files copied in Finder or Explorer into the tree, and the other
  way round, is not supported.
- On Linux, Reveal opens the folder without selecting the item.
- File changes run one at a time on the repository worker; the tree lists
  the files again and the repository reloads afterwards.

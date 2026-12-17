# Cherry Git 0.1.0 — release notes

## Features

- Custom title bar with window controls (close, minimize, maximize), menu
  labels, window title, and dark/light theme toggle.
- Dark and light color themes; the app follows the OS color scheme until you
  pick a theme.
- Your theme choice is remembered between sessions (saved in a per-user
  settings file).
- Rounded window corners (native on macOS and Windows 11; drawn by the app on
  Linux).
- Animated maximize on macOS (double-click the title bar or use the green
  button).
- Animated cross-fade when switching between dark and light themes.
- Glass-style window controls that gray out when the window is not focused
  and fade back to color on hover.
- Toolbar under the title bar with branch selector, Fetch / Pull / Push,
  Branch / Merge / Rebase, Stash / Pop, a commit filter field, and Terminal /
  Agent toggles. Buttons collapse to icons in narrow windows.
- Status bar at the bottom of the window showing the branch, ahead/behind
  counts, changed and staged files, keyboard hints, and agent status
  (placeholder data for now).
- Status bar repository size (the `.git` folder) and directory size (the
  whole repository folder, including build output and dependencies), in
  B to PB. Measured in the background when a repository opens, after
  reloads (at most about once a minute), and every 5 minutes; each can be
  hidden in the settings (**Status bar** section).
- Main window layout with three parts: a sidebar (repository, Changes /
  History, branches, remotes, pull requests, tags, stashes, submodules,
  worktrees), the commit history with a colored commit graph and a terminal
  panel underneath, and an inspector with commit details (changed files and
  diff) and the agent chat (placeholder content for now).
- Three inspector layouts: Tabs, Stacked, and Floating (agent as a floating
  card over the history).
- The Terminal and Agent toggles show and hide their panels.
- Panes adapt to narrow windows down to the 900px minimum width.
- Resizable panes: drag the borders to resize the sidebar, the inspector,
  the terminal panel, and (in the Stacked layout) the agent. Double-click a
  border to restore its default size; arrow keys resize a focused border.
- Panel sizes are remembered: the sidebar, inspector, terminal, Stacked
  agent, and Changes file list keep the size you dragged them to when they
  are reopened and the next time the app starts.
  The commit history always keeps a usable minimum size.
- Resizable history columns: drag the borders between column headers to
  resize the Graph, Author, Date, and Commit columns; the Description column
  takes the rest. Double-click a border to restore the default width.
- Show or hide history columns: right-click the column headers for a menu
  of the column names, and choose one to hide or show it (Graph, Author,
  Date, Commit; Description always stays).
- Unpushed commits stand out in the history with a tint and an up-arrow,
  and a "N to push" button in the Description header lists only the
  commits Push would send (click it again to see every commit).
- A **Current branch** button next to it lists only the checked-out
  branch's history (with the uncommitted changes), hiding commits that are
  only on other branches.
- Settings dialog, opened from the gear button in the title bar
  (after the theme toggle): choose the
  System, Light, or Dark theme (System follows the OS appearance again) and
  the inspector layout (Tabs, Stacked, or Floating).
  Close it with ×, Escape, or a click outside. It opens and closes with an
  iOS-style animation (dimmed background fades; the card fades in and
  settles from slightly enlarged).
- Multi-language interface: English (US) by default, plus Spanish, Chinese
  (Simplified), Hindi, Russian, and Hebrew. Pick the
  language from the dropdown list in Settings; it applies immediately (no restart) and is
  remembered between sessions.
- Full right-to-left layout for Hebrew: panes, toolbars, rows, and texts are
  mirrored, while window controls, code, diffs, terminal output, and file
  paths keep their usual left-to-right order.
- Works with real Git repositories through the Git client installed on the
  computer. The sidebar, commit history and graph, commit details with
  changed files and diffs, toolbar, status bar, and window title show the
  open repository.
- Repository menu on the sidebar's repository card: a list of recent
  repositories (most recently used first, with their branch),
  "Open repository…" with the native folder chooser, and "Clone…" (coming
  later).
- Click a sidebar section header (Branches, Remotes, Tags, …) to collapse
  or expand it, with a short slide animation.
- Click a commit in the history to see its details; click a changed file to
  see its diff. Uncommitted changes (including untracked files) are shown as
  the first row.
- Welcome screen when no repository is open, and a new "On startup" setting
  to start with the Welcome screen (default) or reopen the latest
  repository.
- Cherry Git logo on the Welcome screen, matching the light or dark theme.
- Personalized Welcome greeting: "Good Morning/Afternoon/Evening/Night,
  NAME!" by local time of day, using the first name from your Git `user.name`,
  otherwise from your operating-system full name or login name (no name if
  none is available).
- Welcome screen Start and Recent columns: open a local repository, clone a
  repository, initialize a new repository, or reopen a recently used
  repository with one click.
- Application version shown at the bottom of the Welcome screen.
- Clear error notes when a repository cannot be opened (Git missing, folder
  not found, not a Git repository).
- Commit authors' profile photos in the history's Author column and the
  commit details, found by email address: GitHub (private commit addresses
  and, for github.com repositories, the commit's account), GitLab.com,
  Gravatar, Libravatar, and the website icon of work email domains, falling
  back to initials. Photos fade in as they arrive, load in the background,
  and are cached on disk (refreshed after 30 days). Turn them off in
  Settings → Author photos to keep email addresses private.
- Settings → Storage shows how much disk space cached data uses, with
  buttons to clear author photos or the whole cache.
- The settings dialog scrolls when the window is too short.
- Built-in terminal in the bottom panel: your own shell (zsh, bash,
  PowerShell, …) opens directly in the repository folder. Run git or any
  other command, including full-screen programs like `less` and `vim`, with
  colors, scrollback, resizing, and paste.
- Git output tab: see every git command Cherry Git runs for you, with error
  output for failed commands.
- Clear button for the terminal and the Git output.
- The mouse wheel scrolls AI agent CLIs (such as Claude Code) and other
  programs that use the mouse in the terminal; Shift + wheel always scrolls
  the terminal's history.
- Mouse clicks and dragging reach terminal programs that use the mouse.
- A scrollbar on the terminal's right edge scrolls through its history.
- Select terminal text with the mouse (double-click for a word, triple-click
  for a row) and copy it with ⌘C / Ctrl+Shift+C; hold Shift to select in
  programs that use the mouse.
- Maximize the terminal panel to fill the main column, and restore it to a
  panel, with the button next to Clear.
- Open several terminals side by side as tabs with the **+** button in the
  bottom panel; each keeps running while you look at another.
- Right-click a commit in the history for a context menu; **Copy** puts the
  commit's abbreviated SHA (as shown in the table) on the clipboard.
- **Checkout** in a commit's context menu checks out that commit (detached
  `HEAD`), asking first whether to keep or stash uncommitted changes.
- **Checkout** in a sidebar branch's context menu (right-click a branch under
  Branches) switches to that branch, asking first whether to keep or stash
  uncommitted changes.
- **Checkout** in a remote branch's context menu (right-click a branch under
  Remotes) switches to its local branch, creating one that tracks the remote
  branch if there is none yet.
- **Merge _branch_ into _current_** in a sidebar branch's context menu merges
  that branch into the checked-out one right away (fast-forward when
  possible); the label names both branches.
- Stashes open in the inspector: click a stash in the sidebar to see its
  message, date, changed files (including the untracked files it saved),
  and each file's diff against the commit it was made on. **Pop**,
  **Apply**, and **Delete…** in the inspector (and **Apply stash**, **Pop
  stash**, and **Delete stash…** in the stash's context menu) work on that
  stash, not only the latest one; Delete asks first. Each stash in the
  sidebar shows how long ago it was made.
- Settings → AI agent: choose the AI coding agent (Claude, Codex, Gemini,
  Copilot, OpenCode, Qwen, Amp, Crush, Hermes, Kimi, or Cline) Cherry Git will use for background work on
  your repository, or None. Cherry Git detects which agents are installed —
  including ones only on your shell's `PATH` — and dims the others as "Not
  installed". The choice is remembered between sessions.
- Branch switching from the toolbar: click the branch selector for a menu of
  local and remote branches with a search field and keyboard navigation.
  Picking a remote branch creates a local tracking branch when needed. With
  uncommitted changes, a dialog lets you cancel, take the changes along (when
  Git allows it), or stash them and switch. After the switch the history
  scrolls to the new branch's commit.
- Notifications (toasts) in the bottom corner of the window report results
  and errors; informational ones close on their own, others offer actions
  such as Retry.
- Toolbar repository operations, run in the background with a busy
  indicator and result toasts:
  - Fetch all remotes (prunes deleted branches, fetches tags), with Cancel.
  - Pull following your `pull.rebase` / `pull.ff` settings (fast-forward
    only when unset, then Merge or Rebase on request); uncommitted changes
    can be stashed around the pull. Cancel while it runs.
  - Push, setting the upstream on the first push; a rejected push offers
    Pull or a confirmed, safe force push (`--force-with-lease
    --force-if-includes`). Cancel while it runs.
  - Push to… (the arrow beside Push, or the Repository menu): choose the
    remote and an existing remote branch, or type a new name. Creating a
    remote branch asks first, and tracking it is optional.
  - New branch dialog with live name checking, a choice of starting point
    (current commit, any branch, or the commit selected in the history), and
    switching to it.
  - Merge dialog (fast-forward if possible, always a merge commit,
    fast-forward only, or squash) and Rebase dialog; uncommitted changes are
    stashed around the operation on request.
  - Stash dialog (message, untracked files) and Pop of the latest stash.
- Sign-in prompts inside the app for HTTPS user names, passwords and tokens,
  SSH key passphrases, and new SSH host keys (after your credential helper
  and ssh-agent).
- Banner for unfinished merges, rebases, cherry-picks, reverts, and stash
  applies, with Resolve conflicts, Continue, and Abort.
- Conflict resolver: list of conflicted files, current and incoming sides of
  each conflict side by side, keep one side or both (in either order) per
  conflict or for all, editable result, whole-file choices for deleted and
  binary files, Mark resolved, then Continue.
- Terminal AI assist: type `#` and a request at an empty terminal prompt
  (zsh, bash, PowerShell, or cmd) to ask your AI agent. It answers with a
  command for your shell (or several steps) that runs only after you approve
  it (Run, Insert to edit first, Copy, or Dismiss), or with a short answer.
  Multi-step answers run one step at a time and stop when a step fails.
  Destructive commands are flagged and need a second confirmation. An empty
  prompt shows the hint "Type # to activate your AI agent".
- The assist box opens inline, right under the prompt line, like terminal
  output: the terminal scrolls up to make room when the prompt is at the
  bottom. Once the agent answers, the box shows just the command with Run,
  Insert, Copy, and Dismiss on the right (or just the answer text);
  destructive commands get a red box with a warning icon. Any file
  deletion counts as destructive (`rm file`, `git rm`, `git clean`,
  `find -delete`, …), along with discarding changes, deleting references,
  and container removal.
- The agent reads repository files only with your permission (ask, always,
  or never; "Auto-allow this session"), never changes files or runs commands
  itself, and gets the visible terminal output with passwords, tokens, and
  keys masked.
- New Settings section, Terminal AI: turn assist on or off, choose the
  trigger character, set repository file access, and hide secrets.
- Agent chat in the inspector: chat with your AI agent about the open
  repository. Answers are formatted (lists, code, clickable commit ids and
  branch names), and the agent shows what it is doing while it works (with
  Stop). Proposed commands run only when you click: in the background with
  live output, in the terminal, typed into the terminal, or copied; "Run
  all steps" runs them in order. Destructive commands ask first. After a
  run the agent sees the result and suggests what comes next.
- Quick prompt bubbles above the message box: the agent's suggested
  follow-ups after each answer, or prompts that fit the repository state in
  a new chat.
- Put commits, branches, the uncommitted changes, conflicts, and errors in
  the agent's context: type `@`, drag history rows onto the panel (a
  bubble under the pointer shows the commit's short id or "N Commits"), mark
  rows with Cmd/Ctrl- or Shift-click, or use "Add to agent chat". Explain
  and Review in the commit details, "Ask agent" in the conflict resolver,
  and "Ask agent" on failed-operation toasts ask the agent directly.
- "AI: Summarize commit…" in a commit's right-click menu opens the agent
  chat with that commit in context and asks the agent to summarize it.
- Agent chat history: Cherry Git starts every launch with a new
  conversation, and keeps each repository's earlier conversations. The
  clock button in the agent panel lists them (searchable, with how long ago
  each changed); pick one to continue it, or delete it. New chat keeps the
  previous conversation in the history. ⌘I / Ctrl+I opens the chat.
- Right-click one of your messages in the agent chat to copy it, send it
  again, or branch: a new conversation with everything before that message,
  which you can edit and send. Your messages, code blocks, and
  commands with their output can be selected, and a selection in an answer
  can span paragraphs and list items.
- In the agent chat's message box, Up and Down browse your earlier messages,
  as in the commit box; going down past the newest restores your text.
- Auto-run for the agent chat: a switch in the panel header lets the agent
  work on its own — its commands run by themselves, it sees the results and
  continues (inspect, act, fix, repeat) until the task is done. Destructive
  commands still ask first, Stop ends the loop, and it pauses after 20
  rounds until you continue.
- Redesigned Settings: a sidebar with four categories (General, AI,
  Display, Storage) instead of one long list, and a search field (⌘F /
  Ctrl+F) that finds settings across all categories by title, description,
  or option name in any interface language.
- Interface font setting (Settings → General → Font): pick any installed
  font for the application's interface text. The default is the system
  font (SF Pro on macOS, Segoe UI on Windows, the sans-serif font on
  Linux). The terminal, diffs, commit hashes, and paths always use a
  monospace font: VS Code's editor font (Monaco or Menlo on macOS, Consolas
  or Courier New on Windows, the system monospace font on Linux).
- Click a tag in the sidebar to select it and jump to its commit in the
  history.- Repository settings: Git and editor settings committed with the
  repository in `.gitconfig` and `.editorconfig`, shared by every clone.
  Turn them on from the new Repository Settings dialog (⌘⇧, or
  Ctrl+Shift+,, the repository card's context menu, or Settings →
  Repository); Cherry Git creates and stages the files. Edit recommended
  pull, push, fetch, merge, rebase, diff, blame, and commit settings and the
  EditorConfig `[*]` section, see the value Git uses in this clone and
  where it comes from, and spot local overrides.
- Shared Git settings apply in a clone only after it opts in: a banner
  offers to review and apply them, and warns about keys that can make Git
  run programs.
- Tag folders: right-click Tags → Create Folder… to group tags into nested
  folders, with optional name patterns (`v2026.*`). Drag tags and folders
  between folders or use the Move To menu. Folders are stored in the shared
  `.gitconfig`.
- The diff view follows `.editorconfig`: tab width, trailing-whitespace
  markers, line-ending, final-newline, and byte-order-mark notes, and a
  `max_line_length` guide.
- Repository icon: choose a picture for a repository on the new Icon page
  of the repository settings, then drag and zoom it inside a circle. It is
  saved as a small 128 × 128 `icon.gitcherry.png` at the repository root
  and staged, so committing it shares the icon with the team; the sidebar
  shows it in a circle next to the repository name. Without an icon the
  initials show as before.
- Click a branch (local or remote) in the sidebar to select it and jump to
  its tip commit in the history. The checked-out branch is selected when a
  repository opens and is marked with a check icon.
- The terminal panel (Terminal and Git Output tabs) and the right-hand
  inspector (commit details and agent) start closed. They open only when you
  ask: the Terminal or Agent toggle, selecting a commit, or clicking a
  branch or tag.
- The inspector and the terminal panel slide in and out when shown or
  hidden, instead of appearing and disappearing at once.
- Close the inspector with its close button (×), in the tab strip or next to
  the commit title; select a commit again to reopen it.
- Sharper, native-looking text: the interface now draws text with the
  operating system's font rasterizer (through the Skia renderer), so it
  matches the weight and crispness of other applications, most visibly on
  non-Retina displays.
- Changes screen: pick **Changes** in the sidebar to see unstaged, staged,
  and conflicted files with the diff of the selected file, in place of the
  history (the two cross-fade).
- Stage and unstage files one at a time or all at once, with the mouse or
  the keyboard (Space, Up/Down).
- Stage, unstage, or discard single hunks from the diff.
- Discard unstaged changes of a file, a hunk, or everything, always after
  confirming (untracked files are deleted; staged changes and ignored files
  are kept).
- Commit from the app with a multi-line message, a summary length hint, and
  Cmd/Ctrl+Return. Hooks run; their output shows when they fail.
- Split Commit button with a menu: Commit, Commit (Amend), Commit & Push,
  and Commit & Sync (commit, pull, then push).
- Amend the last commit (reword it or add staged changes) from the Commit
  menu, after confirming when that commit was already pushed.
- AI commit messages: the sparkle button in the commit box has the chosen
  AI agent write a message for the staged changes (or all changes when
  nothing is staged) in the background, following the style of recent
  commits, while a ribbon of light circles the message box. The button
  becomes a stop button meanwhile (stopping keeps the message as it was).
  A replaced message can be restored with Undo.
- The agent chat's message box shows the same circling ribbon of light
  while the agent works.
- The Changes screen, history, sidebar, and status bar follow files changed
  outside the app (editors, terminals, other git tools) as they change.
- The window opens where you left it: its size, position, display, and
  maximized state are remembered between sessions. On first start it covers
  80% of the primary display, centered; a window whose display is gone opens
  centered on the primary display.
- On macOS the application menus are in the system menu bar instead of the
  window's title bar, and the application menu is named "Cherry Git". File,
  View, Repository, and Branch hold the app's existing actions, and
  Settings… (⌘,) is in the Cherry Git menu.
- The Settings and Repository settings dialogs lay out every setting in two
  aligned columns: title and description at the reading start, and the
  control in a fixed-width column at the reading end. Lists, text fields,
  and segmented choices share one width, and buttons share another.
- Dashboard screen (first in the sidebar's workspace list) with insights
  about the open repository, drawn as animated charts and gauges:
  - headline numbers with trends against the previous period;
  - commits over time, lines added and deleted, a contribution calendar
    with streaks, and a weekday × hour punch card;
  - top contributors, working hours per author, weekends and time zones,
    and AI-assisted commits;
  - languages, hotspots, churn, files that change together, the largest
    files now and in history, and storage health (Git LFS);
  - active, stale, merged, gone, and local-only branches, and release
    cadence and unreleased commits;
  - commit hygiene (Conventional Commits, fix ratio, merge commits, signed
    commits), commit types and sizes, and the largest commits;
  - on-demand code ownership with a bus factor (`git blame`, cancellable).

  A range picker switches between 30 days, 90 days, 1 year, and all
  history.
- New **Sidebar → Branch layout** setting (Settings → Display): **Flat**
  lists local branches by their full names as before; **Folders** groups
  them into collapsible folders at each `/` (`feature/help` shows as
  **help** in a **feature** folder), with branch counts per folder. Folders
  holding the checked-out branch open automatically.
- The **Folders** branch layout also groups the sidebar's **Remotes**
  section: each remote (such as `origin`) is a folder, with its branches
  nested at each `/` like local branches.
- The sidebar's **Remotes** section now also shows in repositories without
  a remote: it says no remotes are set up and offers **Add remote…**, which
  opens a dialog asking for the remote's name (`origin` by default) and URL
  and runs `git remote add`.
- The toolbar's **Pull** button now shows how many upstream commits are
  waiting to be pulled, next to the **Push** button's count of commits to
  push.
- The **Push** count also shows for a branch that has no upstream yet (for
  example right after adding a remote): it counts the commits no remote has.
- The Push and Pull count badges pop in when they appear (and out when
  they clear), and count to the new number when it changes.
- **Readme** screen: when a repository has a `README.md` (any case) at its
  root, a **Readme** entry below **Dashboard** in the sidebar shows it as
  formatted text — headings, lists, task lists, quotes, code blocks, tables,
  and inline styles. Web links open in the browser. **Settings → Display →
  Sidebar → Show Readme** hides the entry.
- **View → Welcome screen** (macOS menu bar) shows the Welcome screen in the
  main view, even while a repository is open; picking a sidebar screen or
  opening a repository from it returns to the repository.
- Keyboard shortcuts: **⌘J** (Ctrl+J on Windows and Linux) shows or hides the
  terminal; **Up / Down Arrow** move the history selection; **⌘C** (Ctrl+C)
  copies the selected commit's SHA; **Esc** closes the open commit's
  details. **⌘I** (Ctrl+I) still opens the agent
  chat.
- **About Cherry Git** (macOS application menu, Help menu on Windows and
  Linux) opens an About dialog with the Cherry Git logo, the version with
  its build number and date, a short description, update checking, links
  (website, source code, feature requests) with their addresses, an
  expandable **System Information** section, **Report a Bug**, **Open Logs
  Folder**, and **Copy System Information** with a status line, the credits
  and copyright notice, and Slint's attribution.
- **What's New** dialog with the release notes bundled with the app.
- **Open Source Licenses** dialog: every third-party component shipped with
  Cherry Git, searchable, with its full license texts.
- Diagnostic logs are also written to a size-limited file in the per-user
  log folder (`~/Library/Logs/cherry-git` on macOS).
- Commit row context menu actions, grouped by dividers: **Branch…**,
  **Tag…** (lightweight or annotated, optionally pushed), **Bookmark…**,
  **Merge…**, **Rebase…**, **Cherry Pick** with **Continue** / **Abort
  cherry pick**, **Reset <branch> to this commit** (soft, mixed, or hard),
  **Reverse commit…** (commit or only stage the revert), **Create Patch…**,
  **Archive…** (zip or tar.gz), and **Copy full SHA-1**.
- Commit bookmarks: a **Bookmarks** sidebar section lists bookmarked
  commits; click one to jump to it in the history, right-click to remove
  it. Bookmarks are kept per repository by Cherry Git.
- Optional **Branch / Tag** history column (off by default; turn it on from
  the column headers' right-click menu). It labels each run of commits with
  the branch or tag it belongs to, with a "+N" count and tooltip for extra
  references, and a line joining the label to the commit graph.
- **Driver View** for the commit graph (off by default; turn it on from the
  history column headers' right-click menu): commit nodes show the author's
  photo or initials in a larger circle ringed in the branch line's color.
- **Idle train** (on by default; Settings → Display → History): when
  Cherry Git sits in view but unused for two minutes, a little steam train
  drives up the commit graph along its branch lines, scrolling the history
  to the top, and drives off the screen. At every split it picks its way at
  random, so each trip takes a different route. Press ⌘⇧T (Ctrl+Shift+T on
  Windows and Linux) to send one right away.
- More commit row context menu actions: **Copy link to this commit**
  (the commit's page on GitHub, GitLab, Bitbucket, Azure DevOps, or another
  host of the main remote), **Create worktree from this commit…** (a linked
  worktree with the commit checked out, detached), and **Compare against
  working directory** (the working directory's differences from the commit,
  shown in the inspector).
- **Automatic fetch**: the open repository's remotes are fetched quietly
  when it opens, every minute (configurable), and when the window gains
  focus, so ahead / behind counts stay current. A failure shows one toast
  with Retry.
- Right-click a worktree in the sidebar for **Delete worktree…** (asks
  first; worktrees with uncommitted changes or untracked files are never
  deleted).
- **Description links**: repository settings can hold rules (name, regular
  expression, and a link with a `{value}` placeholder) that turn text in
  commit messages, such as Jira ticket ids, into links that open in the
  browser, in the history list and the commit details. The rules are shared through the committed `.gitconfig`, and the
  commit details now show the whole commit message, not only its subject.
- **Branch profiles**: a new **Profiles** page in the repository settings
  gives local branches a name, color, icon, and optional subject. While a
  branch with a profile is checked out, its profile is shown in its color
  above the main view, and a profile can ask for confirmation before the
  branch is pushed. Profiles are shared through the committed
  `.gitconfig`.
- **Ahead / behind pills in the sidebar**: each local branch out of sync with
  its upstream shows a green `↑ n` pill (commits to push) and / or an amber
  `↓ n` pill (commits to pull) at the end of its row; branches level with
  their upstream show nothing.
- **Clone a repository**: **Clone…** in the sidebar's repository menu,
  **Clone a repository…** on the Welcome screen (or
  **File → Clone repository…** in the macOS menu bar) asks
  for the repository URL, the folder to clone into, and the new folder's
  name (filled in from the URL), then clones in the background with a
  cancellable progress toast, asking for credentials when needed, and opens
  the cloned repository. Failures offer Retry with the same values.
- **Initialize a new repository**: **Initialize a new repository** on the
  Welcome screen (or **File → Initialize a new repository…** in the macOS
  menu bar) picks a folder with the system folder chooser, runs `git init`
  in it, and opens the new repository.
- **Delete a local branch**: right-click a branch in the sidebar for
  **Delete _branch_…**. It asks first, deletes merged branches at once, and
  asks again before deleting a branch with unmerged commits. When the
  branch tracks a remote branch, a checkbox also deletes that one on the
  remote (with Retry if it fails).
- **Delete a remote branch**: right-click a branch under Remotes in the
  sidebar for **Delete _branch_…**; after confirming, it is deleted on the
  remote (with a cancellable progress notification and Retry on failure).
- **Commit message history**: in the commit box, Up and Down browse the
  repository's previous commit messages, like a shell's history; going back
  down past the newest restores the message you were typing.
- **Reveal the repository folder**: right-click the checked-out branch in
  the sidebar for **Reveal in Finder** (macOS) or **Reveal in Explorer**
  (Windows and Linux) to open the repository's folder in the file manager.
- **Auto stage**: a new setting (Settings → General → Commits, off by
  default). When nothing is staged, Commit stages all changes first; when
  some files are staged, only those are committed.
- **Updates**: Cherry Git checks its GitHub releases for a newer version
  shortly after it opens and once a day, quietly. **Check for updates…**
  (Help menu: in the macOS menu bar, or in the title bar on Windows and
  Linux) checks now, with "Checking for updates…" and a spinner in the
  title bar. When an update exists, an **Update** button in the title bar
  downloads it ("Downloading update… NN%"), verified against the release's
  SHA-256 checksums; **Update Now** then installs it and restarts the app.
  A downloaded update is offered again after a restart. A new setting,
  **Include beta versions** (Settings → General → Updates, off by default),
  also offers prerelease versions.
- **Help menu** on Windows and Linux: the title bar's Help label now opens
  a menu with **About Cherry Git** and **Check for updates…**.
- **Manage repository history**: **Manage History…** in the repository menu
  opens Settings on a new **History** category listing the recent
  repositories with their icon, name, folder, and last commit date. Pin a
  repository to keep it at the top of the repository menu and the Welcome
  screen (pinned ones never drop off the list), order the pinned ones by
  dragging them or with their arrow buttons, remove single repositories, or
  clear all unpinned ones after a confirmation.
- **Working-tree stats in the sidebar**: the checked-out branch under
  **Branches** shows the size of the uncommitted changes, for example
  `5 files +128 −34` (changed files, lines added, lines deleted), before its
  ahead / behind pills. It updates as files change and fades out when the
  working tree is clean.
- **Terminal sessions per repository**: switching repositories no longer
  closes the terminal. Each repository keeps its own terminal tabs running
  in the background and brings them back, as you left them, when you
  return. Sessions last until Cherry Git quits. A new setting, **Keep
  terminal sessions** (Settings → General → Terminal, on by default), turns
  this off.
- **Terminal symbols**: block elements, Powerline separators, and symbols
  such as `⏵` and `⎿` are drawn by the terminal itself, so agent logos and
  status lines show correctly without a Nerd Font. On macOS the code font
  is now Menlo (Monaco lacks many of these symbols).
- **AI agents in terminal tabs**: a new **Agent** button next to + starts
  your AI coding agent (Claude Code, Codex, Gemini CLI, Copilot CLI,
  OpenCode, …) in its own terminal tab; its menu lists every installed
  agent with its logo, in three columns: a new session, the last
  conversation, or a new worktree on its own `agent/…` branch. Each agent tab shows whether the
  agent is working, needs your input, or has finished (Claude Code and
  Codex report this themselves; other agents are followed from their
  terminal output). The repository menu and the status bar show agents
  busy in other repositories, and a desktop notification tells you when an
  agent finishes or needs you while you are looking elsewhere; clicking it
  takes you to the agent (setting: **Notify about agents**, Settings →
  General → Terminal).
- **Closing terminal tabs**: Terminal and agent tabs now have a close
  button. Cherry Git asks before closing an agent that is working or
  waiting for you, before switching repositories would stop agents (when
  terminal sessions are not kept), and before quitting while agents are
  working.
- **File tree**: a new **Files** entry in the sidebar shows every file of
  the repository as a tree in the sidebar, in place of the branches, tags,
  and other sections, with uncommitted changes marked (status letter on
  files, a count on folders). Ignored files are left out.
- **Quick file editor**: double-click a file in the file tree, a commit's
  file list, a diff header, or the conflict resolver (or choose **Edit** in
  the Changes list's context menu) to make a small change without leaving
  Cherry Git. Files open in tabs with syntax highlighting for some 200
  languages, in the app's light or dark colors. Saving keeps the file's
  line endings and permissions, and asks first if the file changed on disk. Each repository keeps its open files while you switch between repositories. A toolbar saves, undoes and redoes, cuts, copies, pastes, and discards unsaved changes. Typing stays quick in large files, and their colors show up first where you are looking. Change markers beside the line numbers show, as in VS Code, which lines you added, modified, or deleted since the last commit, and follow your edits as you type.
- **File tree context menu**: right-click a file or folder in the file tree
  to open, cut, copy, and paste it (copy and move within the repository),
  copy its full or relative path or its web address on a remote branch
  (**Copy Remote File URL**, or **Copy Remote File URL From…** to pick the
  branch; GitHub, GitLab, Bitbucket, Azure DevOps), rename it in place, move it to the Trash (Recycle Bin on
  Windows), reveal it in Finder or Explorer, or discard a file's changes.
  **AI: Add to context** pins a file in the agent chat, and **AI: Explain
  changes** starts a new chat that explains a changed file's uncommitted
  changes. F2, Delete, and ⌘/Ctrl+X, C, V work on the selected row.
- **Diff options**: every diff (Changes screen and commit details) has a
  **Full file** option to show the whole file with its changes marked, not
  only the changed parts, and a **Unified | Side by side** switch to show
  the old and new file next to each other. Hunk buttons keep working in
  both, and the choice is remembered.
- **File history, comparisons, and timeline**: the file tree's context menu
  gains **Open Changes ▸** (compare a file with its previous version, with
  any commit that changed it, or with a branch or tag), **File History**
  (the commits that changed a file or folder, with an **Uncommitted
  changes** row, and Diff, File, and Blame views of each commit), **Open
  Timeline** (a chart of a file's commits per author, sized by lines
  changed, over the last month, six months, year, or all time), and **Open
  Remotely ▸** (open a file or folder on its remote branch, on a branch or
  tag you pick, or as a permanent link to the checked-out commit). Renames
  are followed, and the chosen view and period are remembered.
- **Hide sidebar entries**: **Settings → Display → Sidebar** gains **Show
  Dashboard** and **Show Files** switches (next to **Show Readme**), all on
  by default. Hiding the entry of the screen that is shown switches to
  History.
- **Native-looking window controls on Windows and Linux**: the title bar
  shows Windows-style minimize, maximize/restore, and close buttons at the
  right edge (left in Hebrew) instead of the macOS traffic lights, which
  stay on macOS only.
- **Title bar menus on Windows and Linux**: File, Edit, View, Repository,
  Branch, and Help now open menus with the same actions as the macOS menu
  bar (open, clone, and initialize repositories; copy the commit ID;
  settings; theme, terminal, and agent; fetch, pull, push, and stash; new
  branch, merge, and rebase; About and Check for updates). Unavailable
  entries are grayed out, and the arrow keys move through and between
  menus. While a menu is open, hovering another menu's label opens that
  menu, as in native menu bars.
- **Monaco code editor**: the file editor, diffs, files and blames in the
  file history, and the conflict resolver now use the editor from VS Code,
  built into the app. It adds syntax colors to every diff, file, and blame,
  find and replace, selection across the whole file, and an undo history
  for each tab. On Linux with Wayland, or without a system web view, the
  app keeps its simpler code views.
- **Image and video previews**: changed images and videos show before and
  after next to each other, with their dimensions and sizes. Previews also
  appear in the file history, the quick editor, and the conflict resolver.
- **Faster diffs and refreshes**: very long diffs and minified files open
  without freezing the window (lines over 2,000 characters are cut in the
  simple code view), build output and other files git ignores no longer
  cause refreshes, and the first file or diff opens sooner.

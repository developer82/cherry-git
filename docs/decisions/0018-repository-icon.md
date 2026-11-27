# ADR 0018: Repository icon

- Status: Accepted
- Date: 2026-11-27

## Context

The sidebar's repository card shows the repository's initials. Users want
to pick a picture instead, framed by hand (zoom and pan inside a circle),
and teams want everyone who clones the repository to see the same icon.
Picked pictures can be large camera photos; the icon is shown at 28 px.

## Decision

- **File.** The icon is `icon.gitcherry.png` at the repository root
  (`REPOSITORY_ICON_FILE_NAME`), always a 128 × 128 PNG
  (`REPOSITORY_ICON_SIZE`): sharp at 28 px on 3× displays, typically
  under 64 KB, lossless with transparency. Saving and removing stage the
  change (like the shared settings files, ADR 0017); Cherry Git never
  commits. A missing or unreadable file means "no icon".
- **Framing is domain logic.** `IconFraming` (domain) holds the source size,
  zoom (1 = cover, up to 8), and center, clamps so the visible square never
  leaves the image, and yields both the on-screen view (in circle widths)
  and the pixel crop. Slint only reports gestures (`pan`, `zoom-set`,
  `zoom-by`) and draws the image where Rust says.
- **Ports.** `IconImages` (decode a picked image with a ≤ 1024 px preview,
  render a crop as the icon PNG, decode a saved icon) is implemented with
  the `image` crate already in the workspace, with size and allocation
  limits and EXIF orientation. `ImageFilePicker` mirrors `FolderPicker`
  (`rfd`, UI thread). `RepositoryFiles` gains byte reads/writes and
  removal; `RepositoryConfig` gains `stage_removal`
  (`git rm --cached --ignore-unmatch`), because `git add` rejects a deleted
  path git never tracked.
- **Rendering from the original.** The editor works on the preview, but the
  saved icon is cropped from the full-resolution file, so zooming in stays
  sharp.

## Alternatives considered

- *Keeping the picked file's format and extension* (`icon.gitcherry.jpg`):
  several possible names to look up and clean up, no transparency for JPEG,
  and large files. Rejected for a single PNG name.
- *Storing the icon in Cherry Git's per-user cache*: not shared with the
  team. Rejected.
- *Cropping in Slint*: puts clamping rules in markup and cannot be unit
  tested. Rejected.

## Consequences

- The icon travels with the repository once committed.
- Every reload reads one small file on the repository worker.
- Tests cover framing math (domain), the use cases (fakes), the `image`
  adapter and git staging (temporary repositories), and the editor and
  sidebar with the Slint testing backend.

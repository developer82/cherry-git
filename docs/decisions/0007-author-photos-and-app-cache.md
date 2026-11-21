# ADR 0007: Author photos and the application cache

- Status: Accepted
- Date: 2026-11-21

## Context

The history's Author column and the inspector's commit details showed only
initials. Users want the authors' real profile photos, found by the commit
author's email address. Photos come from third-party services, so lookups
must be fast, never block the UI, survive offline use, respect rate limits,
and leave the user in control of what is sent and stored. The app had no
HTTP client, no image decoding of its own, and no cache directory.

## Decision

- **Sources and order (domain rule).** `domain::services::avatar` decides
  the order: GitHub private commit address (no request needed) → the
  repository's own host (GitHub commits API for github.com remotes) →
  GitLab.com's public avatar lookup → Gravatar → Libravatar (both by
  SHA-256 of the email) → the email domain's website icon → initials.
  Bitbucket and social networks have no public email lookup and are not
  used. Self-hosted GitHub/GitLab servers are never contacted. The same
  module normalizes emails, parses remote URLs, rejects webmail/private/IP
  domains for icons, and holds the cache lifetimes (found: 30 days,
  missing: 7 days).
- **Ports.** `application` adds `AvatarProvider` (one per source; answers
  `Found(AvatarPhoto)`, `NotFound`, or `Unavailable`), `AvatarCache`,
  `AppCache` (size/clear per `CacheCategory`, clear all), and `WallClock`.
  `ResolveAvatar` uses a fresh cached answer, otherwise asks the sources
  and caches the result. `Unavailable` (offline, rate limit, server error)
  never caches a miss and keeps showing an expired photo.
  `LoadCacheUsage` and `ClearCache` back the Settings → Storage section.
- **HTTP.** `ureq` 3 (blocking, rustls with bundled web PKI roots, no async
  runtime) behind an infrastructure `HttpClient` trait so every source is
  unit-tested with a fake. HTTPS only, 8 s timeout, 1 MiB body limit, up to
  5 redirects, proxies from the environment. The GitHub source keeps the
  anonymous rate-limit reset time and the repositories the API does not
  show in memory, so it stops calling the API instead of failing per author.
- **Images.** Every download is untrusted: decoded with the `image` crate
  (PNG, JPEG, GIF, ICO, WebP, BMP) with dimension (2048 px) and allocation
  limits, cropped to a centered square, and resized to 64×64 RGBA. Only
  these clean pixels (`domain::AvatarPhoto`) leave the adapters.
- **Cache directory.** `<OS cache dir>/cherry-git/` (`dirs::cache_dir`),
  separate from settings, holding only re-creatable data. Author photos are
  `avatars/v1/<2 hex>/<sha256(email)>.png` (found) or `.none` (missing),
  written atomically; the file time records when the answer was stored.
  Clearing everything refuses to delete a folder not named `cherry-git`,
  and size/clear never follow symbolic links. New caches add a
  `CacheCategory` and a folder.
- **Threads and UI.** Lookups run on a four-thread `avatar-worker` pool
  (a pool mode of the existing worker), separate from the repository
  worker. The UI-thread `AvatarLoader` dedupes authors, requests them
  newest commit first, drops queued lookups when another repository opens,
  and keeps loaded images in memory. Arriving photos update history rows
  and the commit details in place, so the `Avatar` component's opacity
  animation cross-fades the photo over the initials. At shutdown the pool
  is detached rather than joined, so pending network requests cannot delay
  exit.
- **Privacy.** On by default with a clearly described switch in Settings
  (`author_photos` in `settings.toml`); off means no lookups at all and
  initials only.

## Alternatives considered

- **Async HTTP (`reqwest` + Tokio).** Adds a runtime the app does not
  otherwise need; a small blocking pool is simpler and sufficient.
- **GitHub commit search API by email.** Rate-limited to 10 requests per
  minute and unreliable; the per-commit API with a known commit is exact.
- **Storing original downloads.** Would keep untrusted, large files; a
  normalized 64×64 PNG is small (no size cap needed) and safe to decode.
- **Platform-verifier TLS.** Would honor corporate root certificates, but
  bundled roots behave identically on every OS; revisit if users behind
  TLS-inspecting proxies report failures.
- **Signed-in lookups (GitHub/GitLab/Bitbucket OAuth).** Higher limits and
  exact matches, but needs credential storage and sign-in UI; the provider
  chain allows adding them later.

## Consequences

- Commit authors' email addresses (or hashes) are sent to GitHub, GitLab,
  Gravatar, Libravatar, and work-domain websites unless the user turns the
  feature off.
- New dependencies: `ureq`, `image` (already in the graph via Slint),
  `sha2`, `serde_json` (already in the graph), all in `infrastructure`.
- A miss is cached per email, not per repository: an author missed in one
  repository is not looked up through another repository's GitHub API for
  up to 7 days.
- Real network requests are not part of the regular test run; ignored
  online checks (`tests/avatars_online.rs`) exercise them on demand.

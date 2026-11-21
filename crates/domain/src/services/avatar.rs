//! Rules for finding commit authors' profile photos: which sources to ask,
//! in what order, and how long a cached answer stays valid.
//!
//! Pure functions over strings and times; the lookups themselves are done
//! by infrastructure adapters.

use std::time::{Duration, SystemTime};

/// How long a found photo is used before it is looked up again (30 days).
pub const FOUND_AVATAR_TTL: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// How long "no photo anywhere" is remembered before trying again (7 days).
pub const MISSING_AVATAR_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Longest email address accepted (RFC 5321 path limit).
const MAX_EMAIL_LENGTH: usize = 254;

/// Domain of GitHub's private commit email addresses.
const GITHUB_NOREPLY_DOMAIN: &str = "users.noreply.github.com";

/// Longest GitHub login.
const MAX_GITHUB_LOGIN_LENGTH: usize = 39;

/// Webmail providers: their favicon is not a picture of the author.
const FREE_MAIL_DOMAINS: &[&str] = &[
    "126.com",
    "163.com",
    "aol.com",
    "fastmail.com",
    "gmail.com",
    "gmx.com",
    "gmx.de",
    "gmx.net",
    "googlemail.com",
    "hey.com",
    "hotmail.com",
    "icloud.com",
    "live.com",
    "mac.com",
    "mail.com",
    "mail.ru",
    "me.com",
    "msn.com",
    "naver.com",
    "outlook.com",
    "pm.me",
    "proton.me",
    "protonmail.com",
    "qq.com",
    "rediffmail.com",
    "tutanota.com",
    "web.de",
    "yahoo.com",
    "yandex.com",
    "yandex.ru",
    "ymail.com",
    "zoho.com",
];

/// Top-level names that never resolve on the public internet.
const PRIVATE_TOP_LEVEL_NAMES: &[&str] = &[
    "corp",
    "home",
    "internal",
    "lan",
    "local",
    "localdomain",
    "localhost",
    "test",
    "example",
    "invalid",
];

/// Where a profile photo can be looked up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AvatarSource {
    /// GitHub's private commit address (`…@users.noreply.github.com`)
    /// names the account directly; no lookup is needed.
    GitHubNoreply,
    /// GitHub's API reports the account that authored a commit of the
    /// repository (only for repositories hosted on github.com).
    GitHubCommit,
    /// GitLab.com's public avatar lookup by email address.
    GitLab,
    /// Gravatar, by email hash.
    Gravatar,
    /// Libravatar, by email hash.
    Libravatar,
    /// The icon of the website at the email address's domain (a company
    /// logo for work addresses).
    Favicon,
}

/// Where a repository's main remote is hosted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteHost {
    /// A repository on github.com.
    GitHub {
        /// Account or organization owning the repository.
        owner: String,
        /// Repository name (without `.git`).
        repository: String,
    },
    /// A repository on gitlab.com.
    GitLab,
    /// Any other host, a local path, or no remote.
    Other,
}

impl RemoteHost {
    /// Where the remote at `url` is hosted. Understands `https://`,
    /// `ssh://`, `git://` URLs and `[user@]host:path` (scp-like) addresses.
    #[must_use]
    pub fn from_remote_url(url: &str) -> Self {
        let Some((host, path)) = split_remote_url(url.trim()) else {
            return Self::Other;
        };
        let host = host.to_ascii_lowercase();
        let path = path.trim_matches('/');
        let path = path.strip_suffix(".git").unwrap_or(path);
        match host.as_str() {
            "github.com" | "www.github.com" => match path.split('/').collect::<Vec<_>>()[..] {
                [owner, repository]
                    if is_github_path_segment(owner) && is_github_path_segment(repository) =>
                {
                    Self::GitHub {
                        owner: owner.to_owned(),
                        repository: repository.to_owned(),
                    }
                }
                _ => Self::Other,
            },
            "gitlab.com" | "www.gitlab.com" => Self::GitLab,
            _ => Self::Other,
        }
    }
}

/// Host and path of a remote URL, or `None` for local paths.
fn split_remote_url(url: &str) -> Option<(&str, &str)> {
    if let Some((_, rest)) = url.split_once("://") {
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let host = authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host);
        let host = host.split_once(':').map_or(host, |(host, _port)| host);
        return (!host.is_empty()).then_some((host, path));
    }
    // scp-like `[user@]host:path`; a `/` before the colon means a local path,
    // and a single letter before it is a Windows drive.
    let (authority, path) = url.split_once(':')?;
    if authority.contains('/') || authority.contains('\\') || authority.len() < 2 {
        return None;
    }
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    (!host.is_empty()).then_some((host, path))
}

/// Characters GitHub allows in owner and repository names.
fn is_github_path_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && segment != "."
        && segment != ".."
}

/// Sources to ask, in order, for the photo of an author of a repository
/// hosted at `host`: GitHub's private address first (it needs no request),
/// then the repository's own host, the other code host, the email-hash
/// services, and finally the email domain's icon.
#[must_use]
pub fn avatar_sources(host: &RemoteHost) -> Vec<AvatarSource> {
    let hosts: &[AvatarSource] = match host {
        RemoteHost::GitHub { .. } => &[AvatarSource::GitHubCommit, AvatarSource::GitLab],
        RemoteHost::GitLab | RemoteHost::Other => &[AvatarSource::GitLab],
    };
    std::iter::once(AvatarSource::GitHubNoreply)
        .chain(hosts.iter().copied())
        .chain([
            AvatarSource::Gravatar,
            AvatarSource::Libravatar,
            AvatarSource::Favicon,
        ])
        .collect()
}

/// `email` trimmed and lowercased, or `None` when it is not a usable email
/// address (no single `@` with text on both sides, whitespace or control
/// characters, or too long).
#[must_use]
pub fn normalize_email(email: &str) -> Option<String> {
    let email = email.trim();
    if email.len() > MAX_EMAIL_LENGTH
        || email
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '<' | '>'))
    {
        return None;
    }
    let (local, domain) = email.split_once('@')?;
    if local.is_empty() || domain.is_empty() || domain.contains('@') {
        return None;
    }
    Some(email.to_lowercase())
}

/// The GitHub account named by a private commit address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitHubNoreply {
    /// `12345+login@users.noreply.github.com`: the account's numeric id.
    UserId(u64),
    /// `login@users.noreply.github.com` (older form): the account's login.
    Login(String),
}

/// The account named by a GitHub private commit address, if `email` (as
/// returned by [`normalize_email`]) is one.
#[must_use]
pub fn github_noreply(email: &str) -> Option<GitHubNoreply> {
    let (local, domain) = email.split_once('@')?;
    if domain != GITHUB_NOREPLY_DOMAIN {
        return None;
    }
    if let Some((id, login)) = local.split_once('+') {
        return is_github_login(login)
            .then(|| id.parse().ok())
            .flatten()
            .map(GitHubNoreply::UserId);
    }
    is_github_login(local).then(|| GitHubNoreply::Login(local.to_owned()))
}

/// Whether `login` is a valid GitHub login: letters, digits, and inner
/// single hyphens.
fn is_github_login(login: &str) -> bool {
    !login.is_empty()
        && login.len() <= MAX_GITHUB_LOGIN_LENGTH
        && login.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && !login.starts_with('-')
        && !login.ends_with('-')
}

/// Public website domain of `email` (as returned by [`normalize_email`])
/// whose icon can stand in for a photo, or `None` for webmail providers,
/// private or reserved names, IP addresses, and malformed domains.
#[must_use]
pub fn favicon_domain(email: &str) -> Option<String> {
    let (_, domain) = email.rsplit_once('@')?;
    let domain = domain.trim_end_matches('.');
    let labels: Vec<&str> = domain.split('.').collect();
    let top_level = *labels.last()?;
    let valid = labels.len() >= 2
        && labels.iter().all(|label| is_dns_label(label))
        // An alphabetic top-level name excludes IP addresses.
        && top_level.len() >= 2
        && top_level.chars().all(|c| c.is_ascii_alphabetic());
    if !valid
        || FREE_MAIL_DOMAINS.contains(&domain)
        || PRIVATE_TOP_LEVEL_NAMES.contains(&top_level)
        || labels.iter().any(|label| label.contains("noreply"))
    {
        return None;
    }
    Some(domain.to_owned())
}

/// Whether `label` is a DNS label: 1–63 lowercase letters, digits, and
/// inner hyphens.
fn is_dns_label(label: &str) -> bool {
    (1..=63).contains(&label.len())
        && label
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !label.starts_with('-')
        && !label.ends_with('-')
}

/// What a cached lookup result says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CachedAvatarKind {
    /// A photo was found.
    Found,
    /// No source had a photo.
    Missing,
}

/// Whether a cached lookup result stored at `stored_at` can still be used
/// at `now`: photos for [`FOUND_AVATAR_TTL`], misses for
/// [`MISSING_AVATAR_TTL`]. A time in the future (clock changed) counts as
/// stale so the entry is refreshed.
#[must_use]
pub fn is_cached_avatar_fresh(
    kind: CachedAvatarKind,
    stored_at: SystemTime,
    now: SystemTime,
) -> bool {
    let ttl = match kind {
        CachedAvatarKind::Found => FOUND_AVATAR_TTL,
        CachedAvatarKind::Missing => MISSING_AVATAR_TTL,
    };
    now.duration_since(stored_at).is_ok_and(|age| age < ttl)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn github(owner: &str, repository: &str) -> RemoteHost {
        RemoteHost::GitHub {
            owner: owner.into(),
            repository: repository.into(),
        }
    }

    #[test]
    fn github_remotes_are_recognized_in_every_url_form() {
        for url in [
            "https://github.com/rust-lang/rust.git",
            "https://github.com/rust-lang/rust",
            "https://user:token@github.com/rust-lang/rust/",
            "http://www.github.com/rust-lang/rust.git",
            "git@github.com:rust-lang/rust.git",
            "github.com:rust-lang/rust",
            "ssh://git@github.com/rust-lang/rust.git",
            "ssh://git@github.com:22/rust-lang/rust",
            "git://GitHub.com/rust-lang/rust",
            "  https://github.com/rust-lang/rust.git\n",
        ] {
            assert_eq!(
                RemoteHost::from_remote_url(url),
                github("rust-lang", "rust"),
                "{url}"
            );
        }
    }

    #[test]
    fn github_urls_need_an_owner_and_a_repository() {
        for url in [
            "https://github.com/rust-lang",
            "https://github.com/a/b/c",
            "https://github.com/",
            "https://github.com/a%2F/b",
            "https://github.com/../b",
        ] {
            assert_eq!(RemoteHost::from_remote_url(url), RemoteHost::Other, "{url}");
        }
    }

    #[test]
    fn gitlab_remotes_are_recognized() {
        for url in [
            "https://gitlab.com/group/sub/project.git",
            "git@gitlab.com:group/project.git",
            "ssh://git@gitlab.com/group/project",
        ] {
            assert_eq!(
                RemoteHost::from_remote_url(url),
                RemoteHost::GitLab,
                "{url}"
            );
        }
    }

    #[test]
    fn other_hosts_and_local_paths_are_other() {
        for url in [
            "https://bitbucket.org/a/b.git",
            "git@git.example.com:a/b.git",
            "https://github.com.evil.example/a/b",
            "/srv/git/repo.git",
            "../repo",
            "C:\\repos\\project",
            "C:/repos/project",
            "file:///srv/git/repo",
            "",
            "https://",
            "@:path",
        ] {
            assert_eq!(RemoteHost::from_remote_url(url), RemoteHost::Other, "{url}");
        }
    }

    #[test]
    fn github_repositories_ask_github_first() {
        assert_eq!(
            avatar_sources(&github("o", "r")),
            [
                AvatarSource::GitHubNoreply,
                AvatarSource::GitHubCommit,
                AvatarSource::GitLab,
                AvatarSource::Gravatar,
                AvatarSource::Libravatar,
                AvatarSource::Favicon,
            ]
        );
    }

    #[test]
    fn other_repositories_skip_the_github_commit_lookup() {
        let expected = [
            AvatarSource::GitHubNoreply,
            AvatarSource::GitLab,
            AvatarSource::Gravatar,
            AvatarSource::Libravatar,
            AvatarSource::Favicon,
        ];
        assert_eq!(avatar_sources(&RemoteHost::GitLab), expected);
        assert_eq!(avatar_sources(&RemoteHost::Other), expected);
    }

    #[test]
    fn emails_are_trimmed_and_lowercased() {
        assert_eq!(
            normalize_email("  Ann.Lee@Example.COM "),
            Some("ann.lee@example.com".into())
        );
    }

    #[test]
    fn malformed_emails_are_rejected() {
        let too_long = format!("{}@example.com", "a".repeat(250));
        for email in [
            "",
            "ann",
            "@example.com",
            "ann@",
            "a@b@c",
            "ann lee@example.com",
            "ann@exa\tmple.com",
            "<ann@example.com>",
            too_long.as_str(),
        ] {
            assert_eq!(normalize_email(email), None, "{email:?}");
        }
    }

    #[test]
    fn github_private_addresses_name_the_account() {
        assert_eq!(
            github_noreply("583231+octocat@users.noreply.github.com"),
            Some(GitHubNoreply::UserId(583_231))
        );
        assert_eq!(
            github_noreply("octo-cat@users.noreply.github.com"),
            Some(GitHubNoreply::Login("octo-cat".into()))
        );
    }

    #[test]
    fn other_addresses_are_not_github_private_addresses() {
        for email in [
            "octocat@github.com",
            "abc+octocat@users.noreply.github.com",
            "1+@users.noreply.github.com",
            "-octocat@users.noreply.github.com",
            "octo_cat@users.noreply.github.com",
            "noat",
        ] {
            assert_eq!(github_noreply(email), None, "{email}");
        }
        let long = format!("{}@users.noreply.github.com", "a".repeat(40));
        assert_eq!(github_noreply(&long), None);
    }

    #[test]
    fn work_domains_have_a_favicon() {
        assert_eq!(
            favicon_domain("ann@acme-corp.co.uk"),
            Some("acme-corp.co.uk".into())
        );
        assert_eq!(
            favicon_domain("ann@rust-lang.org."),
            Some("rust-lang.org".into())
        );
    }

    #[test]
    fn webmail_private_and_malformed_domains_have_no_favicon() {
        for email in [
            "ann@gmail.com",
            "ann@outlook.com",
            "1+a@users.noreply.github.com",
            "ann@noreply.example.org",
            "ann@localhost",
            "ann@build.local",
            "ann@server.internal",
            "ann@192.168.1.10",
            "ann@[10.0.0.1]",
            "ann@-acme.com",
            "ann@acme-.com",
            "ann@acme..com",
            "ann@acme.c",
            "ann@ac_me.com",
            "ann@ACME.com",
            "no-at-sign",
        ] {
            assert_eq!(favicon_domain(email), None, "{email}");
        }
    }

    #[test]
    fn found_photos_stay_fresh_for_thirty_days() {
        let stored = SystemTime::UNIX_EPOCH;
        let kind = CachedAvatarKind::Found;
        assert!(is_cached_avatar_fresh(kind, stored, stored));
        let almost = stored + FOUND_AVATAR_TTL - Duration::from_secs(1);
        assert!(is_cached_avatar_fresh(kind, stored, almost));
        assert!(!is_cached_avatar_fresh(
            kind,
            stored,
            stored + FOUND_AVATAR_TTL
        ));
    }

    #[test]
    fn misses_stay_fresh_for_seven_days() {
        let stored = SystemTime::UNIX_EPOCH;
        let kind = CachedAvatarKind::Missing;
        let six_days = stored + Duration::from_secs(6 * 24 * 60 * 60);
        assert!(is_cached_avatar_fresh(kind, stored, six_days));
        assert!(!is_cached_avatar_fresh(
            kind,
            stored,
            stored + MISSING_AVATAR_TTL
        ));
    }

    #[test]
    fn entries_from_the_future_are_stale() {
        let now = SystemTime::UNIX_EPOCH;
        let future = now + Duration::from_secs(60);
        assert!(!is_cached_avatar_fresh(
            CachedAvatarKind::Found,
            future,
            now
        ));
    }
}

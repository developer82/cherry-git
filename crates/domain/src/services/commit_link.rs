//! Web links to commits and files: pages on the site hosting the
//! repository's remote (GitHub, GitLab, Bitbucket, Azure DevOps, and other
//! hosts that follow GitHub's `/commit/<id>` and `/blob/<branch>/<path>`
//! layout, such as Gitea).
//!
//! Pure functions over strings; nothing is looked up.

/// The web page of commit `commit_id` of the repository whose remote is at
/// `remote_url`, or `None` when the remote is a local path, the URL is not
/// understood, or `commit_id` is not a hexadecimal commit id.
///
/// Understands `https://`, `http://`, `ssh://`, and `git://` URLs and
/// `[user@]host:path` (scp-like) addresses. Credentials in the URL are
/// never copied into the link.
#[must_use]
pub fn commit_web_url(remote_url: &str, commit_id: &str) -> Option<String> {
    if commit_id.is_empty() || !commit_id.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let (host, base) = web_repository(remote_url)?;
    let link = if host == "bitbucket.org" {
        format!("{base}/commits/{commit_id}")
    } else if is_azure(&host) {
        format!("{base}/commit/{commit_id}")
    } else if host.contains("gitlab") {
        format!("{base}/-/commit/{commit_id}")
    } else {
        format!("{base}/commit/{commit_id}")
    };
    Some(link)
}

/// What a web link to a file points at on the hosting site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebRef<'a> {
    /// A branch (without the remote, e.g. `main`): the file as it is now
    /// on the branch.
    Branch(&'a str),
    /// A tag.
    Tag(&'a str),
    /// A commit (full hexadecimal id): a permanent link.
    Commit(&'a str),
}

impl<'a> WebRef<'a> {
    fn name(self) -> &'static str {
        match self {
            Self::Branch(_) => "GB",
            Self::Tag(_) => "GT",
            Self::Commit(_) => "GC",
        }
    }

    fn value(self) -> &'a str {
        match self {
            Self::Branch(value) | Self::Tag(value) | Self::Commit(value) => value,
        }
    }
}

/// The web page of file or folder `path` (repository-relative, `/`
/// separators) on branch `branch` (without the remote, e.g. `main`) of the
/// repository whose remote is at `remote_url`, or `None` when the remote's
/// URL is not understood or `branch` or `path` is empty. Characters that
/// are not safe in a URL are percent-encoded.
#[must_use]
pub fn file_web_url(remote_url: &str, branch: &str, path: &str, folder: bool) -> Option<String> {
    file_web_url_at(remote_url, WebRef::Branch(branch), path, folder)
}

/// The web page of file or folder `path` at `at` (a branch, a tag, or a
/// commit) of the repository whose remote is at `remote_url`; see
/// [`file_web_url`]. `None` also when a commit id is not hexadecimal.
#[must_use]
pub fn file_web_url_at(
    remote_url: &str,
    at: WebRef<'_>,
    path: &str,
    folder: bool,
) -> Option<String> {
    let reference = at.value();
    if reference.is_empty() || path.is_empty() {
        return None;
    }
    if matches!(at, WebRef::Commit(_)) && !reference.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let (host, base) = web_repository(remote_url)?;
    let reference_part = encode_url_path(reference);
    let path_part = encode_url_path(path);
    let link = if host == "bitbucket.org" {
        format!("{base}/src/{reference_part}/{path_part}")
    } else if is_azure(&host) {
        format!(
            "{base}?path=/{path_part}&version={}{}",
            at.name(),
            encode_url_path(reference).replace('/', "%2F")
        )
    } else if host.contains("gitlab") {
        let kind = if folder { "tree" } else { "blob" };
        format!("{base}/-/{kind}/{reference_part}/{path_part}")
    } else {
        let kind = if folder { "tree" } else { "blob" };
        format!("{base}/{kind}/{reference_part}/{path_part}")
    };
    Some(link)
}

/// Splits a remote-tracking branch name (`origin/feature/x`) into its
/// remote and branch (`origin`, `feature/x`), matching the longest of
/// `remotes` (remote names may contain `/`); `None` when no remote matches.
#[must_use]
pub fn split_remote_branch<'a>(name: &'a str, remotes: &[String]) -> Option<(&'a str, &'a str)> {
    remotes
        .iter()
        .filter(|remote| !remote.is_empty())
        .filter_map(|remote| {
            let branch = name.strip_prefix(remote.as_str())?.strip_prefix('/')?;
            (!branch.is_empty()).then(|| (&name[..remote.len()], branch))
        })
        .max_by_key(|(remote, _)| remote.len())
}

/// The lowercase web host and the repository's web address (scheme, host,
/// port, and path, without a trailing `/`) for `remote_url`.
fn web_repository(remote_url: &str) -> Option<(String, String)> {
    let remote = WebRemote::parse(remote_url.trim())?;
    let host = remote.host.to_ascii_lowercase();
    let segments: Vec<&str> = remote
        .path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    let path = repository_path(&host, &segments)?;
    let web_host = web_host(&host).unwrap_or(remote.host);
    let base = format!("{}://{}{}/{path}", remote.scheme, web_host, remote.port);
    Some((web_host.to_ascii_lowercase(), base))
}

fn is_azure(host: &str) -> bool {
    host == "dev.azure.com" || host.ends_with(".visualstudio.com")
}

/// `text` percent-encoded for a URL path: unreserved characters and `/`
/// stay, everything else (spaces, `#`, `?`, `%`, non-ASCII) is encoded as
/// UTF-8 bytes.
fn encode_url_path(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The repository's path on its web host, from the remote's path
/// `segments` (without `.git`); `None` when there is none.
fn repository_path(host: &str, segments: &[&str]) -> Option<String> {
    let mut segments: Vec<&str> = segments.to_vec();
    let last = segments.pop()?;
    let last = last.strip_suffix(".git").unwrap_or(last);
    if last.is_empty() {
        return None;
    }
    segments.push(last);
    if segments
        .iter()
        .any(|segment| *segment == "." || *segment == ".." || segment.contains(['?', '#']))
    {
        return None;
    }
    // Azure DevOps over SSH: `v3/<organization>/<project>/<repository>`;
    // its web pages live at `<organization>/<project>/_git/<repository>`.
    if host == "ssh.dev.azure.com" {
        return match segments[..] {
            ["v3", organization, project, repository] => {
                Some(format!("{organization}/{project}/_git/{repository}"))
            }
            _ => None,
        };
    }
    if segments.len() < 2 {
        return None;
    }
    Some(segments.join("/"))
}

/// The parts of a remote URL a web link is built from.
struct WebRemote<'a> {
    /// `https`, or `http` for remotes reached over plain HTTP.
    scheme: &'static str,
    /// Host name, as written in the remote URL.
    host: &'a str,
    /// `:<port>` of an HTTP(S) remote, or empty (an SSH port is not the
    /// web server's).
    port: &'a str,
    path: &'a str,
}

impl<'a> WebRemote<'a> {
    fn parse(url: &'a str) -> Option<Self> {
        if let Some((scheme, rest)) = url.split_once("://") {
            let scheme = scheme.to_ascii_lowercase();
            let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
            let authority = authority
                .rsplit_once('@')
                .map_or(authority, |(_, host)| host);
            let (host, port) = match authority.rfind(':') {
                Some(colon) => authority.split_at(colon),
                None => (authority, ""),
            };
            let (web_scheme, port) = match scheme.as_str() {
                "https" => ("https", port),
                "http" => ("http", port),
                "ssh" | "git" | "git+ssh" | "ssh+git" => ("https", ""),
                _ => return None,
            };
            return (!host.is_empty()).then_some(Self {
                scheme: web_scheme,
                host,
                port,
                path,
            });
        }
        // scp-like `[user@]host:path`; a `/` or `\` before the colon means
        // a local path, and a single letter before it is a Windows drive.
        let (authority, path) = url.split_once(':')?;
        if authority.contains('/') || authority.contains('\\') || authority.len() < 2 {
            return None;
        }
        let host = authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host);
        (!host.is_empty()).then_some(Self {
            scheme: "https",
            host,
            port: "",
            path,
        })
    }
}

/// The web host of an SSH-only host name (lowercase `host`), or `None`
/// when the host serves its own pages.
fn web_host(host: &str) -> Option<&'static str> {
    match host {
        // SSH over port 443.
        "ssh.github.com" => Some("github.com"),
        "ssh.dev.azure.com" => Some("dev.azure.com"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "5d02e7a9c1b2";

    #[test]
    fn github_remotes_link_to_the_commit_page() {
        let expected = Some(format!("https://github.com/octo/repo/commit/{ID}"));
        for url in [
            "https://github.com/octo/repo.git",
            "https://github.com/octo/repo",
            "https://user:token@github.com/octo/repo.git",
            "git@github.com:octo/repo.git",
            "ssh://git@github.com/octo/repo.git",
            "ssh://git@ssh.github.com:443/octo/repo.git",
            "git://github.com/octo/repo.git",
            "  git@github.com:octo/repo.git\n",
        ] {
            assert_eq!(commit_web_url(url, ID), expected, "{url}");
        }
    }

    #[test]
    fn gitlab_remotes_link_through_the_dash_route_and_keep_subgroups() {
        assert_eq!(
            commit_web_url("git@gitlab.com:group/sub/repo.git", ID),
            Some(format!("https://gitlab.com/group/sub/repo/-/commit/{ID}"))
        );
        assert_eq!(
            commit_web_url("https://gitlab.example.com/team/repo.git", ID),
            Some(format!(
                "https://gitlab.example.com/team/repo/-/commit/{ID}"
            ))
        );
    }

    #[test]
    fn bitbucket_remotes_link_to_commits() {
        assert_eq!(
            commit_web_url("git@bitbucket.org:team/repo.git", ID),
            Some(format!("https://bitbucket.org/team/repo/commits/{ID}"))
        );
    }

    #[test]
    fn azure_devops_remotes_link_to_the_git_page() {
        let expected = Some(format!(
            "https://dev.azure.com/org/project/_git/repo/commit/{ID}"
        ));
        assert_eq!(
            commit_web_url("https://org@dev.azure.com/org/project/_git/repo", ID),
            expected
        );
        assert_eq!(
            commit_web_url("git@ssh.dev.azure.com:v3/org/project/repo", ID),
            expected
        );
        assert_eq!(
            commit_web_url("git@ssh.dev.azure.com:org/project/repo", ID),
            None
        );
    }

    #[test]
    fn other_hosts_follow_the_github_layout_and_keep_http_ports() {
        assert_eq!(
            commit_web_url("http://git.local:3000/me/repo.git", ID),
            Some(format!("http://git.local:3000/me/repo/commit/{ID}"))
        );
        assert_eq!(
            commit_web_url("ssh://git@git.example.com:2222/me/repo.git", ID),
            Some(format!("https://git.example.com/me/repo/commit/{ID}"))
        );
    }

    #[test]
    fn file_links_follow_each_hosts_layout() {
        assert_eq!(
            file_web_url("git@github.com:octo/repo.git", "main", "src/main.rs", false).as_deref(),
            Some("https://github.com/octo/repo/blob/main/src/main.rs")
        );
        assert_eq!(
            file_web_url("https://github.com/octo/repo", "feature/x", "docs", true).as_deref(),
            Some("https://github.com/octo/repo/tree/feature/x/docs")
        );
        assert_eq!(
            file_web_url("https://gitlab.com/group/repo.git", "main", "a.md", false).as_deref(),
            Some("https://gitlab.com/group/repo/-/blob/main/a.md")
        );
        assert_eq!(
            file_web_url("https://gitlab.com/group/repo.git", "main", "lib", true).as_deref(),
            Some("https://gitlab.com/group/repo/-/tree/main/lib")
        );
        assert_eq!(
            file_web_url("git@bitbucket.org:team/repo.git", "dev", "a.md", false).as_deref(),
            Some("https://bitbucket.org/team/repo/src/dev/a.md")
        );
        assert_eq!(
            file_web_url(
                "https://org@dev.azure.com/org/project/_git/repo",
                "feature/x",
                "src/a.rs",
                false
            )
            .as_deref(),
            Some(
                "https://dev.azure.com/org/project/_git/repo?path=/src/a.rs&version=GBfeature%2Fx"
            )
        );
    }

    #[test]
    fn file_links_encode_unsafe_characters() {
        assert_eq!(
            file_web_url("https://github.com/o/r", "main", "my notes/#1 ü.md", false).as_deref(),
            Some("https://github.com/o/r/blob/main/my%20notes/%231%20%C3%BC.md")
        );
    }

    #[test]
    fn file_links_need_a_branch_a_path_and_a_web_remote() {
        assert_eq!(file_web_url("https://github.com/o/r", "", "a", false), None);
        assert_eq!(
            file_web_url("https://github.com/o/r", "main", "", false),
            None
        );
        assert_eq!(file_web_url("/srv/git/repo.git", "main", "a", false), None);
    }

    #[test]
    fn remote_branches_split_at_the_longest_matching_remote() {
        let remotes = vec![
            "origin".to_owned(),
            "team".to_owned(),
            "team/fork".to_owned(),
        ];
        assert_eq!(
            split_remote_branch("origin/feature/x", &remotes),
            Some(("origin", "feature/x"))
        );
        assert_eq!(
            split_remote_branch("team/fork/main", &remotes),
            Some(("team/fork", "main"))
        );
        assert_eq!(split_remote_branch("other/main", &remotes), None);
        assert_eq!(split_remote_branch("origin/", &remotes), None);
        assert_eq!(split_remote_branch("originx/main", &remotes), None);
    }

    #[test]
    fn local_paths_and_unknown_urls_have_no_link() {
        for url in [
            "",
            "/srv/git/repo.git",
            "../repo",
            "C:\\repos\\repo",
            "C:/repos/repo",
            "file:///srv/git/repo.git",
            "https://github.com/",
            "https://github.com/octo",
            "git@github.com:repo.git",
        ] {
            assert_eq!(commit_web_url(url, ID), None, "{url}");
        }
    }

    #[test]
    fn commit_ids_must_be_hexadecimal() {
        let url = "git@github.com:octo/repo.git";
        assert_eq!(commit_web_url(url, ""), None);
        assert_eq!(commit_web_url(url, "HEAD"), None);
        assert_eq!(commit_web_url(url, "abc/../x"), None);
    }

    #[test]
    fn file_links_point_at_tags_and_commits() {
        let github = "git@github.com:octo/repo.git";
        assert_eq!(
            file_web_url_at(github, WebRef::Tag("v1.0"), "src/a.rs", false).as_deref(),
            Some("https://github.com/octo/repo/blob/v1.0/src/a.rs")
        );
        assert_eq!(
            file_web_url_at(github, WebRef::Commit("abc123"), "docs", true).as_deref(),
            Some("https://github.com/octo/repo/tree/abc123/docs")
        );
        assert_eq!(
            file_web_url_at(github, WebRef::Commit("main"), "a", false),
            None
        );
        assert_eq!(file_web_url_at(github, WebRef::Tag(""), "a", false), None);
        let azure = "https://dev.azure.com/org/project/_git/repo";
        assert_eq!(
            file_web_url_at(azure, WebRef::Commit("abc123"), "a.rs", false).as_deref(),
            Some("https://dev.azure.com/org/project/_git/repo?path=/a.rs&version=GCabc123")
        );
        assert_eq!(
            file_web_url_at(azure, WebRef::Tag("release/1"), "a.rs", false).as_deref(),
            Some("https://dev.azure.com/org/project/_git/repo?path=/a.rs&version=GTrelease%2F1")
        );
        assert_eq!(
            file_web_url_at(
                "https://gitlab.com/g/r.git",
                WebRef::Commit("abc"),
                "a",
                false
            )
            .as_deref(),
            Some("https://gitlab.com/g/r/-/blob/abc/a")
        );
        assert_eq!(
            file_web_url_at(
                "https://bitbucket.org/t/r.git",
                WebRef::Tag("v2"),
                "a",
                false
            )
            .as_deref(),
            Some("https://bitbucket.org/t/r/src/v2/a")
        );
    }
}

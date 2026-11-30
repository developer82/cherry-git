//! Web links to commits: the page of a commit on the site hosting the
//! repository's remote (GitHub, GitLab, Bitbucket, Azure DevOps, and other
//! hosts that follow GitHub's `/commit/<id>` layout, such as Gitea).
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
    let remote = WebRemote::parse(remote_url.trim())?;
    let host = remote.host.to_ascii_lowercase();
    let segments: Vec<&str> = remote
        .path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect();
    let path = repository_path(&host, &segments)?;
    let web_host = web_host(&host).unwrap_or(remote.host);
    let host = web_host.to_ascii_lowercase();
    let base = format!("{}://{}{}", remote.scheme, web_host, remote.port);
    let link = if host == "bitbucket.org" {
        format!("{base}/{path}/commits/{commit_id}")
    } else if host == "dev.azure.com" || host.ends_with(".visualstudio.com") {
        format!("{base}/{path}/commit/{commit_id}")
    } else if host.contains("gitlab") {
        format!("{base}/{path}/-/commit/{commit_id}")
    } else {
        format!("{base}/{path}/commit/{commit_id}")
    };
    Some(link)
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
}

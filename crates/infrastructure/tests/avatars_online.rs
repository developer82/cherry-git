//! Checks the photo sources against the real services. Needs network
//! access, so it is ignored by default:
//!
//! ```bash
//! cargo test -p cherry-git-infrastructure --test avatars_online -- --ignored
//! ```

use std::sync::Arc;

use cherry_git_application::{AvatarLookup, AvatarProvider, AvatarRequest};
use cherry_git_domain::RemoteHost;
use cherry_git_infrastructure::avatars::{
    AVATAR_SIZE, GitHubNoreplyProvider, HashedAvatarProvider, HashedAvatarService,
};
use cherry_git_infrastructure::networking::UreqHttpClient;

fn request(email: &str) -> AvatarRequest {
    AvatarRequest {
        email: email.to_owned(),
        remote: RemoteHost::Other,
        sample_commit: None,
    }
}

#[test]
#[ignore = "needs network access"]
fn github_noreply_photo_is_downloaded_and_resized() {
    let source = GitHubNoreplyProvider::new(Arc::new(UreqHttpClient::new()));
    // Account 1 is GitHub's first user and has a photo.
    match source.lookup(&request("1+mojombo@users.noreply.github.com")) {
        AvatarLookup::Found(photo) => {
            assert_eq!((photo.width(), photo.height()), (AVATAR_SIZE, AVATAR_SIZE));
        }
        other => panic!("expected a photo, got {other:?}"),
    }
}

#[test]
#[ignore = "needs network access"]
fn gravatar_reports_unknown_addresses_as_not_found() {
    let source = HashedAvatarProvider::new(
        HashedAvatarService::Gravatar,
        Arc::new(UreqHttpClient::new()),
    );
    let lookup = source.lookup(&request("no-such-author-7f3a9c@cherry-git.invalid"));
    assert_eq!(lookup, AvatarLookup::NotFound);
}

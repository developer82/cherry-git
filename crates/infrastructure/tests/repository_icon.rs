//! Integration tests for the repository icon: `ImageIconImages`,
//! `FsRepositoryFiles`, and `GitCli` driven through the application
//! commands against a real repository in a temporary directory.

use std::io::Cursor;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use cherry_git_application::{LoadRepositoryIcon, RemoveRepositoryIcon, SetRepositoryIcon};
use cherry_git_domain::{CropRect, REPOSITORY_ICON_FILE_NAME, REPOSITORY_ICON_SIZE};
use cherry_git_infrastructure::{FsRepositoryFiles, GitCli, ImageIconImages};
use image::{ImageFormat, Rgb, RgbImage};
use tempfile::TempDir;

/// Runs git in `dir` without user or system configuration.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .expect("git runs");
    String::from_utf8(output.stdout)
        .expect("utf-8")
        .trim()
        .to_owned()
}

fn picture(dir: &Path) -> std::path::PathBuf {
    let image = RgbImage::from_pixel(300, 200, Rgb([10, 200, 10]));
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, ImageFormat::Jpeg)
        .expect("encode");
    let path = dir.join("photo.jpg");
    std::fs::write(&path, bytes.into_inner()).expect("write");
    path
}

#[test]
fn icons_are_saved_staged_loaded_and_removed() {
    let repo = TempDir::new().expect("temp dir");
    let pictures = TempDir::new().expect("temp dir");
    let root = repo.path();
    git(root, &["init", "-q"]);
    let files = Arc::new(FsRepositoryFiles::new());
    let images = Arc::new(ImageIconImages::new());
    let git_cli = Arc::new(GitCli::new());
    let load = LoadRepositoryIcon::new(files.clone(), images.clone());
    assert_eq!(load.execute(root).expect("load"), None);

    SetRepositoryIcon::new(files.clone(), images.clone(), git_cli.clone())
        .execute(
            root,
            &picture(pictures.path()),
            CropRect {
                x: 50,
                y: 0,
                side: 200,
            },
        )
        .expect("set");
    assert_eq!(
        git(root, &["status", "--porcelain"]),
        format!("A  {REPOSITORY_ICON_FILE_NAME}")
    );
    let icon = load.execute(root).expect("load").expect("icon");
    assert_eq!(icon.width(), REPOSITORY_ICON_SIZE);

    // Removing an icon that was never committed leaves nothing behind.
    let remove = RemoveRepositoryIcon::new(files.clone(), git_cli.clone());
    remove.execute(root).expect("remove");
    assert_eq!(git(root, &["status", "--porcelain"]), "");
    assert_eq!(load.execute(root).expect("load"), None);
}

#[test]
fn removing_a_committed_icon_stages_the_deletion() {
    let repo = TempDir::new().expect("temp dir");
    let pictures = TempDir::new().expect("temp dir");
    let root = repo.path();
    git(root, &["init", "-q"]);
    let files = Arc::new(FsRepositoryFiles::new());
    let git_cli = Arc::new(GitCli::new());
    SetRepositoryIcon::new(
        files.clone(),
        Arc::new(ImageIconImages::new()),
        git_cli.clone(),
    )
    .execute(
        root,
        &picture(pictures.path()),
        CropRect {
            x: 0,
            y: 0,
            side: 200,
        },
    )
    .expect("set");
    git(root, &["commit", "-q", "-m", "icon"]);

    RemoveRepositoryIcon::new(files, git_cli)
        .execute(root)
        .expect("remove");
    assert_eq!(
        git(root, &["status", "--porcelain"]),
        format!("D  {REPOSITORY_ICON_FILE_NAME}")
    );
    // Removing again (nothing left) is fine.
    RemoveRepositoryIcon::new(Arc::new(FsRepositoryFiles::new()), Arc::new(GitCli::new()))
        .execute(root)
        .expect("remove again");
}

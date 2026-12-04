//! Replaces the running application with a downloaded update.
//!
//! The archive is unpacked into a staging folder next to the installed
//! application (so the final move is a rename on the same volume), then:
//!
//! 1. the installed copy is renamed to `<name>.old`,
//! 2. the new copy is renamed into its place,
//! 3. `<name>.old` is deleted. Windows cannot delete a running program, so
//!    there it is deleted on the next start ([`SystemUpdateInstaller::remove_leftovers`]).
//!
//! If step 2 fails, step 1 is undone. The running process keeps working
//! from the renamed copy until it quits; the caller then starts the new
//! copy with [`UpdateInstaller::relaunch`].

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use cherry_git_application::{UpdateError, UpdateInstaller};
use cherry_git_domain::{UpdateArch, UpdateTarget};

use crate::platform;

/// Prefix of the staging folders created next to the application.
const STAGING_PREFIX: &str = ".cherry-git-update-";

/// What an update replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    /// A macOS application bundle (`Cherry Git.app`); the archive holds one
    /// `.app` folder.
    AppBundle,
    /// A single executable; the archive holds a file with this name.
    Executable(&'static str),
}

/// Unpacks `archive` into the (existing, empty) folder `destination`.
pub type Extractor = Box<dyn Fn(&Path, &Path) -> io::Result<()> + Send + Sync>;

/// Starts the application installed at the given location.
pub type Launcher = Box<dyn Fn(&Path) -> io::Result<()> + Send + Sync>;

/// [`UpdateInstaller`] for the copy of the application that is running.
pub struct SystemUpdateInstaller {
    target: Option<UpdateTarget>,
    location: Option<PathBuf>,
    kind: InstallKind,
    extract: Extractor,
    launch: Launcher,
}

impl SystemUpdateInstaller {
    /// The installer for this process: replaces the `.app` bundle on macOS
    /// and the executable elsewhere. Copies that cannot update themselves
    /// (a development build outside a bundle, a Linux AppImage, or an
    /// operating system or processor without release builds) report no
    /// [`UpdateInstaller::target`].
    #[must_use]
    pub fn for_this_process() -> Self {
        let kind = platform::UPDATE_INSTALL_KIND;
        let location = std::env::current_exe()
            .ok()
            .and_then(|exe| install_location(kind, &exe, std::env::var_os("APPIMAGE").is_some()));
        let target = platform::update_os()
            .zip(current_arch())
            .map(|(os, arch)| UpdateTarget { os, arch });
        Self::new(
            target,
            location,
            kind,
            Box::new(|archive, destination| {
                run(platform::extract_archive_command(archive, destination))
            }),
            Box::new(|location| platform::relaunch_command(location).spawn().map(drop)),
        )
    }

    /// An installer replacing `location` (when known) with archives built
    /// for `target`.
    #[must_use]
    pub fn new(
        target: Option<UpdateTarget>,
        location: Option<PathBuf>,
        kind: InstallKind,
        extract: Extractor,
        launch: Launcher,
    ) -> Self {
        Self {
            target,
            location,
            kind,
            extract,
            launch,
        }
    }

    /// What an update replaces, if this copy can update itself.
    #[must_use]
    pub fn location(&self) -> Option<&Path> {
        self.location.as_deref()
    }

    /// Deletes what an earlier update left behind: the replaced copy
    /// (`<name>.old`) and interrupted staging folders. Failures are only
    /// logged.
    pub fn remove_leftovers(&self) {
        let Some(location) = &self.location else {
            return;
        };
        remove_path(&old_path(location));
        let Some(parent) = location.parent() else {
            return;
        };
        let Ok(entries) = fs::read_dir(parent) else {
            return;
        };
        for entry in entries.flatten() {
            if entry
                .file_name()
                .to_string_lossy()
                .starts_with(STAGING_PREFIX)
            {
                remove_path(&entry.path());
            }
        }
    }

    fn install_at(&self, location: &Path, archive: &Path) -> Result<(), UpdateError> {
        let parent = location
            .parent()
            .ok_or_else(|| UpdateError::Io("the application has no folder".into()))?;
        let staging = parent.join(format!("{STAGING_PREFIX}{}", std::process::id()));
        remove_path(&staging);
        fs::create_dir(&staging).map_err(|error| install_error(&error, parent))?;
        let result = (self.extract)(archive, &staging)
            .map_err(|error| UpdateError::Io(format!("the update could not be unpacked: {error}")))
            .and_then(|()| find_entry(&staging, self.kind))
            .and_then(|entry| swap_in(&entry, location));
        remove_path(&staging);
        result
    }
}

impl UpdateInstaller for SystemUpdateInstaller {
    fn target(&self) -> Option<UpdateTarget> {
        self.location.as_ref().and(self.target)
    }

    fn install(&self, archive: &Path) -> Result<(), UpdateError> {
        let location = self.location.as_deref().ok_or(UpdateError::Unsupported)?;
        self.install_at(location, archive)
    }

    fn relaunch(&self) -> Result<(), UpdateError> {
        let location = self.location.as_deref().ok_or(UpdateError::Unsupported)?;
        (self.launch)(location).map_err(|error| UpdateError::Io(error.to_string()))
    }
}

/// The processor architecture release builds exist for, if any.
fn current_arch() -> Option<UpdateArch> {
    match std::env::consts::ARCH {
        "aarch64" => Some(UpdateArch::Aarch64),
        "x86_64" => Some(UpdateArch::X86_64),
        _ => None,
    }
}

/// What an update of the executable `exe` replaces: the enclosing `.app`
/// bundle for [`InstallKind::AppBundle`], or the executable itself. `None`
/// when the program is not where a release puts it (for example a
/// development build), or is a Linux AppImage (whose archives are not
/// published).
fn install_location(kind: InstallKind, exe: &Path, is_appimage: bool) -> Option<PathBuf> {
    match kind {
        InstallKind::AppBundle => {
            let macos_dir = exe.parent()?;
            let contents = macos_dir.parent()?;
            let bundle = contents.parent()?;
            let in_bundle = macos_dir.file_name()? == "MacOS"
                && contents.file_name()? == "Contents"
                && bundle.extension()? == "app";
            in_bundle.then(|| bundle.to_owned())
        }
        InstallKind::Executable(_) => (!is_appimage).then(|| exe.to_owned()),
    }
}

/// The unpacked application inside `staging`. Links are refused so an
/// archive cannot point the install at another file.
fn find_entry(staging: &Path, kind: InstallKind) -> Result<PathBuf, UpdateError> {
    let missing = || UpdateError::Io("the update archive does not contain the application".into());
    match kind {
        InstallKind::AppBundle => fs::read_dir(staging)
            .map_err(|error| UpdateError::Io(error.to_string()))?
            .flatten()
            .map(|entry| entry.path())
            .find(|path| {
                path.extension().is_some_and(|extension| extension == "app")
                    && fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
            })
            .ok_or_else(missing),
        InstallKind::Executable(file_name) => {
            let path = staging.join(file_name);
            fs::symlink_metadata(&path)
                .is_ok_and(|meta| meta.is_file())
                .then_some(path)
                .ok_or_else(missing)
        }
    }
}

/// `<location>.old`.
fn old_path(location: &Path) -> PathBuf {
    let mut name = location
        .file_name()
        .map_or_else(OsString::new, ToOwned::to_owned);
    name.push(".old");
    location.with_file_name(name)
}

/// Moves `new` to `location`, keeping the replaced copy until the move
/// succeeded.
fn swap_in(new: &Path, location: &Path) -> Result<(), UpdateError> {
    let parent = location.parent().unwrap_or(location);
    let old = old_path(location);
    remove_path(&old);
    fs::rename(location, &old).map_err(|error| install_error(&error, parent))?;
    if let Err(error) = fs::rename(new, location) {
        if let Err(restore) = fs::rename(&old, location) {
            tracing::error!(%restore, "the replaced application could not be restored");
        }
        return Err(install_error(&error, parent));
    }
    // Fails on Windows (the program is running); removed on next start.
    remove_path(&old);
    Ok(())
}

fn install_error(error: &io::Error, folder: &Path) -> UpdateError {
    if error.kind() == io::ErrorKind::PermissionDenied {
        UpdateError::PermissionDenied(folder.display().to_string())
    } else {
        UpdateError::Io(error.to_string())
    }
}

/// Deletes a file or folder if it exists; failures are only logged.
fn remove_path(path: &Path) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    let removed = if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    if let Err(error) = removed {
        tracing::debug!(%error, path = %path.display(), "update leftover not removed yet");
    }
}

/// Runs a short tool such as the unpacker, failing unless it succeeds.
fn run(mut command: Command) -> io::Result<()> {
    let output = command.output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{} ({})",
            String::from_utf8_lossy(&output.stderr).trim(),
            output.status
        )))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use cherry_git_domain::UpdateOs;

    use super::*;

    const TARGET: UpdateTarget = UpdateTarget {
        os: UpdateOs::Linux,
        arch: UpdateArch::X86_64,
    };

    /// An extractor that copies the files of `source` into the staging
    /// folder, standing in for unzip/tar.
    fn copy_from(source: PathBuf) -> Extractor {
        Box::new(move |_archive, destination| copy_tree(&source, destination))
    }

    fn copy_tree(source: &Path, destination: &Path) -> io::Result<()> {
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            let target = destination.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                fs::create_dir(&target)?;
                copy_tree(&entry.path(), &target)?;
            } else {
                fs::copy(entry.path(), target)?;
            }
        }
        Ok(())
    }

    fn installer(
        location: Option<PathBuf>,
        kind: InstallKind,
        extract: Extractor,
    ) -> SystemUpdateInstaller {
        SystemUpdateInstaller::new(Some(TARGET), location, kind, extract, Box::new(|_| Ok(())))
    }

    #[test]
    fn replaces_an_executable() {
        let root = tempfile::tempdir().unwrap();
        let app_dir = root.path().join("bin");
        let unpacked = root.path().join("unpacked");
        fs::create_dir_all(&app_dir).unwrap();
        fs::create_dir_all(&unpacked).unwrap();
        let exe = app_dir.join("cherry-git");
        fs::write(&exe, b"old").unwrap();
        fs::write(unpacked.join("cherry-git"), b"new").unwrap();

        let installer = installer(
            Some(exe.clone()),
            InstallKind::Executable("cherry-git"),
            copy_from(unpacked),
        );
        assert_eq!(installer.target(), Some(TARGET));
        installer.install(Path::new("archive.tar.gz")).unwrap();

        assert_eq!(fs::read(&exe).unwrap(), b"new");
        let left: Vec<_> = fs::read_dir(&app_dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(
            left,
            [OsString::from("cherry-git")],
            "old copy and staging removed"
        );
    }

    #[test]
    fn replaces_an_app_bundle() {
        let root = tempfile::tempdir().unwrap();
        let applications = root.path().join("Applications");
        let bundle = applications.join("Cherry Git.app");
        fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        fs::write(bundle.join("Contents/MacOS/cherry-git"), b"old").unwrap();
        let unpacked = root.path().join("unpacked");
        fs::create_dir_all(unpacked.join("Cherry Git.app/Contents/MacOS")).unwrap();
        fs::write(
            unpacked.join("Cherry Git.app/Contents/MacOS/cherry-git"),
            b"new",
        )
        .unwrap();

        let installer = installer(
            Some(bundle.clone()),
            InstallKind::AppBundle,
            copy_from(unpacked),
        );
        installer.install(Path::new("archive.zip")).unwrap();

        assert_eq!(
            fs::read(bundle.join("Contents/MacOS/cherry-git")).unwrap(),
            b"new"
        );
        assert_eq!(fs::read_dir(&applications).unwrap().count(), 1);
    }

    #[test]
    fn an_archive_without_the_application_changes_nothing() {
        let root = tempfile::tempdir().unwrap();
        let exe = root.path().join("cherry-git");
        fs::write(&exe, b"old").unwrap();
        let unpacked = root.path().join("unpacked");
        fs::create_dir_all(&unpacked).unwrap();
        fs::write(unpacked.join("readme.txt"), b"?").unwrap();

        let installer = installer(
            Some(exe.clone()),
            InstallKind::Executable("cherry-git"),
            copy_from(unpacked.clone()),
        );
        assert!(matches!(
            installer.install(Path::new("a")),
            Err(UpdateError::Io(_))
        ));
        let bundle_installer = installer_for_bundle(&root.path().join("X.app"), unpacked);
        assert!(matches!(
            bundle_installer.install(Path::new("a")),
            Err(UpdateError::Io(_))
        ));
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        assert!(!old_path(&exe).exists());
    }

    fn installer_for_bundle(bundle: &Path, unpacked: PathBuf) -> SystemUpdateInstaller {
        fs::create_dir_all(bundle).unwrap();
        installer(
            Some(bundle.to_owned()),
            InstallKind::AppBundle,
            copy_from(unpacked),
        )
    }

    #[test]
    fn unpacking_failures_are_reported() {
        let root = tempfile::tempdir().unwrap();
        let exe = root.path().join("cherry-git");
        fs::write(&exe, b"old").unwrap();
        let installer = installer(
            Some(exe.clone()),
            InstallKind::Executable("cherry-git"),
            Box::new(|_, _| Err(io::Error::other("corrupt"))),
        );
        let error = installer.install(Path::new("a")).unwrap_err();
        assert!(matches!(&error, UpdateError::Io(message) if message.contains("corrupt")));
        assert_eq!(fs::read(&exe).unwrap(), b"old");
        assert_eq!(
            fs::read_dir(root.path()).unwrap().count(),
            1,
            "staging removed"
        );
    }

    #[test]
    fn copies_that_cannot_update_report_no_target() {
        let installer = installer(None, InstallKind::AppBundle, Box::new(|_, _| Ok(())));
        assert_eq!(installer.target(), None);
        assert_eq!(installer.location(), None);
        assert_eq!(
            installer.install(Path::new("a")),
            Err(UpdateError::Unsupported)
        );
        assert_eq!(installer.relaunch(), Err(UpdateError::Unsupported));
        installer.remove_leftovers();
    }

    #[test]
    fn relaunch_starts_the_installed_location() {
        let launched = Arc::new(Mutex::new(None));
        let record = launched.clone();
        let installer = SystemUpdateInstaller::new(
            Some(TARGET),
            Some(PathBuf::from("/opt/cherry-git")),
            InstallKind::Executable("cherry-git"),
            Box::new(|_, _| Ok(())),
            Box::new(move |location| {
                *record.lock().unwrap() = Some(location.to_owned());
                Ok(())
            }),
        );
        installer.relaunch().unwrap();
        assert_eq!(
            *launched.lock().unwrap(),
            Some(PathBuf::from("/opt/cherry-git"))
        );

        let failing = SystemUpdateInstaller::new(
            Some(TARGET),
            Some(PathBuf::from("/opt/cherry-git")),
            InstallKind::Executable("cherry-git"),
            Box::new(|_, _| Ok(())),
            Box::new(|_| Err(io::Error::other("gone"))),
        );
        assert!(matches!(failing.relaunch(), Err(UpdateError::Io(_))));
    }

    #[test]
    fn leftovers_of_an_earlier_update_are_removed() {
        let root = tempfile::tempdir().unwrap();
        let exe = root.path().join("cherry-git.exe");
        fs::write(&exe, b"current").unwrap();
        fs::write(root.path().join("cherry-git.exe.old"), b"previous").unwrap();
        fs::create_dir(root.path().join(format!("{STAGING_PREFIX}123"))).unwrap();
        fs::write(root.path().join("other.txt"), b"keep").unwrap();

        installer(
            Some(exe),
            InstallKind::Executable("cherry-git.exe"),
            Box::new(|_, _| Ok(())),
        )
        .remove_leftovers();

        let mut left: Vec<_> = fs::read_dir(root.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                OsString::from("cherry-git.exe"),
                OsString::from("other.txt")
            ]
        );
    }

    #[test]
    fn finds_the_bundle_around_the_executable() {
        let exe = Path::new("/Applications/Cherry Git.app/Contents/MacOS/cherry-git");
        assert_eq!(
            install_location(InstallKind::AppBundle, exe, false),
            Some(PathBuf::from("/Applications/Cherry Git.app"))
        );
        for outside in [
            "/repo/target/debug/cherry-git",
            "/x/Contents/MacOS/cherry-git",
            "cherry-git",
        ] {
            assert_eq!(
                install_location(InstallKind::AppBundle, Path::new(outside), false),
                None,
                "{outside}"
            );
        }
    }

    #[test]
    fn executables_are_replaced_in_place_except_appimages() {
        let exe = Path::new("/opt/cherry-git/cherry-git");
        let kind = InstallKind::Executable("cherry-git");
        assert_eq!(install_location(kind, exe, false), Some(exe.to_owned()));
        assert_eq!(install_location(kind, exe, true), None);
    }

    #[test]
    fn permission_errors_name_the_folder() {
        let error = io::Error::from(io::ErrorKind::PermissionDenied);
        assert_eq!(
            install_error(&error, Path::new("/Applications")),
            UpdateError::PermissionDenied("/Applications".into())
        );
        assert!(matches!(
            install_error(&io::Error::other("x"), Path::new("/")),
            UpdateError::Io(_)
        ));
    }

    #[test]
    fn this_process_has_a_consistent_installer() {
        let installer = SystemUpdateInstaller::for_this_process();
        // Test binaries are not release installs: no bundle on macOS. On
        // other systems the test binary itself would be the location.
        if cfg!(target_os = "macos") {
            assert_eq!(installer.target(), None);
        }
        assert!(current_arch().is_some() || installer.target().is_none());
    }

    /// Packs `source`'s content the way releases are packed on this OS,
    /// then installs it with the real unpacker.
    #[cfg(unix)]
    #[test]
    fn real_archives_are_unpacked_with_the_system_tool() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let (entry, kind) = if cfg!(target_os = "macos") {
            fs::create_dir_all(source.join("Cherry Git.app/Contents/MacOS")).unwrap();
            fs::write(
                source.join("Cherry Git.app/Contents/MacOS/cherry-git"),
                b"new",
            )
            .unwrap();
            ("Cherry Git.app", InstallKind::AppBundle)
        } else {
            fs::create_dir_all(&source).unwrap();
            fs::write(source.join("cherry-git"), b"new").unwrap();
            ("cherry-git", InstallKind::Executable("cherry-git"))
        };
        let archive = root.path().join("update.archive");
        let mut pack = if cfg!(target_os = "macos") {
            let mut command = Command::new("/usr/bin/ditto");
            command
                .args(["-c", "-k", "--keepParent"])
                .arg(source.join(entry))
                .arg(&archive);
            command
        } else {
            let mut command = Command::new("tar");
            command
                .arg("-czf")
                .arg(&archive)
                .arg("-C")
                .arg(&source)
                .arg(entry);
            command
        };
        assert!(pack.status().unwrap().success());

        let installed = root.path().join("installed");
        fs::create_dir_all(&installed).unwrap();
        let location = installed.join(entry);
        if kind == InstallKind::AppBundle {
            fs::create_dir_all(&location).unwrap();
        } else {
            fs::write(&location, b"old").unwrap();
        }
        let installer = installer(
            Some(location.clone()),
            kind,
            Box::new(|archive, destination| {
                run(platform::extract_archive_command(archive, destination))
            }),
        );
        installer.install(&archive).unwrap();
        let program = if kind == InstallKind::AppBundle {
            location.join("Contents/MacOS/cherry-git")
        } else {
            location
        };
        assert_eq!(fs::read(program).unwrap(), b"new");
    }

    #[test]
    fn run_reports_tool_failures() {
        let ok = if cfg!(windows) {
            let mut command = Command::new("cmd");
            command.args(["/C", "exit 0"]);
            command
        } else {
            Command::new("true")
        };
        assert!(run(ok).is_ok());
        let failing = if cfg!(windows) {
            let mut command = Command::new("cmd");
            command.args(["/C", "exit 3"]);
            command
        } else {
            Command::new("false")
        };
        assert!(run(failing).is_err());
        assert!(run(Command::new("cherry-git-no-such-tool")).is_err());
    }
}

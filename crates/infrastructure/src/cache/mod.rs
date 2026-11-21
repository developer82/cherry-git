//! The application's cache directory: disposable data that can be
//! re-created, kept apart from settings so the user can clear it.
//!
//! Layout (under [`crate::filesystem::cache_dir_path`]):
//!
//! ```text
//! cherry-git/
//!   avatars/            CacheCategory::AuthorPhotos
//!     v1/               format version; bump to start afresh
//!       3f/3fa9….png    64×64 photo; file time = when it was stored
//!       c0/c0de….none   empty marker: no photo anywhere
//! ```
//!
//! File names are the SHA-256 of the normalized email address, so
//! addresses never appear on disk, and the two-character subfolders keep
//! directories small.

use std::fs;
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cherry_git_application::{
    AppCache, AppCacheError, AvatarCache, AvatarCacheError, CacheCategory, CachedAvatar,
    CachedAvatarEntry,
};
use cherry_git_domain::AvatarPhoto;
use cherry_git_shared::constants::APP_ID;
use image::{ImageFormat, RgbaImage};

use crate::avatars::{AVATAR_SIZE, normalize_image, sha256_hex};
use crate::persistence::write_atomically;

/// Folder of the author photo cache inside the cache directory.
const AVATARS_DIR: &str = "avatars";

/// Format version folder of the author photo cache.
const AVATARS_VERSION_DIR: &str = "v1";

/// Folder of `category` inside the cache directory.
fn category_dir_name(category: CacheCategory) -> &'static str {
    match category {
        CacheCategory::AuthorPhotos => AVATARS_DIR,
    }
}

/// The application's cache directory (see the module documentation).
#[derive(Debug, Clone)]
pub struct AppCacheDirectory {
    root: PathBuf,
}

impl AppCacheDirectory {
    /// Uses `root` as the cache directory. It is created when first
    /// written. Its last component must be the application id
    /// (`cherry-git`): clearing the whole cache deletes `root`, so it must
    /// never be a shared folder.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The cache directory.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The author photo cache inside this directory.
    #[must_use]
    pub fn avatar_cache(&self) -> FileAvatarCache {
        FileAvatarCache::new(
            self.root
                .join(category_dir_name(CacheCategory::AuthorPhotos))
                .join(AVATARS_VERSION_DIR),
        )
    }

    fn category_dir(&self, category: CacheCategory) -> PathBuf {
        self.root.join(category_dir_name(category))
    }
}

impl AppCache for AppCacheDirectory {
    fn size(&self, category: CacheCategory) -> Result<u64, AppCacheError> {
        Ok(tree_size(&self.category_dir(category))?)
    }

    fn clear(&self, category: CacheCategory) -> Result<(), AppCacheError> {
        Ok(remove_tree(&self.category_dir(category))?)
    }

    fn clear_all(&self) -> Result<(), AppCacheError> {
        if self.root.file_name().and_then(|name| name.to_str()) != Some(APP_ID) {
            return Err(format!(
                "refusing to delete {}: not the app cache",
                self.root.display()
            )
            .into());
        }
        Ok(remove_tree(&self.root)?)
    }
}

/// Total size of the files under `path`, without following symbolic
/// links; 0 if it does not exist.
fn tree_size(path: &Path) -> io::Result<u64> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    if !metadata.is_dir() {
        return Ok(metadata.len());
    }
    let mut total = 0_u64;
    for entry in fs::read_dir(path)? {
        total = total.saturating_add(tree_size(&entry?.path())?);
    }
    Ok(total)
}

/// Deletes `path` and everything under it (symbolic links are removed,
/// not followed); nothing to do if it does not exist.
fn remove_tree(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

/// Author photo lookups stored as files (see the module documentation).
#[derive(Debug, Clone)]
pub struct FileAvatarCache {
    dir: PathBuf,
}

impl FileAvatarCache {
    /// Stores entries under `dir`, created on the first write.
    #[must_use]
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Path of `email`'s entry with `extension`.
    fn entry_path(&self, email: &str, extension: &str) -> PathBuf {
        let hash = sha256_hex(email);
        self.dir
            .join(&hash[..2])
            .join(format!("{hash}.{extension}"))
    }

    /// Writes `bytes` to `path`, records `now` as its time, and removes the
    /// entry's other form at `other`.
    fn store(path: &Path, other: &Path, bytes: &[u8], now: SystemTime) -> io::Result<()> {
        write_atomically(path, bytes)?;
        fs::File::options()
            .write(true)
            .open(path)?
            .set_modified(now)?;
        match fs::remove_file(other) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

/// Modification time of `path`, or `None` if it does not exist.
fn stored_at(path: &Path) -> io::Result<Option<SystemTime>> {
    match fs::metadata(path) {
        Ok(metadata) => metadata.modified().map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

impl AvatarCache for FileAvatarCache {
    fn get(&self, email: &str) -> Result<Option<CachedAvatar>, AvatarCacheError> {
        let photo_path = self.entry_path(email, "png");
        if let Some(stored_at) = stored_at(&photo_path)? {
            let bytes = fs::read(&photo_path)?;
            return match normalize_image(&bytes, AVATAR_SIZE) {
                Some(photo) => Ok(Some(CachedAvatar {
                    entry: CachedAvatarEntry::Photo(photo),
                    stored_at,
                })),
                None => {
                    // Damaged entry: forget it so the photo is looked up again.
                    tracing::warn!("removing unreadable cached author photo");
                    fs::remove_file(&photo_path)?;
                    Ok(None)
                }
            };
        }
        Ok(
            stored_at(&self.entry_path(email, "none"))?.map(|stored_at| CachedAvatar {
                entry: CachedAvatarEntry::Missing,
                stored_at,
            }),
        )
    }

    fn put_photo(
        &self,
        email: &str,
        photo: &AvatarPhoto,
        now: SystemTime,
    ) -> Result<(), AvatarCacheError> {
        let image = RgbaImage::from_raw(photo.width(), photo.height(), photo.rgba().to_vec())
            .ok_or("photo pixels do not match its size")?;
        let mut png = Cursor::new(Vec::new());
        image.write_to(&mut png, ImageFormat::Png)?;
        Self::store(
            &self.entry_path(email, "png"),
            &self.entry_path(email, "none"),
            png.get_ref(),
            now,
        )?;
        Ok(())
    }

    fn put_missing(&self, email: &str, now: SystemTime) -> Result<(), AvatarCacheError> {
        Self::store(
            &self.entry_path(email, "none"),
            &self.entry_path(email, "png"),
            &[],
            now,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const EMAIL: &str = "ann@example.com";

    fn photo() -> AvatarPhoto {
        AvatarPhoto::new(
            AVATAR_SIZE,
            AVATAR_SIZE,
            vec![120; (AVATAR_SIZE * AVATAR_SIZE * 4) as usize],
        )
        .unwrap()
    }

    fn time(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    fn directory() -> (tempfile::TempDir, AppCacheDirectory) {
        let temp = tempfile::tempdir().unwrap();
        let cache = AppCacheDirectory::new(temp.path().join(APP_ID));
        (temp, cache)
    }

    #[test]
    fn empty_cache_has_no_entries() {
        let (_temp, directory) = directory();
        assert_eq!(directory.avatar_cache().get(EMAIL).unwrap(), None);
        assert_eq!(directory.size(CacheCategory::AuthorPhotos).unwrap(), 0);
    }

    #[test]
    fn photos_round_trip_with_their_time() {
        let (_temp, directory) = directory();
        let cache = directory.avatar_cache();
        cache.put_photo(EMAIL, &photo(), time(1_000_000)).unwrap();
        assert_eq!(
            cache.get(EMAIL).unwrap(),
            Some(CachedAvatar {
                entry: CachedAvatarEntry::Photo(photo()),
                stored_at: time(1_000_000),
            })
        );
        assert_eq!(cache.get("other@example.com").unwrap(), None);
    }

    #[test]
    fn entries_are_named_by_hash_in_subfolders() {
        let (_temp, directory) = directory();
        directory
            .avatar_cache()
            .put_missing(EMAIL, time(5))
            .unwrap();
        let hash = sha256_hex(EMAIL);
        let path = directory
            .root()
            .join("avatars")
            .join("v1")
            .join(&hash[..2])
            .join(format!("{hash}.none"));
        assert!(path.is_file());
    }

    #[test]
    fn a_miss_replaces_a_photo_and_back() {
        let (_temp, directory) = directory();
        let cache = directory.avatar_cache();
        cache.put_photo(EMAIL, &photo(), time(10)).unwrap();
        cache.put_missing(EMAIL, time(20)).unwrap();
        assert_eq!(
            cache.get(EMAIL).unwrap(),
            Some(CachedAvatar {
                entry: CachedAvatarEntry::Missing,
                stored_at: time(20),
            })
        );
        cache.put_photo(EMAIL, &photo(), time(30)).unwrap();
        let cached = cache.get(EMAIL).unwrap().unwrap();
        assert_eq!(cached.stored_at, time(30));
        assert!(!cache.entry_path(EMAIL, "none").exists());
    }

    #[test]
    fn damaged_photos_are_forgotten() {
        let (_temp, directory) = directory();
        let cache = directory.avatar_cache();
        let path = cache.entry_path(EMAIL, "png");
        write_atomically(&path, b"not a png").unwrap();
        assert_eq!(cache.get(EMAIL).unwrap(), None);
        assert!(!path.exists());
    }

    #[test]
    fn size_counts_every_file() {
        let (_temp, directory) = directory();
        let cache = directory.avatar_cache();
        cache.put_photo(EMAIL, &photo(), time(1)).unwrap();
        let png = fs::metadata(cache.entry_path(EMAIL, "png")).unwrap().len();
        write_atomically(&directory.root().join("avatars").join("stray"), &[0; 10]).unwrap();
        assert_eq!(
            directory.size(CacheCategory::AuthorPhotos).unwrap(),
            png + 10
        );
    }

    #[test]
    fn clearing_a_category_empties_it() {
        let (_temp, directory) = directory();
        directory
            .avatar_cache()
            .put_missing(EMAIL, time(1))
            .unwrap();
        write_atomically(&directory.root().join("other").join("keep"), b"x").unwrap();
        directory.clear(CacheCategory::AuthorPhotos).unwrap();
        assert_eq!(directory.avatar_cache().get(EMAIL).unwrap(), None);
        assert!(directory.root().join("other").join("keep").exists());
        // Clearing again is fine.
        directory.clear(CacheCategory::AuthorPhotos).unwrap();
    }

    #[test]
    fn clearing_all_deletes_the_directory() {
        let (_temp, directory) = directory();
        write_atomically(&directory.root().join("other").join("x"), b"x").unwrap();
        directory
            .avatar_cache()
            .put_missing(EMAIL, time(1))
            .unwrap();
        directory.clear_all().unwrap();
        assert!(!directory.root().exists());
        directory.clear_all().unwrap();
    }

    #[test]
    fn only_the_app_cache_folder_is_ever_deleted_whole() {
        let temp = tempfile::tempdir().unwrap();
        let shared = temp.path().join("Caches");
        fs::create_dir_all(&shared).unwrap();
        assert!(AppCacheDirectory::new(&shared).clear_all().is_err());
        assert!(shared.exists());
    }

    #[cfg(unix)]
    #[test]
    fn symbolic_links_are_not_followed() {
        let (temp, directory) = directory();
        let outside = temp.path().join("outside");
        write_atomically(&outside.join("big"), &[0; 1000]).unwrap();
        let avatars = directory.root().join("avatars");
        fs::create_dir_all(&avatars).unwrap();
        std::os::unix::fs::symlink(&outside, avatars.join("link")).unwrap();
        assert!(directory.size(CacheCategory::AuthorPhotos).unwrap() < 1000);
        directory.clear(CacheCategory::AuthorPhotos).unwrap();
        assert!(outside.join("big").exists());
    }
}

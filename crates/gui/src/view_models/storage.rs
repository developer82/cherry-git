//! View model for the Storage section of the settings dialog.

/// A kind of cached data the user can clear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheKind {
    /// Commit authors' profile photos.
    AuthorPhotos,
}

/// Unit of a displayed size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SizeUnit {
    /// Bytes.
    #[default]
    Bytes,
    /// Kibibytes (shown as "KB").
    Kilobytes,
    /// Mebibytes (shown as "MB").
    Megabytes,
    /// Gibibytes (shown as "GB").
    Gigabytes,
    /// Tebibytes (shown as "TB").
    Terabytes,
    /// Pebibytes (shown as "PB").
    Petabytes,
}

/// A size formatted for display: `value` in `unit`, e.g. "3.2" MB.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DisplaySize {
    /// The number, with at most one decimal.
    pub value: String,
    /// Its unit.
    pub unit: SizeUnit,
}

/// Space used by one kind of cached data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheUsageItem {
    /// What is cached.
    pub kind: CacheKind,
    /// Space it uses.
    pub size: DisplaySize,
}

/// What the Storage section shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StorageViewModel {
    /// Sizes are being read.
    pub loading: bool,
    /// The sizes could not be read.
    pub failed: bool,
    /// A clear is in progress.
    pub busy: bool,
    /// One row per kind of cached data.
    pub items: Vec<CacheUsageItem>,
}

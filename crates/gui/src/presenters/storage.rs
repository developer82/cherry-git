//! Storage section presenter: cache sizes for display.

use cherry_git_application::{CacheCategory, CacheScope, CacheUsage};

use crate::view_models::{CacheKind, CacheUsageItem, DisplaySize, SizeUnit, StorageViewModel};

/// Bytes per kibibyte.
const KIB: u64 = 1024;

/// The Storage section before sizes are known: every kind, loading.
#[must_use]
pub fn loading_storage() -> StorageViewModel {
    StorageViewModel {
        loading: true,
        failed: false,
        busy: false,
        items: CacheCategory::ALL
            .into_iter()
            .map(|category| CacheUsageItem {
                kind: cache_kind(category),
                size: display_size(0),
            })
            .collect(),
    }
}

/// The Storage section showing `usage`.
#[must_use]
pub fn present_storage(usage: &[CacheUsage]) -> StorageViewModel {
    StorageViewModel {
        loading: false,
        failed: false,
        busy: false,
        items: usage
            .iter()
            .map(|usage| CacheUsageItem {
                kind: cache_kind(usage.category),
                size: display_size(usage.bytes),
            })
            .collect(),
    }
}

/// Marks the sizes as unreadable, keeping the rows.
pub fn storage_failed(view_model: &mut StorageViewModel) {
    view_model.loading = false;
    view_model.failed = true;
}

/// What to clear for a cache kind picked in the UI.
#[must_use]
pub fn clear_scope(kind: Option<CacheKind>) -> CacheScope {
    match kind {
        Some(CacheKind::AuthorPhotos) => CacheScope::Category(CacheCategory::AuthorPhotos),
        None => CacheScope::All,
    }
}

/// The view-model kind of a cache category.
#[must_use]
pub fn cache_kind(category: CacheCategory) -> CacheKind {
    match category {
        CacheCategory::AuthorPhotos => CacheKind::AuthorPhotos,
    }
}

/// `bytes` in the largest binary unit (up to PB) that keeps the number at
/// least 1, with one decimal below 10 (e.g. "3.2" MB, "48" KB, "512" B).
#[must_use]
pub fn display_size(bytes: u64) -> DisplaySize {
    let units = [
        (KIB.pow(5), SizeUnit::Petabytes),
        (KIB.pow(4), SizeUnit::Terabytes),
        (KIB * KIB * KIB, SizeUnit::Gigabytes),
        (KIB * KIB, SizeUnit::Megabytes),
        (KIB, SizeUnit::Kilobytes),
    ];
    for (scale, unit) in units {
        if bytes >= scale {
            // Display only: precision loss above 2^53 bytes is irrelevant.
            #[allow(clippy::cast_precision_loss)]
            let amount = bytes as f64 / scale as f64;
            let value = if amount < 10.0 {
                format!("{amount:.1}")
            } else {
                format!("{amount:.0}")
            };
            return DisplaySize { value, unit };
        }
    }
    DisplaySize {
        value: bytes.to_string(),
        unit: SizeUnit::Bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(value: &str, unit: SizeUnit) -> DisplaySize {
        DisplaySize {
            value: value.into(),
            unit,
        }
    }

    #[test]
    fn sizes_use_the_largest_fitting_unit() {
        assert_eq!(display_size(0), size("0", SizeUnit::Bytes));
        assert_eq!(display_size(1023), size("1023", SizeUnit::Bytes));
        assert_eq!(display_size(1024), size("1.0", SizeUnit::Kilobytes));
        assert_eq!(
            display_size(48 * 1024 + 300),
            size("48", SizeUnit::Kilobytes)
        );
        assert_eq!(
            display_size(3 * 1024 * 1024 + 200 * 1024),
            size("3.2", SizeUnit::Megabytes)
        );
        assert_eq!(
            display_size(5 * 1024 * 1024 * 1024),
            size("5.0", SizeUnit::Gigabytes)
        );
        assert_eq!(
            display_size(1023 * 1024 * 1024 * 1024),
            size("1023", SizeUnit::Gigabytes)
        );
        assert_eq!(
            display_size(2048 * 1024 * 1024 * 1024),
            size("2.0", SizeUnit::Terabytes)
        );
        assert_eq!(
            display_size(3 * 1024_u64.pow(5)),
            size("3.0", SizeUnit::Petabytes)
        );
        assert_eq!(display_size(u64::MAX), size("16384", SizeUnit::Petabytes));
    }

    #[test]
    fn loading_lists_every_kind() {
        let storage = loading_storage();
        assert!(storage.loading);
        assert!(!storage.failed);
        assert_eq!(storage.items.len(), CacheCategory::ALL.len());
        assert_eq!(storage.items[0].kind, CacheKind::AuthorPhotos);
    }

    #[test]
    fn usage_is_shown_per_kind() {
        let storage = present_storage(&[CacheUsage {
            category: CacheCategory::AuthorPhotos,
            bytes: 2048,
        }]);
        assert!(!storage.loading);
        assert_eq!(
            storage.items,
            [CacheUsageItem {
                kind: CacheKind::AuthorPhotos,
                size: size("2.0", SizeUnit::Kilobytes),
            }]
        );
    }

    #[test]
    fn failure_keeps_the_rows() {
        let mut storage = loading_storage();
        storage_failed(&mut storage);
        assert!(!storage.loading);
        assert!(storage.failed);
        assert_eq!(storage.items.len(), 1);
    }

    #[test]
    fn kinds_map_to_clear_scopes() {
        assert_eq!(
            clear_scope(Some(CacheKind::AuthorPhotos)),
            CacheScope::Category(CacheCategory::AuthorPhotos)
        );
        assert_eq!(clear_scope(None), CacheScope::All);
    }
}

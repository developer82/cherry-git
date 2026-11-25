//! Storage section view model ⇄ Slint properties.

use std::rc::Rc;

use slint::{ModelRc, VecModel};

use crate::ui::{
    CacheKind as SlintCacheKind, CacheUsageData, MainWindow, SizeUnit as SlintSizeUnit,
};
use crate::view_models::{CacheKind, CacheUsageItem, SizeUnit, StorageViewModel};

/// Applies the Storage section. Must be called on the Slint event loop
/// thread.
pub(crate) fn apply_storage(window: &MainWindow, view_model: &StorageViewModel) {
    window.set_cache_usage(cache_usage(view_model));
    window.set_storage_loading(view_model.loading);
    window.set_storage_failed(view_model.failed);
    window.set_storage_busy(view_model.busy);
}

fn cache_usage(view_model: &StorageViewModel) -> ModelRc<CacheUsageData> {
    ModelRc::from(Rc::new(VecModel::from(
        view_model.items.iter().map(usage_data).collect::<Vec<_>>(),
    )))
}

fn usage_data(item: &CacheUsageItem) -> CacheUsageData {
    CacheUsageData {
        kind: match item.kind {
            CacheKind::AuthorPhotos => SlintCacheKind::AuthorPhotos,
        },
        size: item.size.value.as_str().into(),
        unit: size_unit_to_slint(item.size.unit),
    }
}

/// The Slint unit of a displayed size.
pub(crate) fn size_unit_to_slint(unit: SizeUnit) -> SlintSizeUnit {
    match unit {
        SizeUnit::Bytes => SlintSizeUnit::Bytes,
        SizeUnit::Kilobytes => SlintSizeUnit::Kilobytes,
        SizeUnit::Megabytes => SlintSizeUnit::Megabytes,
        SizeUnit::Gigabytes => SlintSizeUnit::Gigabytes,
        SizeUnit::Terabytes => SlintSizeUnit::Terabytes,
        SizeUnit::Petabytes => SlintSizeUnit::Petabytes,
    }
}

/// The view-model kind of a cache kind picked in the UI.
pub(crate) fn cache_kind_from_slint(kind: SlintCacheKind) -> CacheKind {
    match kind {
        SlintCacheKind::AuthorPhotos => CacheKind::AuthorPhotos,
    }
}

#[cfg(test)]
mod tests {
    use slint::Model;

    use super::*;
    use crate::view_models::DisplaySize;

    #[test]
    fn usage_rows_map_to_slint() {
        let units = [
            (SizeUnit::Bytes, SlintSizeUnit::Bytes),
            (SizeUnit::Kilobytes, SlintSizeUnit::Kilobytes),
            (SizeUnit::Megabytes, SlintSizeUnit::Megabytes),
            (SizeUnit::Gigabytes, SlintSizeUnit::Gigabytes),
            (SizeUnit::Terabytes, SlintSizeUnit::Terabytes),
            (SizeUnit::Petabytes, SlintSizeUnit::Petabytes),
        ];
        for (unit, expected) in units {
            let view_model = StorageViewModel {
                items: vec![CacheUsageItem {
                    kind: CacheKind::AuthorPhotos,
                    size: DisplaySize {
                        value: "3.2".into(),
                        unit,
                    },
                }],
                ..StorageViewModel::default()
            };
            let row = cache_usage(&view_model).row_data(0).unwrap();
            assert_eq!(row.kind, SlintCacheKind::AuthorPhotos);
            assert_eq!(row.size, "3.2");
            assert_eq!(row.unit, expected);
        }
    }

    #[test]
    fn cache_kind_maps_back_from_slint() {
        assert_eq!(
            cache_kind_from_slint(SlintCacheKind::AuthorPhotos),
            CacheKind::AuthorPhotos
        );
    }
}

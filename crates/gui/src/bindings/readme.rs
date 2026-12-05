//! Readme view model → the Slint `ReadmeBridge` global.

use slint::{ComponentHandle, StyledText};

use super::main_area::{model, slint_int};
use crate::ui::{
    MainWindow, ReadmeBlockData, ReadmeBlockKind as SlintBlockKind, ReadmeBridge,
    ReadmeLoad as SlintLoad, ReadmeTableRowData,
};
use crate::view_models::{
    ReadmeBlockKind, ReadmeBlockView, ReadmeLoad, ReadmeTableRowView, ReadmeViewModel,
};

/// Shows `view` on the Readme screen. Must be called on the Slint event
/// loop thread.
pub(crate) fn apply_readme(window: &MainWindow, view: &ReadmeViewModel) {
    let bridge = window.global::<ReadmeBridge>();
    bridge.set_load(load_to_slint(view.load));
    bridge.set_file_name(view.file_name.as_str().into());
    bridge.set_truncated(view.truncated);
    bridge.set_blocks(model(&view.blocks, block_data));
}

fn load_to_slint(load: ReadmeLoad) -> SlintLoad {
    match load {
        ReadmeLoad::Idle => SlintLoad::Idle,
        ReadmeLoad::Loading => SlintLoad::Loading,
        ReadmeLoad::Ready => SlintLoad::Ready,
        ReadmeLoad::Missing => SlintLoad::Missing,
        ReadmeLoad::Failed => SlintLoad::Failed,
    }
}

pub(super) fn block_data(block: &ReadmeBlockView) -> ReadmeBlockData {
    ReadmeBlockData {
        kind: match block.kind {
            ReadmeBlockKind::Heading => SlintBlockKind::Heading,
            ReadmeBlockKind::Paragraph => SlintBlockKind::Paragraph,
            ReadmeBlockKind::ListItem => SlintBlockKind::ListItem,
            ReadmeBlockKind::Quote => SlintBlockKind::Quote,
            ReadmeBlockKind::Code => SlintBlockKind::Code,
            ReadmeBlockKind::Rule => SlintBlockKind::Rule,
            ReadmeBlockKind::Table => SlintBlockKind::Table,
        },
        level: i32::from(block.level),
        depth: slint_int(block.depth),
        marker: block.marker.as_str().into(),
        text: if block.kind == ReadmeBlockKind::Code {
            StyledText::from_plain_text(&block.plain)
        } else {
            styled(&block.markdown, &block.plain)
        },
        plain: block.plain.as_str().into(),
        rows: model(&block.rows, row_data),
    }
}

fn row_data(row: &ReadmeTableRowView) -> ReadmeTableRowData {
    ReadmeTableRowData {
        cells: model(&row.cells, |cell| styled(cell, cell)),
        plain: row.plain.as_str().into(),
        header: row.header,
    }
}

/// The styled text of `markdown`; `plain` when Slint does not understand
/// the Markdown.
pub(crate) fn styled(markdown: &str, plain: &str) -> StyledText {
    StyledText::from_markdown(markdown).unwrap_or_else(|error| {
        tracing::debug!(%error, "text shown without formatting");
        StyledText::from_plain_text(plain)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenters::present_readme;

    #[test]
    fn every_presented_block_is_understood_by_slint() {
        let document = cherry_git_domain::parse_readme(
            "# Title *x*\n\nText with `code`, **bold**, ~~old~~ and [a link](https://example.com).\n\n\
             - item\n  - [ ] task\n\n> quote\n\n```\ncode\n```\n\n---\n\n| a | **b** |\n|---|---|\n| 1 | 2 |\n\n\
             line  \nbreak <br> html",
        );
        for block in present_readme(&document) {
            if block.kind != ReadmeBlockKind::Code {
                assert!(
                    StyledText::from_markdown(&block.markdown).is_ok(),
                    "{:?}",
                    block.markdown
                );
            }
            for row in &block.rows {
                for cell in &row.cells {
                    assert!(StyledText::from_markdown(cell).is_ok(), "{cell:?}");
                }
            }
        }
    }

    #[test]
    fn loads_map_to_slint() {
        assert_eq!(load_to_slint(ReadmeLoad::Idle), SlintLoad::Idle);
        assert_eq!(load_to_slint(ReadmeLoad::Loading), SlintLoad::Loading);
        assert_eq!(load_to_slint(ReadmeLoad::Ready), SlintLoad::Ready);
        assert_eq!(load_to_slint(ReadmeLoad::Missing), SlintLoad::Missing);
        assert_eq!(load_to_slint(ReadmeLoad::Failed), SlintLoad::Failed);
    }
}

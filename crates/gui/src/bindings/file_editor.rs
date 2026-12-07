//! Quick editor view models → the Slint `FileEditorBridge` global.

use cherry_git_domain::SyntaxStyle;
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::main_area::{model, slint_int, sync_in_place};
use crate::ui::{
    CodeLineData, CodeRunData, EditorLoad as SlintLoad, EditorPrompt as SlintPrompt,
    EditorSaveProblem, EditorTabData, FileEditorBridge, LineChangeKind, MainWindow,
    SyntaxStyleKind,
};
use crate::view_models::{
    CodeLine, CodeView, EditorLoad, EditorPrompt, FileEditorViewModel, LineChangeMark,
};

/// Shows the dialog's chrome. Must be called on the Slint event loop
/// thread.
pub(crate) fn apply_file_editor(window: &MainWindow, view: &FileEditorViewModel) {
    let bridge = window.global::<FileEditorBridge>();
    bridge.set_open(view.open);
    let tabs = model(&view.tabs, |tab| EditorTabData {
        title: tab.title.as_str().into(),
        path: tab.path.as_str().into(),
        dirty: tab.dirty,
    });
    bridge.set_tabs(sync_in_place(bridge.get_tabs(), tabs));
    bridge.set_active_tab(view.active.map_or(-1, slint_int));
    bridge.set_load(load_to_slint(view.load));
    bridge.set_language(view.language.as_str().into());
    bridge.set_line_ending(view.line_ending.as_str().into());
    bridge.set_saving(view.saving);
    bridge.set_save_problem(if view.save_failed {
        EditorSaveProblem::Failed
    } else {
        EditorSaveProblem::None
    });
    bridge.set_prompt(match view.prompt {
        EditorPrompt::None => SlintPrompt::None,
        EditorPrompt::DiscardTab(_) => SlintPrompt::DiscardTab,
        EditorPrompt::ChangedOnDisk => SlintPrompt::ChangedOnDisk,
        EditorPrompt::DiscardEdits => SlintPrompt::DiscardEdits,
    });
    bridge.set_prompt_file(view.prompt_file.as_str().into());
}

/// Shows the colored lines in view in `capacity` reusable slots: line `n`
/// goes in slot `n % capacity`, so scrolling and editing set only the
/// slots whose line changed. `shown` is what each slot shows; it starts
/// empty and is kept by the caller between calls.
pub(crate) fn apply_code_view(
    window: &MainWindow,
    view: &CodeView,
    capacity: usize,
    shown: &mut Vec<Option<CodeLine>>,
) {
    let bridge = window.global::<FileEditorBridge>();
    bridge.set_line_count(slint_int(view.line_count.max(1)));
    let capacity = capacity.max(view.lines.len()).max(1);
    let reusable = shown.len() == capacity
        && bridge
            .get_lines()
            .as_any()
            .downcast_ref::<VecModel<CodeLineData>>()
            .is_some_and(|slots| slots.row_count() == capacity);
    if !reusable {
        let slots: Vec<CodeLineData> = (0..capacity).map(|_| empty_slot()).collect();
        bridge.set_lines(ModelRc::from(std::rc::Rc::new(VecModel::from(slots))));
        *shown = vec![None; capacity];
    }
    let mut wanted: Vec<Option<&CodeLine>> = vec![None; capacity];
    for line in &view.lines {
        wanted[line.index % capacity] = Some(line);
    }
    let lines = bridge.get_lines();
    let Some(slots) = lines.as_any().downcast_ref::<VecModel<CodeLineData>>() else {
        return;
    };
    for (slot, line) in wanted.into_iter().enumerate() {
        if shown[slot].as_ref() == line {
            continue;
        }
        slots.set_row_data(slot, line.map_or_else(empty_slot, line_data));
        shown[slot] = line.cloned();
    }
}

fn empty_slot() -> CodeLineData {
    CodeLineData {
        line: -1,
        runs: ModelRc::default(),
        change: LineChangeKind::None,
        deleted_above: false,
        deleted_below: false,
    }
}

fn line_data(line: &CodeLine) -> CodeLineData {
    CodeLineData {
        line: slint_int(line.index),
        runs: model(&line.runs, |run| CodeRunData {
            style: style_to_slint(run.style),
            text: run.text.as_str().into(),
        }),
        change: match line.mark {
            LineChangeMark::None => LineChangeKind::None,
            LineChangeMark::Added => LineChangeKind::Added,
            LineChangeMark::Modified => LineChangeKind::Modified,
        },
        deleted_above: line.deleted_above,
        deleted_below: line.deleted_below,
    }
}

/// Replaces the edited text with `text`, the first lines of another file
/// (another tab, a reload); the view scrolls to the top.
pub(crate) fn replace_editor_text(window: &MainWindow, text: &str) {
    let bridge = window.global::<FileEditorBridge>();
    bridge.set_text(text.into());
    bridge.set_window_first_line(0);
    bridge.set_text_serial(bridge.get_text_serial().wrapping_add(1));
}

/// Moves the text input's window: it now holds `text`, starting at line
/// `first_line`, with `anchor..focus` selected. The view does not scroll.
pub(crate) fn show_window_text(
    window: &MainWindow,
    text: &str,
    first_line: usize,
    anchor: usize,
    focus: usize,
) {
    let bridge = window.global::<FileEditorBridge>();
    // Off before the text changes: the text input reports its cursor as
    // soon as its text is replaced.
    bridge.set_follow_cursor(false);
    bridge.set_window_first_line(slint_int(first_line));
    set_editor_text_and_selection(window, text, anchor, focus);
}

/// Sets the widest line's width in columns (the scrollable width).
pub(crate) fn set_content_columns(window: &MainWindow, columns: usize) {
    window
        .global::<FileEditorBridge>()
        .set_content_columns(slint_int(columns));
}

/// Sets the text after an edit made by Rust, and selects `anchor..focus`.
pub(crate) fn set_editor_text_and_selection(
    window: &MainWindow,
    text: &str,
    anchor: usize,
    focus: usize,
) {
    let bridge = window.global::<FileEditorBridge>();
    bridge.set_text(text.into());
    bridge.set_selection_anchor(slint_int(anchor));
    bridge.set_selection_focus(slint_int(focus));
    bridge.set_selection_serial(bridge.get_selection_serial().wrapping_add(1));
}

/// Empties the lines (no tab is shown).
pub(crate) fn clear_code_view(window: &MainWindow) {
    let bridge = window.global::<FileEditorBridge>();
    bridge.set_lines(ModelRc::default());
    bridge.set_line_count(1);
}

fn load_to_slint(load: EditorLoad) -> SlintLoad {
    match load {
        EditorLoad::Loading => SlintLoad::Loading,
        EditorLoad::Ready => SlintLoad::Ready,
        EditorLoad::Missing => SlintLoad::Missing,
        EditorLoad::TooLarge => SlintLoad::TooLarge,
        EditorLoad::Binary => SlintLoad::Binary,
        EditorLoad::NotText => SlintLoad::NotText,
        EditorLoad::Failed => SlintLoad::Failed,
    }
}

fn style_to_slint(style: SyntaxStyle) -> SyntaxStyleKind {
    match style {
        SyntaxStyle::Plain => SyntaxStyleKind::Plain,
        SyntaxStyle::Keyword => SyntaxStyleKind::Keyword,
        SyntaxStyle::String => SyntaxStyleKind::String,
        SyntaxStyle::Comment => SyntaxStyleKind::Comment,
        SyntaxStyle::Number => SyntaxStyleKind::Number,
        SyntaxStyle::Constant => SyntaxStyleKind::Constant,
        SyntaxStyle::Type => SyntaxStyleKind::Type,
        SyntaxStyle::Function => SyntaxStyleKind::Function,
        SyntaxStyle::Operator => SyntaxStyleKind::Operator,
        SyntaxStyle::Punctuation => SyntaxStyleKind::Punctuation,
        SyntaxStyle::Attribute => SyntaxStyleKind::Attribute,
        SyntaxStyle::Tag => SyntaxStyleKind::Tag,
        SyntaxStyle::Heading => SyntaxStyleKind::Heading,
        SyntaxStyle::Invalid => SyntaxStyleKind::Invalid,
    }
}

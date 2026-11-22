//! Conflict resolver presenter.

use cherry_git_domain::{ConflictDocument, ConflictKind, HunkChoice};

use crate::presenters::operations::operation_kind;
use crate::state::conflicts::{ConflictSession, FileWork};
use crate::view_models::{
    ConflictFileKind, ConflictFileRow, ConflictHunkView, ConflictResolverViewModel, HunkChoiceView,
};

/// The view of a conflict kind.
#[must_use]
pub fn conflict_file_kind(kind: ConflictKind) -> ConflictFileKind {
    match kind {
        ConflictKind::Content => ConflictFileKind::Content,
        ConflictKind::DeletedByUs => ConflictFileKind::DeletedByUs,
        ConflictKind::DeletedByThem => ConflictFileKind::DeletedByThem,
        ConflictKind::Binary => ConflictFileKind::Binary,
    }
}

/// The view of a hunk choice.
#[must_use]
pub fn hunk_choice_view(choice: HunkChoice) -> HunkChoiceView {
    match choice {
        HunkChoice::Unresolved => HunkChoiceView::Unresolved,
        HunkChoice::Ours => HunkChoiceView::Ours,
        HunkChoice::Theirs => HunkChoiceView::Theirs,
        HunkChoice::OursThenTheirs => HunkChoiceView::OursThenTheirs,
        HunkChoice::TheirsThenOurs => HunkChoiceView::TheirsThenOurs,
    }
}

/// The hunk choice for a view choice.
#[must_use]
pub fn hunk_choice(view: HunkChoiceView) -> HunkChoice {
    match view {
        HunkChoiceView::Unresolved => HunkChoice::Unresolved,
        HunkChoiceView::Ours => HunkChoice::Ours,
        HunkChoiceView::Theirs => HunkChoice::Theirs,
        HunkChoiceView::OursThenTheirs => HunkChoice::OursThenTheirs,
        HunkChoiceView::TheirsThenOurs => HunkChoice::TheirsThenOurs,
    }
}

/// Whether `text` still has conflict markers (or a broken conflict).
fn has_markers(text: &str) -> bool {
    ConflictDocument::parse(text).map_or(true, |document| document.hunk_count() > 0)
}

/// What the resolver shows for `session`.
#[must_use]
pub(crate) fn present_resolver(session: &ConflictSession) -> ConflictResolverViewModel {
    let files = session
        .files()
        .iter()
        .enumerate()
        .map(|(index, file)| ConflictFileRow {
            path: file.path.clone(),
            kind: conflict_file_kind(file.kind),
            resolved: session.is_resolved(index),
            selected: session.selected() == Some(index),
        })
        .collect();
    let (hunks, edited, loading) = match session.work() {
        Some(FileWork::Hunks {
            document,
            choices,
            edited,
        }) => (
            document
                .hunks()
                .zip(choices)
                .map(|(hunk, choice)| ConflictHunkView {
                    ours: hunk.ours.clone(),
                    theirs: hunk.theirs.clone(),
                    choice: hunk_choice_view(*choice),
                })
                .collect(),
            edited.is_some(),
            false,
        ),
        Some(FileWork::Loading) => (Vec::new(), false, true),
        _ => (Vec::new(), false, false),
    };
    let result = session.result_text();
    let file_kind = match session.work() {
        None | Some(FileWork::Resolved) => None,
        Some(_) => session.selected_kind().map(conflict_file_kind),
    };
    ConflictResolverViewModel {
        operation: session.operation().map(operation_kind),
        ours_label: session.ours_label().to_owned(),
        theirs_label: session.theirs_label(),
        files,
        file_kind,
        busy: session.busy() || loading,
        markers_left: edited && has_markers(&result),
        hunks,
        result,
        edited,
        can_mark_resolved: session.resolution().is_some(),
        resolved_count: session.resolved_count(),
        all_resolved: session.all_resolved(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cherry_git_application::ConflictFileContent;
    use cherry_git_domain::{ConflictedFile, InProgressOperation};

    use crate::view_models::OperationKind;

    fn session() -> ConflictSession {
        ConflictSession::new(
            Some(InProgressOperation::Merge),
            "main".into(),
            None,
            vec![
                ConflictedFile {
                    path: "a.txt".into(),
                    kind: ConflictKind::Content,
                },
                ConflictedFile {
                    path: "gone.txt".into(),
                    kind: ConflictKind::DeletedByUs,
                },
            ],
        )
    }

    #[test]
    fn lists_files_and_shows_hunks_with_choices() {
        let mut session = session();
        let view = present_resolver(&session);
        assert_eq!(view.files.len(), 2);
        assert_eq!(view.file_kind, None);
        assert_eq!(view.operation, Some(OperationKind::Merge));
        let request = session.select(0).unwrap();
        assert!(present_resolver(&session).busy);
        let document =
            ConflictDocument::parse("<<<<<<< HEAD\na\n=======\nb\n>>>>>>> dev\n").unwrap();
        session.finish_load(
            request.generation,
            Some(ConflictFileContent::Hunks(document)),
        );
        session.choose(0, HunkChoice::Theirs);
        let view = present_resolver(&session);
        assert!(view.files[0].selected);
        assert_eq!(view.file_kind, Some(ConflictFileKind::Content));
        assert_eq!(view.theirs_label, "dev");
        assert_eq!(view.hunks[0].choice, HunkChoiceView::Theirs);
        assert_eq!(view.result, "b\n");
        assert!(view.can_mark_resolved && !view.edited && !view.markers_left);
        session.edit("<<<<<<< x\n".into());
        let view = present_resolver(&session);
        assert!(view.edited && view.markers_left && view.can_mark_resolved);
    }

    #[test]
    fn whole_file_conflicts_have_no_hunks() {
        let mut session = session();
        let request = session.select(1).unwrap();
        session.finish_load(
            request.generation,
            Some(ConflictFileContent::WholeFile(None)),
        );
        let view = present_resolver(&session);
        assert_eq!(view.file_kind, Some(ConflictFileKind::DeletedByUs));
        assert!(view.hunks.is_empty() && !view.can_mark_resolved);
        session.update_files(vec![]);
        let view = present_resolver(&session);
        assert!(view.all_resolved);
        assert_eq!(view.resolved_count, 2);
        assert_eq!(view.file_kind, None);
    }

    #[test]
    fn kinds_and_choices_round_trip() {
        for kind in [
            ConflictKind::Content,
            ConflictKind::DeletedByUs,
            ConflictKind::DeletedByThem,
            ConflictKind::Binary,
        ] {
            let _ = conflict_file_kind(kind);
        }
        assert_eq!(
            conflict_file_kind(ConflictKind::Binary),
            ConflictFileKind::Binary
        );
        for choice in [
            HunkChoice::Unresolved,
            HunkChoice::Ours,
            HunkChoice::Theirs,
            HunkChoice::OursThenTheirs,
            HunkChoice::TheirsThenOurs,
        ] {
            assert_eq!(hunk_choice(hunk_choice_view(choice)), choice);
        }
    }
}

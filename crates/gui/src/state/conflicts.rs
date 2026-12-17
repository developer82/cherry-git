//! State of the conflict resolver: the conflicted files, which were
//! resolved in this session, and the choices for the file shown.
//!
//! Pure state with explicit transitions; the conflict controller performs
//! the git work and feeds the results in. Loads carry a generation number
//! so a slow read for a file no longer shown is ignored.

use cherry_git_application::{ConflictFileContent, Resolution};
use cherry_git_domain::{
    ConflictDocument, ConflictKind, ConflictSide, ConflictedFile, HunkChoice, InProgressOperation,
};

/// The selected file's content and the user's work on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FileWork {
    /// Being read.
    Loading,
    /// Hunks with a choice each; `edited` holds hand-edited result text.
    Hunks {
        document: ConflictDocument,
        choices: Vec<HunkChoice>,
        edited: Option<String>,
    },
    /// Only a whole side can be chosen.
    WholeFile,
    /// Resolved in this session.
    Resolved,
}

/// A request to read a conflicted file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LoadRequest {
    pub generation: u64,
    pub file: ConflictedFile,
}

/// The resolver's state; see the module documentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConflictSession {
    operation: Option<InProgressOperation>,
    ours_label: String,
    theirs_label: Option<String>,
    /// Every file conflicted when the session started (or since).
    files: Vec<ConflictedFile>,
    resolved: Vec<bool>,
    selected: Option<usize>,
    work: Option<FileWork>,
    generation: u64,
    /// A resolve or finish runs.
    busy: bool,
}

impl ConflictSession {
    /// A session for `files`, conflicted by `operation`. `ours_label` names
    /// the current side; `theirs_label` the incoming one when known.
    pub(crate) fn new(
        operation: Option<InProgressOperation>,
        ours_label: String,
        theirs_label: Option<String>,
        files: Vec<ConflictedFile>,
    ) -> Self {
        let resolved = vec![false; files.len()];
        Self {
            operation,
            ours_label,
            theirs_label,
            files,
            resolved,
            selected: None,
            work: None,
            generation: 0,
            busy: false,
        }
    }

    pub(crate) fn operation(&self) -> Option<&InProgressOperation> {
        self.operation.as_ref()
    }

    pub(crate) fn ours_label(&self) -> &str {
        &self.ours_label
    }

    /// The incoming side's name: as given, or the label of the shown file's
    /// first conflict marker.
    pub(crate) fn theirs_label(&self) -> String {
        if let Some(label) = &self.theirs_label {
            return label.clone();
        }
        match &self.work {
            Some(FileWork::Hunks { document, .. }) => document
                .hunks()
                .next()
                .map(|hunk| hunk.theirs_label.clone())
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    pub(crate) fn files(&self) -> &[ConflictedFile] {
        &self.files
    }

    pub(crate) fn is_resolved(&self, index: usize) -> bool {
        self.resolved.get(index).copied().unwrap_or(false)
    }

    pub(crate) fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub(crate) fn work(&self) -> Option<&FileWork> {
        self.work.as_ref()
    }

    /// Differs each time a file is shown.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn busy(&self) -> bool {
        self.busy
    }

    pub(crate) fn set_busy(&mut self, busy: bool) {
        self.busy = busy;
    }

    pub(crate) fn resolved_count(&self) -> usize {
        self.resolved.iter().filter(|resolved| **resolved).count()
    }

    pub(crate) fn all_resolved(&self) -> bool {
        self.resolved.iter().all(|resolved| *resolved)
    }

    /// Shows file `index`. Returns the read to perform, or `None` for an
    /// unknown index or a file already resolved (shown as such).
    pub(crate) fn select(&mut self, index: usize) -> Option<LoadRequest> {
        let file = self.files.get(index)?.clone();
        self.selected = Some(index);
        self.generation += 1;
        if self.is_resolved(index) {
            self.work = Some(FileWork::Resolved);
            return None;
        }
        self.work = Some(FileWork::Loading);
        Some(LoadRequest {
            generation: self.generation,
            file,
        })
    }

    /// Shows the first unresolved file; see [`Self::select`].
    pub(crate) fn select_next_unresolved(&mut self) -> Option<LoadRequest> {
        let index = (0..self.files.len()).find(|index| !self.is_resolved(*index))?;
        self.select(index)
    }

    /// A read finished; ignored unless it is for the file still shown.
    pub(crate) fn finish_load(&mut self, generation: u64, content: Option<ConflictFileContent>) {
        if generation != self.generation || self.work != Some(FileWork::Loading) {
            return;
        }
        self.work = Some(match content {
            Some(ConflictFileContent::Hunks(document)) => FileWork::Hunks {
                choices: vec![HunkChoice::Unresolved; document.hunk_count()],
                document,
                edited: None,
            },
            Some(ConflictFileContent::WholeFile(_)) | None => FileWork::WholeFile,
        });
    }

    /// Chooses `choice` for hunk `index` (ignored after a hand edit).
    pub(crate) fn choose(&mut self, index: usize, choice: HunkChoice) {
        if let Some(FileWork::Hunks {
            choices,
            edited: None,
            ..
        }) = &mut self.work
            && let Some(slot) = choices.get_mut(index)
        {
            *slot = choice;
        }
    }

    /// Chooses `choice` for every hunk (ignored after a hand edit).
    pub(crate) fn choose_all(&mut self, choice: HunkChoice) {
        if let Some(FileWork::Hunks {
            choices,
            edited: None,
            ..
        }) = &mut self.work
        {
            choices.fill(choice);
        }
    }

    /// The user edited the result text by hand.
    pub(crate) fn edit(&mut self, text: String) {
        if let Some(FileWork::Hunks { edited, .. }) = &mut self.work {
            *edited = Some(text);
        }
    }

    /// Drops the hand edits; the result follows the choices again.
    pub(crate) fn reset_edits(&mut self) {
        if let Some(FileWork::Hunks { edited, .. }) = &mut self.work {
            *edited = None;
        }
    }

    /// The result text shown: the hand-edited text, or the choices applied
    /// with unresolved hunks still marked.
    pub(crate) fn result_text(&self) -> String {
        match &self.work {
            Some(FileWork::Hunks {
                document,
                choices,
                edited,
            }) => edited
                .clone()
                .unwrap_or_else(|| document.render_partial(choices)),
            _ => String::new(),
        }
    }

    /// How the shown file would be resolved with Mark resolved: the edited
    /// text, or the rendered choices once every hunk has one.
    pub(crate) fn resolution(&self) -> Option<Resolution> {
        match &self.work {
            Some(FileWork::Hunks {
                document,
                choices,
                edited,
            }) if !self.busy => edited
                .clone()
                .or_else(|| document.render(choices))
                .map(Resolution::Text),
            _ => None,
        }
    }

    /// Resolution keeping one side of the shown file (`None` when no
    /// unresolved file is shown).
    pub(crate) fn side_resolution(&self, side: ConflictSide) -> Option<Resolution> {
        match self.work {
            Some(FileWork::Hunks { .. } | FileWork::WholeFile) if !self.busy => {
                Some(Resolution::Side(side))
            }
            _ => None,
        }
    }

    /// The path of the file shown.
    pub(crate) fn selected_path(&self) -> Option<&str> {
        self.files
            .get(self.selected?)
            .map(|file| file.path.as_str())
    }

    /// Git reports `remaining` files still conflicted: the others are
    /// resolved; new ones (a rebase's next commit) are added.
    pub(crate) fn update_files(&mut self, remaining: Vec<ConflictedFile>) {
        for (index, file) in self.files.iter().enumerate() {
            self.resolved[index] = !remaining.iter().any(|other| other.path == file.path);
        }
        for file in remaining {
            match self.files.iter().position(|known| known.path == file.path) {
                Some(index) => self.resolved[index] = false,
                None => {
                    self.files.push(file);
                    self.resolved.push(false);
                }
            }
        }
        if let Some(index) = self.selected
            && self.is_resolved(index)
        {
            self.work = Some(FileWork::Resolved);
        }
    }

    /// The kind of the file shown.
    pub(crate) fn selected_kind(&self) -> Option<ConflictKind> {
        self.files.get(self.selected?).map(|file| file.kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, kind: ConflictKind) -> ConflictedFile {
        ConflictedFile {
            path: path.into(),
            kind,
        }
    }

    fn session() -> ConflictSession {
        ConflictSession::new(
            Some(InProgressOperation::Merge),
            "main".into(),
            None,
            vec![
                file("a.txt", ConflictKind::Content),
                file("b.bin", ConflictKind::Binary),
            ],
        )
    }

    fn document() -> ConflictDocument {
        ConflictDocument::parse(
            "x\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feature\ny\n\
             <<<<<<< HEAD\n1\n=======\n2\n>>>>>>> feature\n",
        )
        .unwrap()
    }

    fn loaded() -> ConflictSession {
        let mut session = session();
        let request = session.select(0).unwrap();
        session.finish_load(
            request.generation,
            Some(ConflictFileContent::Hunks(document())),
        );
        session
    }

    #[test]
    fn selecting_loads_and_stale_loads_are_ignored() {
        let mut session = session();
        assert_eq!(session.select(5), None);
        let first = session.select(0).unwrap();
        let second = session.select(1).unwrap();
        session.finish_load(
            first.generation,
            Some(ConflictFileContent::Hunks(document())),
        );
        assert_eq!(session.work(), Some(&FileWork::Loading));
        session.finish_load(
            second.generation,
            Some(ConflictFileContent::WholeFile(None)),
        );
        assert_eq!(session.work(), Some(&FileWork::WholeFile));
        assert_eq!(session.selected_path(), Some("b.bin"));
        assert_eq!(session.selected_kind(), Some(ConflictKind::Binary));
        assert_eq!(session.resolution(), None);
        assert_eq!(
            session.side_resolution(ConflictSide::Ours),
            Some(Resolution::Side(ConflictSide::Ours))
        );
    }

    #[test]
    fn failed_loads_fall_back_to_whole_file() {
        let mut session = session();
        let request = session.select(0).unwrap();
        session.finish_load(request.generation, None);
        assert_eq!(session.work(), Some(&FileWork::WholeFile));
    }

    #[test]
    fn choices_render_the_result_once_complete() {
        let mut session = loaded();
        assert_eq!(session.theirs_label(), "feature");
        assert!(session.result_text().contains("<<<<<<<"));
        assert_eq!(session.resolution(), None);
        session.choose(0, HunkChoice::Theirs);
        session.choose(9, HunkChoice::Theirs);
        assert_eq!(session.resolution(), None);
        session.choose(1, HunkChoice::OursThenTheirs);
        assert_eq!(
            session.resolution(),
            Some(Resolution::Text("x\ntheirs\ny\n1\n2\n".into()))
        );
        session.choose_all(HunkChoice::Ours);
        assert_eq!(session.result_text(), "x\nours\ny\n1\n");
        session.set_busy(true);
        assert_eq!(session.resolution(), None);
        assert_eq!(session.side_resolution(ConflictSide::Theirs), None);
        assert!(session.busy());
    }

    #[test]
    fn hand_edits_override_and_lock_choices_until_reset() {
        let mut session = loaded();
        session.edit("mine\n".into());
        session.choose(0, HunkChoice::Ours);
        session.choose_all(HunkChoice::Ours);
        assert_eq!(session.result_text(), "mine\n");
        assert_eq!(
            session.resolution(),
            Some(Resolution::Text("mine\n".into()))
        );
        session.reset_edits();
        assert!(session.result_text().contains("<<<<<<<"));
        assert_eq!(session.resolution(), None);
    }

    #[test]
    fn updating_files_marks_resolved_and_adds_new_conflicts() {
        let mut session = loaded();
        assert_eq!(session.ours_label(), "main");
        assert_eq!(session.operation(), Some(&InProgressOperation::Merge));
        session.update_files(vec![file("b.bin", ConflictKind::Binary)]);
        assert!(session.is_resolved(0));
        assert_eq!(session.work(), Some(&FileWork::Resolved));
        assert_eq!(session.resolved_count(), 1);
        assert!(!session.all_resolved());
        let request = session.select_next_unresolved().unwrap();
        assert_eq!(request.file.path, "b.bin");
        session.update_files(vec![file("c.txt", ConflictKind::Content)]);
        assert_eq!(session.files().len(), 3);
        assert!(session.is_resolved(1) && !session.is_resolved(2));
        assert_eq!(session.select(0), None);
        assert_eq!(session.work(), Some(&FileWork::Resolved));
        assert_eq!(session.result_text(), "");
        session.update_files(vec![]);
        assert!(session.all_resolved());
        assert_eq!(session.select_next_unresolved(), None);
    }

    #[test]
    fn known_incoming_label_wins() {
        let session = ConflictSession::new(None, "a".into(), Some("b".into()), vec![]);
        assert_eq!(session.theirs_label(), "b");
    }
}

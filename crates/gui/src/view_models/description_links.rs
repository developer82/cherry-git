//! View models for the description links page of the repository
//! settings dialog.

use cherry_git_domain::DescriptionLinkProblem;

/// One saved rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescriptionLinkRow {
    /// The rule's name.
    pub name: String,
    /// Its regular expression.
    pub pattern: String,
    /// Its link template.
    pub url: String,
    /// Why it makes no links; `None` when it is valid.
    pub problem: Option<DescriptionLinkProblem>,
}

/// A link the edited rule makes in the sample text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkPreview {
    /// The matched text.
    pub text: String,
    /// Where it links.
    pub url: String,
}

/// The rule being edited: whether it can be saved, and what it links in
/// the sample text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkDraftView {
    /// Why it cannot be saved; `None` when it can.
    pub problem: Option<DescriptionLinkProblem>,
    /// Links in the sample text (empty when there is a problem).
    pub preview: Vec<LinkPreview>,
}

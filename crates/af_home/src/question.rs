//! Ask a question (HA 3.11): the one research question a save may put to the pack's cards.

use crate::ids::ProjectId;
use serde::{Deserialize, Serialize};

/// The question a Bench works on, with the leads its Trial drew (HA 3.11).
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuestionJob {
    pub project: ProjectId,
    pub tag: String,
    /// Card ids in draw order; empty until the Trial.
    pub leads: Vec<String>,
    pub pick: Option<String>,
    pub proved: bool,
}

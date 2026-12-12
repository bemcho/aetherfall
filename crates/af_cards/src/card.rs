use crate::use_row::{Field, Use};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    pub id: String,
    pub rev: u32,
    pub kind: CardKind,
    pub fixed: bool,
    pub retired: bool,
    pub real: Option<RealHalf>,
    pub game: Option<GameHalf>,
    pub prov: Provenance,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum CardKind {
    Real,
    Relic,
    Story,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RealHalf {
    pub title: String,
    pub authors: Vec<String>,
    pub author_count: u32,
    pub byline: Option<String>,
    pub year: u16,
    pub venue: String,
    pub status: Status,
    pub source_url: String,
    pub doi: Option<String>,
    pub known: String,
    pub found: String,
    pub matters: String,
    pub terms: Vec<(String, String)>,
    pub abstract_text: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Status {
    Preprint,
    Reviewed,
    Established,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameHalf {
    pub name: String,
    pub field: Field,
    pub tier: u8,
    pub tags: Vec<String>,
    pub needs: Vec<(String, u8)>,
    pub join: Option<(Field, Field)>,
    #[serde(default)]
    pub bridge: Option<String>,
    pub uses: Vec<Use>,
    #[serde(default)]
    pub common_use: Option<Use>,
    pub pattern: Option<String>,
    #[serde(default)]
    pub primer_of: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    pub source: String,
    pub source_id: String,
    pub facts_from: String,
    pub licence: String,
    pub licence_url: String,
    pub paper_licence_url: Option<String>,
    pub licence_seen_on: String,
    pub licence_seen_by: SeenBy,
    pub abstract_ok: bool,
    pub attribution: String,
    pub drafted_by: String,
    pub reviewed_by: String,
    pub reviewed_on: String,
    pub retraction_checked_on: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SeenBy {
    Tool,
    Person,
}

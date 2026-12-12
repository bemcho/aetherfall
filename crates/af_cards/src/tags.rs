use crate::use_row::{Area, Field};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagRow {
    pub id: String,
    pub field: Field,
    pub covers: String,
    pub areas: [Area; 3],
    pub relic: bool,
}

pub fn parse_tags(text: &str) -> Result<Vec<TagRow>, String> {
    crate::parse_rows(text)
}

pub fn builtin_tags() -> Vec<TagRow> {
    parse_tags(include_str!("../../../data/cards/tags.ron")).expect("data/cards/tags.ron")
}

pub fn tag<'a>(tags: &'a [TagRow], id: &str) -> Option<&'a TagRow> {
    tags.iter().find(|row| row.id == id)
}

use crate::card::{Card, CardKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, fs, path::Path};

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    pub id: String,
    pub title: String,
    pub version: (u16, u16, u16),
    pub format: u32,
    pub card_count: u32,
    pub content_hash: String,
    pub build_date: String,
    pub sources: Vec<SourceUse>,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceUse {
    pub name: String,
    pub cards: u32,
    pub licence: String,
    pub url: String,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackStamp {
    pub id: String,
    pub version: (u16, u16, u16),
    pub content_hash: String,
}

#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlicePack {
    pub pack: Pack,
    pub cards: Vec<Card>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum PackError {
    Missing(String),
    Parse {
        file: String,
        message: String,
    },
    Format(u32),
    CardCount {
        said: u32,
        found: u32,
    },
    ContentHash {
        said: String,
        found: String,
    },
    NotReal {
        id: String,
    },
    Fixed {
        id: String,
    },
    ForbiddenFile(String),
    Invalid {
        id: String,
        field: String,
        message: String,
    },
}
pub const PACK_FORMAT: u32 = 1;

impl SlicePack {
    pub fn stamp(&self) -> PackStamp {
        PackStamp {
            id: self.pack.id.clone(),
            version: self.pack.version,
            content_hash: self.pack.content_hash.clone(),
        }
    }
    pub fn pool(&self) -> Vec<&Card> {
        self.cards
            .iter()
            .filter(|c| !c.retired && !is_primer(c))
            .collect()
    }
    pub fn primers(&self) -> Vec<&Card> {
        self.cards.iter().filter(|c| is_primer(c)).collect()
    }
    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards.iter().find(|c| c.id == id)
    }
}
fn is_primer(card: &Card) -> bool {
    card.game.as_ref().is_some_and(|g| g.primer_of.is_some())
}

pub fn content_hash(cards_ron: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(cards_ron))
}

fn write_ron(value: &impl Serialize) -> String {
    let layout = ron::ser::PrettyConfig::new()
        .depth_limit(8)
        .indentor("    ")
        .new_line("\n")
        .separate_tuple_members(false)
        .enumerate_arrays(false)
        .extensions(ron::extensions::Extensions::IMPLICIT_SOME)
        .struct_names(true);
    let mut text = ron::ser::to_string_pretty(value, layout).expect("serializable card data");
    text.push('\n');
    text
}
pub fn write_card(card: &Card) -> String {
    write_ron(card)
}
pub fn write_cards(cards: &[Card]) -> String {
    let mut sorted: Vec<_> = cards.iter().collect();
    sorted.sort_by_key(|card| &card.id);
    write_ron(&sorted)
}

fn parse<T: serde::de::DeserializeOwned>(file: &str, bytes: &[u8]) -> Result<T, PackError> {
    ron::de::from_bytes(bytes).map_err(|error| PackError::Parse {
        file: file.into(),
        message: error.to_string(),
    })
}

pub fn load_pack(
    pack_ron: &str,
    cards_ron: &[u8],
    other_files: &[String],
    core: bool,
) -> Result<SlicePack, PackError> {
    let pack: Pack = parse("pack.ron", pack_ron.as_bytes())?;
    if pack.format != PACK_FORMAT {
        return Err(PackError::Format(pack.format));
    }
    let found = content_hash(cards_ron);
    if found != pack.content_hash {
        return Err(PackError::ContentHash {
            said: pack.content_hash,
            found,
        });
    }
    let cards: Vec<Card> = parse("cards.ron", cards_ron)?;
    if cards.len() != pack.card_count as usize {
        return Err(PackError::CardCount {
            said: pack.card_count,
            found: cards.len() as u32,
        });
    }
    if !core
        && let Some(file) = other_files
            .iter()
            .find(|f| matches!(f.as_str(), "tags.ron" | "patterns.ron"))
    {
        return Err(PackError::ForbiddenFile(file.clone()));
    }
    validate_cards(&cards, core)?;
    Ok(SlicePack { pack, cards })
}

fn validate_cards(cards: &[Card], core: bool) -> Result<(), PackError> {
    let mut ids = BTreeSet::new();
    for card in cards {
        if !core && card.fixed {
            return Err(PackError::Fixed {
                id: card.id.clone(),
            });
        }
        if !core && card.kind != CardKind::Real {
            return Err(PackError::NotReal {
                id: card.id.clone(),
            });
        }
        let invalid = |field: &str, message: &str| PackError::Invalid {
            id: card.id.clone(),
            field: field.into(),
            message: message.into(),
        };
        if !ids.insert(&card.id) {
            return Err(invalid("id", "duplicate card id"));
        }
        if let Some(game) = &card.game
            && game.primer_of.is_none()
        {
            if game.bridge.is_none() {
                return Err(invalid("bridge", "required outside a Primer"));
            }
            if game.common_use.is_none() {
                return Err(invalid("common_use", "required outside a Primer"));
            }
        }
    }
    Ok(())
}

pub fn load_pack_dir(dir: &Path, core: bool) -> Result<SlicePack, PackError> {
    let read = |file: &str| fs::read(dir.join(file)).map_err(|_| PackError::Missing(file.into()));
    let pack = String::from_utf8(read("pack.ron")?).map_err(|e| PackError::Parse {
        file: "pack.ron".into(),
        message: e.to_string(),
    })?;
    let cards = read("cards.ron")?;
    let other: Vec<_> = ["tags.ron", "patterns.ron"]
        .into_iter()
        .filter(|f| dir.join(f).exists())
        .map(String::from)
        .collect();
    load_pack(&pack, &cards, &other, core)
}

pub fn builtin_slice() -> Result<SlicePack, PackError> {
    load_pack(
        include_str!("../../../packs/slice/pack.ron"),
        include_bytes!("../../../packs/slice/cards.ron"),
        &[],
        false,
    )
}

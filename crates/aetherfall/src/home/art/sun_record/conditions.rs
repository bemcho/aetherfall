//! What has to hold for the record to be used, and why it is not.

use std::fmt;

use bevy::prelude::*;

use super::{FOLDER_VARIABLE, index::IndexError, reading::ReadError};

/// The graphics memory that stays free beside the pictures.
pub(super) const SPARE_BYTES: u64 = 1 << 30;

/// Why Recorded is chosen and the record is not used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Unused {
    NoFolder,
    BadIndex(IndexError),
    NotLiveHome,
    GoldenLight,
    GardensNotAtUltra,
    PlantsToCome,
    ShaderToCome,
    UnknownShader,
    No16BitPictures,
    PictureTooWide { side: u32, widest: u32 },
    NoClusteredDecals,
    NoMemoryReported,
    MemoryShort { needed: u64 },
    Unread(ReadError),
}

impl Unused {
    /// Whether something is broken, rather than merely not as the record needs it.
    pub(super) fn is_a_fault(&self) -> bool {
        matches!(
            self,
            Self::BadIndex(_) | Self::UnknownShader | Self::Unread(_)
        )
    }

    /// Whether the record is on its way rather than lacking anything.
    pub(super) fn is_a_wait(&self) -> bool {
        matches!(self, Self::PlantsToCome | Self::ShaderToCome)
    }

    /// Whether the graphics card's own answer stands against the record.
    pub(super) fn is_the_cards_no(&self) -> bool {
        matches!(
            self,
            Self::No16BitPictures
                | Self::PictureTooWide { .. }
                | Self::NoClusteredDecals
                | Self::NoMemoryReported
                | Self::MemoryShort { .. }
        )
    }
}

impl fmt::Display for Unused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoFolder => write!(formatter, "{FOLDER_VARIABLE} is not set"),
            Self::BadIndex(error) => error.fmt(formatter),
            Self::NotLiveHome => formatter.write_str("this is not live Home"),
            Self::GoldenLight => formatter.write_str("Golden light in Home is on"),
            Self::GardensNotAtUltra => formatter.write_str("no gardens are planted at Ultra"),
            Self::PlantsToCome => formatter.write_str("the gardens are not planted yet"),
            Self::ShaderToCome => formatter.write_str("the shadow shader is not there yet"),
            Self::UnknownShader => formatter.write_str(
                "the engine's shadow shader is not the one the game was written for, \
                 so nothing would read the recording",
            ),
            Self::No16BitPictures => {
                formatter.write_str("the graphics card reads no 16-bit pictures")
            }
            Self::PictureTooWide { side, widest } => write!(
                formatter,
                "a picture is {side} points wide, and the graphics card takes {widest}"
            ),
            Self::NoClusteredDecals => {
                formatter.write_str("the graphics card can use no clustered decals")
            }
            Self::NoMemoryReported => formatter.write_str("the graphics driver reports no memory"),
            Self::MemoryShort { needed } => write!(
                formatter,
                "less than {needed} bytes of graphics memory are free"
            ),
            Self::Unread(error) => error.fmt(formatter),
        }
    }
}

/// What the graphics card offers the pictures. Without a renderer it offers nothing; a test sets
/// its own.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Card {
    pub(super) reads_16_bit: bool,
    /// The most points a side of a picture.
    pub(super) widest_picture: u32,
    pub(super) clustered_decals: bool,
    /// `None` where the driver reports no memory.
    pub(super) free_bytes: Option<u64>,
}

/// The gardens of Ultra, whose plants' shade the record holds.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum UltraGardens {
    /// A lower choice, or gardens that will not be planted.
    #[default]
    Lacking,
    /// Not yet planted and fitted.
    ToCome,
    Planted,
}

/// Whether the engine's shadow shader reads the record. `preview_light/sun_penumbra.rs` says so.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::home) enum ShadowShader {
    #[default]
    Awaited,
    ReadsTheRecord,
    /// Not the text the game was written for, so it stays without the record's.
    Unknown,
}

/// What the game shows and on what, as far as the record asks.
#[derive(Clone, Copy, Debug)]
pub(super) struct Surroundings {
    pub(super) live_home: bool,
    pub(super) golden_light: bool,
    pub(super) gardens: UltraGardens,
    pub(super) shader: ShadowShader,
    pub(super) card: Card,
}

impl Surroundings {
    /// What fails of all that has to hold while pictures `side` points wide are read and held, or
    /// is waited for before they are read.
    pub(super) fn lacking(&self, side: u32) -> Option<Unused> {
        self.before_the_card()
            .or_else(|| self.lacking_of_the_card(side))
    }

    /// What fails or is waited for of the game's side of it, which can be told before the card is
    /// asked.
    pub(super) fn before_the_card(&self) -> Option<Unused> {
        if !self.live_home {
            Some(Unused::NotLiveHome)
        } else if self.golden_light {
            Some(Unused::GoldenLight)
        } else if self.shader == ShadowShader::Unknown {
            // Before the gardens: no choice of theirs would help.
            Some(Unused::UnknownShader)
        } else if self.gardens == UltraGardens::Lacking {
            Some(Unused::GardensNotAtUltra)
        } else if self.shader == ShadowShader::Awaited {
            Some(Unused::ShaderToCome)
        } else if self.gardens == UltraGardens::ToCome {
            Some(Unused::PlantsToCome)
        } else {
            None
        }
    }

    fn lacking_of_the_card(&self, side: u32) -> Option<Unused> {
        let Card {
            reads_16_bit,
            widest_picture,
            clustered_decals,
            ..
        } = self.card;
        if !reads_16_bit {
            Some(Unused::No16BitPictures)
        } else if side > widest_picture {
            Some(Unused::PictureTooWide {
                side,
                widest: widest_picture,
            })
        } else if !clustered_decals {
            Some(Unused::NoClusteredDecals)
        } else {
            None
        }
    }

    /// Whether the card lacks room for `picture_bytes`. Asked only before a reading: the pictures
    /// themselves take that room once they are there.
    pub(super) fn lacking_room(&self, picture_bytes: u64) -> Option<Unused> {
        let needed = picture_bytes + SPARE_BYTES;
        match self.card.free_bytes {
            None => Some(Unused::NoMemoryReported),
            Some(free) if free < needed => Some(Unused::MemoryShort { needed }),
            Some(_) => None,
        }
    }
}

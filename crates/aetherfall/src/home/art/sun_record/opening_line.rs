//! The line that opens the Recorded choice's tooltip while the record is not in use: one for every
//! reason, worded in the Home text.

use super::{conditions::Unused, index::IndexError, reading::ReadError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OpeningLine {
    NoRecording,
    Damaged,
    /// The file may well be sound: nothing was learnt of what it holds.
    Unread,
    NeedsGardens,
    NeedsMemory,
    CardCannot,
    Loading,
}

impl OpeningLine {
    pub(super) const fn text_key(self) -> &'static str {
        match self {
            Self::NoRecording => "sun_shadows.unused.no_recording",
            Self::Damaged => "sun_shadows.unused.damaged",
            Self::Unread => "sun_shadows.unused.unread",
            Self::NeedsGardens => "sun_shadows.unused.gardens",
            Self::NeedsMemory => "sun_shadows.unused.memory",
            Self::CardCannot => "sun_shadows.unused.card",
            Self::Loading => "sun_shadows.loading",
        }
    }

    /// `None` where the view has a light of its own, so that the row does not count: golden light,
    /// for which the grey row says its own reason, and any view but live Home.
    pub(super) const fn of(why: &Unused) -> Option<Self> {
        match why {
            Unused::NotLiveHome | Unused::GoldenLight => None,
            Unused::NoFolder => Some(Self::NoRecording),
            Unused::BadIndex(error) => Some(Self::of_the_index(error)),
            Unused::GardensNotAtUltra => Some(Self::NeedsGardens),
            Unused::PlantsToCome | Unused::ShaderToCome => Some(Self::Loading),
            // Nothing is read; the log names the cause.
            Unused::UnknownShader => Some(Self::Unread),
            Unused::MemoryShort { .. } => Some(Self::NeedsMemory),
            Unused::No16BitPictures
            | Unused::PictureTooWide { .. }
            | Unused::NoClusteredDecals
            | Unused::NoMemoryReported => Some(Self::CardCannot),
            Unused::Unread(error) => Some(Self::of_the_pictures(error)),
        }
    }

    /// A record of another city, game or format is none for this one.
    const fn of_the_index(error: &IndexError) -> Self {
        match error {
            IndexError::Missing
            | IndexError::Format(_)
            | IndexError::OtherCity(_)
            | IndexError::NoGardens(_)
            | IndexError::OtherGardens(_)
            | IndexError::OtherSun
            | IndexError::OtherWind(_)
            | IndexError::OtherPose(_) => Self::NoRecording,
            IndexError::Unreadable(_) => Self::Unread,
            IndexError::Malformed(_)
            | IndexError::Sizes
            | IndexError::SquareCount(_)
            | IndexError::Place(_)
            | IndexError::Codes(_)
            | IndexError::Pictures => Self::Damaged,
        }
    }

    const fn of_the_pictures(error: &ReadError) -> Self {
        match error {
            ReadError::Length { .. } | ReadError::Sum { .. } => Self::Damaged,
            ReadError::Unreadable { .. } | ReadError::NoThread(_) | ReadError::Broke => {
                Self::Unread
            }
        }
    }
}

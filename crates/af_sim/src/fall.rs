//! The destruction queue and the rules that make a section fall (M2).

use crate::{
    AnchorId, PillarId, SectionId, SquadId,
    event::{AnchorPart, LossCause},
};

/// A part or squad to remove in phase 1 of the next tick.
///
/// The derived order (section, then the variant order of `Destroyed`) is the tie-break
/// table of architecture 3.1.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) struct Destruction {
    pub section: SectionId,
    pub what: Destroyed,
}

// M4 inserts Building(BuildingId, RemovalCause) after Squad; M5 inserts
// Bridge(BridgeId, RemovalCause) after it.
#[expect(
    dead_code,
    reason = "the variants are queued by the destruction rules of Tasks 7b to 9b; remove this then"
)]
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub(crate) enum Destroyed {
    Squad(SquadId, LossCause),
    AnchorPart(AnchorId, AnchorPart),
    Pillar(PillarId),
}

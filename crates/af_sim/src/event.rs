//! Events raised during the most recent simulation step.

use crate::{
    AnchorId, IslandId, Seat, SectionId, SquadId, Target, command::Refusal, outcome::Outcome,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SimEvent {
    Refused {
        seat: Seat,
        reason: Refusal,
    },
    VolleyFired {
        squad: SquadId,
        target: Target,
    },
    UnderAttack {
        seat: Seat,
        what: Target,
    },
    SquadLost {
        squad: SquadId,
        seat: Seat,
        cause: LossCause,
    },
    AnchorOffline {
        anchor: AnchorId,
        part: AnchorPart,
    },
    FloodStarted {
        island: IslandId,
    },
    FloodEnded {
        island: IslandId,
    },
    SealStarted {
        island: IslandId,
    },
    SealEnded {
        island: IslandId,
    },
    IslandSwallowed {
        island: IslandId,
    },
    CountdownStarted {
        section: SectionId,
        by: Option<Seat>,
    },
    FallRefused {
        section: SectionId,
    },
    SectionDetached {
        section: SectionId,
    },
    SectionGone {
        section: SectionId,
    },
    FallPaid {
        seat: Seat,
        aether: i32,
    },
    /// The last event of the last step.
    MatchEnded {
        outcome: Outcome,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum LossCause {
    Combat,
    Flood,
    Fall,
    Swallow,
    SpanLost,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum AnchorPart {
    Pylon,
    Core,
}

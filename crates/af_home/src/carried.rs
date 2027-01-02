//! What a closed Month hands on to the next one (H8). A new Month begins from the data and this
//! alone, so no number of the last Month's end is ever added to twice.

use crate::{
    covenant,
    data::HomeData,
    events,
    ids::PlotId,
    ledger::{BuiltUse, DiscoveryState, HomeState},
    measures::{BuildFrom, Measures},
    sim::{HomeSetup, HomeSetupError, starting_discoveries},
    summary,
};
use af_cards::{pack::SlicePack, use_row::Field};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
    num::NonZeroU16,
};

/// The findings, uses and cards a Month begins with, each named by its id. The default is a home
/// that has played no Month yet.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CarriedOver {
    /// The number of the Month that begins with it.
    pub month: NonZeroU16,
    /// The events the last Month had, in the order they were answered.
    pub last_events: Vec<String>,
    /// Whether a Say has been held. It once unlocked 3x speed, which is free now: nothing reads it.
    pub fast_unlocked: bool,
    /// The discoveries proved so far; each is free in the new Month.
    pub findings: BTreeSet<String>,
    /// In build order.
    pub uses: Vec<CarriedUse>,
    /// The science cards proved so far, in the order they were.
    pub cards: Vec<String>,
    /// How many Trials have drawn their leads so far, by field and tier: the next one draws anew.
    pub draws: BTreeMap<(Field, u8), u32>,
    /// For show: a Mark's Echo came in the Month that set it.
    pub marks: BTreeSet<String>,
    /// Always empty: no Plot is carried over yet.
    pub plots: Vec<PlotId>,
}

/// A use that stands, and how it was built, which decides what it gives.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CarriedUse {
    pub use_id: String,
    pub from: BuildFrom,
}

/// One thing carried over, by its id.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum CarriedThing {
    Finding(String),
    Use(String),
    Card(String),
    Mark(String),
    Event(String),
}

impl fmt::Display for CarriedThing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, id) = match self {
            Self::Finding(id) => ("discovery", id),
            Self::Use(id) => ("use", id),
            Self::Card(id) => ("card", id),
            Self::Mark(id) => ("Mark", id),
            Self::Event(id) => ("event", id),
        };
        write!(f, "{kind} {id}")
    }
}

/// Why no Month can begin with what the last one handed on.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum CarriedError {
    /// This game's data or pack does not have it.
    Unknown(CarriedThing),
    /// It would give what it gives twice.
    Repeated(CarriedThing),
}

impl fmt::Display for CarriedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown(thing) => write!(
                f,
                "the last Month handed on {thing}, which this game does not have"
            ),
            Self::Repeated(thing) => write!(f, "the last Month handed on {thing} twice"),
        }
    }
}

impl std::error::Error for CarriedError {}

impl From<CarriedError> for HomeSetupError {
    fn from(error: CarriedError) -> Self {
        Self {
            message: error.to_string(),
        }
    }
}

impl Default for CarriedOver {
    fn default() -> Self {
        Self::NOTHING
    }
}

impl CarriedOver {
    /// What the first Month of a home begins with.
    pub const NOTHING: Self = Self {
        month: NonZeroU16::MIN,
        last_events: vec![],
        fast_unlocked: false,
        findings: BTreeSet::new(),
        uses: vec![],
        cards: vec![],
        draws: BTreeMap::new(),
        marks: BTreeSet::new(),
        plots: vec![],
    };

    pub fn is_nothing(&self) -> bool {
        *self == Self::NOTHING
    }

    /// What the Month at `state`, begun with `setup`, hands on; `None` until it is closed. The one
    /// place that decides what stays.
    pub(crate) fn from_closed(
        state: &HomeState,
        setup: &HomeSetup,
        data: &HomeData,
    ) -> Option<Self> {
        let ledger = &state.ledger;
        if !ledger.closed {
            return None;
        }
        let answered = ledger.events_done.iter();
        let mut cards = setup.carried.cards.clone();
        cards.extend(summary::sealed_card(ledger));
        Some(Self {
            month: setup.carried.month.saturating_add(1),
            last_events: answered.map(|(event, _)| event.clone()).collect(),
            fast_unlocked: ledger.fast_unlocked,
            findings: proved_findings(state, data),
            uses: ledger.built.iter().map(CarriedUse::of).collect(),
            cards,
            draws: ledger.draws.clone(),
            marks: ledger.marks.clone(),
            plots: vec![],
        })
    }

    /// Refuses the first id that `data` or `pack` does not have, then a use or a card held twice.
    pub(crate) fn check(
        &self,
        data: &HomeData,
        pack: Option<&SlicePack>,
    ) -> Result<(), CarriedError> {
        let unknown = self.first_unknown(data, pack).map(CarriedError::Unknown);
        let refused = unknown.or_else(|| self.first_repeated().map(CarriedError::Repeated));
        refused.map_or(Ok(()), Err)
    }

    fn first_unknown(&self, data: &HomeData, pack: Option<&SlicePack>) -> Option<CarriedThing> {
        use CarriedThing::{Card, Event, Finding, Mark, Use};
        let is_known = |thing: &CarriedThing| match thing {
            Finding(id) => data.entry(id).is_some(),
            Use(id) => data.use_row(id).is_some(),
            Card(id) => pack.is_some_and(|pack| pack.card(id).is_some()),
            Mark(id) => data.mark.slice_marks.contains(id),
            Event(id) => events::event(data, id).is_some(),
        };
        let findings = self.findings.iter().cloned().map(Finding);
        let marks = self.marks.iter().cloned().map(Mark);
        let last_events = self.last_events.iter().cloned().map(Event);
        let mut things = findings
            .chain(self.uses_and_cards())
            .chain(marks)
            .chain(last_events);
        things.find(|thing| !is_known(thing))
    }

    fn first_repeated(&self) -> Option<CarriedThing> {
        let mut seen = BTreeSet::new();
        let mut things = self.uses_and_cards();
        things.find(|thing| !seen.insert(thing.clone()))
    }

    fn uses_and_cards(&self) -> impl Iterator<Item = CarriedThing> {
        let uses = self.uses.iter().map(|built| built.use_id.clone());
        let cards = self.cards.iter().cloned();
        uses.map(CarriedThing::Use)
            .chain(cards.map(CarriedThing::Card))
    }

    /// Every discovery as the new Month holds it: a carried finding is free, any other starts as
    /// the data says.
    pub(crate) fn discoveries(&self, data: &HomeData) -> BTreeMap<String, DiscoveryState> {
        let mut discoveries = starting_discoveries(data);
        let findings = self.findings.iter().cloned();
        discoveries.extend(findings.map(|id| (id, DiscoveryState::Free)));
        discoveries
    }

    /// Every use built so far as the new Month's ledger lists it: there from day 1.
    pub(crate) fn built_uses(&self) -> Vec<BuiltUse> {
        let uses = self.uses.iter().map(|carried| BuiltUse {
            use_id: carried.use_id.clone(),
            from: carried.from,
            day: 1,
        });
        uses.collect()
    }

    /// The data's start with what each carried use gives added once, held within the clamp.
    pub(crate) fn start_measures(&self, data: &HomeData) -> Measures {
        let start = data.start.measures();
        let gains = self.built_uses().into_iter().flat_map(|built| {
            let effect = covenant::built_effect(&built, data);
            effect.measures
        });
        gains
            .fold(start, |measures, (measure, delta)| {
                measures.moved(measure, delta)
            })
            .held_within(&data.clamp)
    }

    /// `pack` without the cards already proved: a new question draws its leads from these.
    pub(crate) fn unproved_cards(&self, pack: &SlicePack) -> SlicePack {
        let mut unproved = pack.clone();
        unproved.cards.retain(|card| !self.cards.contains(&card.id));
        unproved
    }
}

impl CarriedUse {
    fn of(built: &BuiltUse) -> Self {
        Self {
            use_id: built.use_id.clone(),
            from: built.from,
        }
    }
}

/// The discoveries with a proof, but for those every home has from the start.
fn proved_findings(state: &HomeState, data: &HomeData) -> BTreeSet<String> {
    let held = starting_discoveries(data);
    let discoveries = state.ledger.discoveries.iter();
    discoveries
        .filter(|(id, now)| is_proved(**now) && held.get(*id) != Some(&DiscoveryState::Free))
        .map(|(id, _)| id.clone())
        .collect()
}

fn is_proved(state: DiscoveryState) -> bool {
    state == DiscoveryState::Free || state.is_proved_before_free()
}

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
use af_cards::pack::SlicePack;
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
    /// 3x speed, once a Say has unlocked it.
    pub fast_unlocked: bool,
    /// The discoveries proved so far; each is free in the new Month.
    pub findings: BTreeSet<String>,
    /// In build order.
    pub uses: Vec<CarriedUse>,
    /// The science cards proved so far, in the order they were.
    pub cards: Vec<String>,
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

/// Something carried over that this game's data or pack does not have, by its id.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum UnknownCarried {
    Finding(String),
    Use(String),
    Card(String),
    Mark(String),
    Event(String),
}

impl fmt::Display for UnknownCarried {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (kind, id) = match self {
            Self::Finding(id) => ("discovery", id),
            Self::Use(id) => ("use", id),
            Self::Card(id) => ("card", id),
            Self::Mark(id) => ("Mark", id),
            Self::Event(id) => ("event", id),
        };
        write!(
            f,
            "the last Month handed on {kind} {id}, which this game does not have"
        )
    }
}

impl std::error::Error for UnknownCarried {}

impl From<UnknownCarried> for HomeSetupError {
    fn from(unknown: UnknownCarried) -> Self {
        Self {
            message: unknown.to_string(),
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
            marks: ledger.marks.clone(),
            plots: vec![],
        })
    }

    /// Refuses the first id that `data` or `pack` does not have.
    pub(crate) fn check(
        &self,
        data: &HomeData,
        pack: Option<&SlicePack>,
    ) -> Result<(), UnknownCarried> {
        let mut findings = self.findings.iter();
        if let Some(id) = findings.find(|id| data.entry(id).is_none()) {
            return Err(UnknownCarried::Finding(id.clone()));
        }
        let mut uses = self.uses.iter().map(|built| &built.use_id);
        if let Some(id) = uses.find(|id| data.use_row(id).is_none()) {
            return Err(UnknownCarried::Use(id.clone()));
        }
        let is_in_the_pack = |id: &str| pack.is_some_and(|pack| pack.card(id).is_some());
        if let Some(id) = self.cards.iter().find(|id| !is_in_the_pack(id)) {
            return Err(UnknownCarried::Card(id.clone()));
        }
        let mut marks = self.marks.iter();
        if let Some(id) = marks.find(|id| !data.mark.slice_marks.contains(id)) {
            return Err(UnknownCarried::Mark(id.clone()));
        }
        let mut last_events = self.last_events.iter();
        if let Some(id) = last_events.find(|id| events::event(data, id).is_none()) {
            return Err(UnknownCarried::Event(id.clone()));
        }
        Ok(())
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

//! Where the player can do the next step, and the way there. The orders themselves stay with the
//! windows that open.

use af_home::{
    command::Prompt,
    ids::{BenchId, PlotId},
    next_step::{NextStep, OpenOrder},
    sim::HomeSim,
};
use bevy::{ecs::system::SystemParam, prelude::*};

use crate::{
    driver::LookAt,
    home::{
        bench::nets_are_fixed,
        cards::{OpenBenchPanel, OpenTenderCard},
        driver::HomeLook,
        hud::{HomeNotice, fly, show_in_notice},
        layout::Place,
        month_window::{MonthView, OpenTheMonth},
        on_foot::OnFoot,
        pick::HomeSelection,
        tree_wall::{TREE_WALL_WINDOW, TreeWallOpen},
        trial_card::ShowTheTrial,
        ui_toggle::{HoldsTheClock, OpenInFull},
    },
    widgets::Draggable,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum StepPlace {
    /// The cards that hold the clock. They open by themselves, but can be put away.
    CardsThatHoldTheClock,
    TenderCard,
    TrialCard,
    /// The hall of the question's Bench, which brings its leads back.
    Hall(BenchId),
    TreeWall,
    BenchPanel,
    /// The lamp of the covenant that is out, which brings the free use back.
    Lamp,
    Plot(PlotId),
    TheMonth,
}

pub(super) fn place_of(step: &NextStep, sim: &HomeSim) -> StepPlace {
    match step {
        NextStep::BeginNextMonth => StepPlace::CardsThatHoldTheClock,
        NextStep::Answer(card) | NextStep::LookAt { card, .. } => place_of_card(card, sim),
        NextStep::PutToWork { .. } => place_for_work(sim),
        NextStep::BuildUse { .. } => place_for_a_use(sim),
        NextStep::LetTimeRun { open, .. } => match open {
            Some(OpenOrder::PutToWork(_)) => place_for_work(sim),
            Some(OpenOrder::BuildUse { .. }) => place_for_a_use(sim),
            Some(OpenOrder::PlaceShelf { plot, .. }) => StepPlace::Plot(*plot),
            None => StepPlace::TheMonth,
        },
    }
}

fn place_of_card(card: &Prompt, sim: &HomeSim) -> StepPlace {
    match card {
        Prompt::Tender => StepPlace::TenderCard,
        Prompt::Trial { .. } => StepPlace::TrialCard,
        Prompt::Leads { project } => {
            let worked_in = sim.ledger().projects.get(project).and_then(|it| it.bench);
            StepPlace::Hall(worked_in.unwrap_or(BenchId(sim.data().jobs.research.bench)))
        }
        Prompt::StartCard
        | Prompt::Call
        | Prompt::AwaitResult
        | Prompt::Say
        | Prompt::Event { .. }
        | Prompt::QuietSay { .. }
        | Prompt::Echo
        | Prompt::FreeUse
        | Prompt::Close => StepPlace::CardsThatHoldTheClock,
    }
}

/// While the nets are fixed the other Bench takes a topic from the tree wall and nothing else.
fn place_for_work(sim: &HomeSim) -> StepPlace {
    if nets_are_fixed(sim) {
        StepPlace::TreeWall
    } else {
        StepPlace::BenchPanel
    }
}

/// At the close the closing card carries the uses.
fn place_for_a_use(sim: &HomeSim) -> StepPlace {
    if sim.blocked() {
        StepPlace::CardsThatHoldTheClock
    } else {
        StepPlace::Lamp
    }
}

/// Everything a way to a place needs.
#[derive(SystemParam)]
pub(super) struct Ways<'w, 's> {
    commands: Commands<'w, 's>,
    look: Res<'w, HomeLook>,
    clock_holders: Query<'w, 's, &'static Draggable, With<HoldsTheClock>>,
    tree_wall: ResMut<'w, TreeWallOpen>,
    month: ResMut<'w, MonthView>,
    selection: ResMut<'w, HomeSelection>,
    tenders: MessageWriter<'w, OpenTenderCard>,
    looks: MessageWriter<'w, LookAt>,
    walk: Option<Res<'w, OnFoot>>,
    notices: Query<'w, 's, &'static mut Text, With<HomeNotice>>,
}

impl Ways<'_, '_> {
    pub(super) fn go_to(&mut self, place: StepPlace) {
        info!("Home: the next step is at {place:?}");
        match place {
            StepPlace::CardsThatHoldTheClock => {
                for &window in &self.clock_holders {
                    self.commands.trigger(OpenInFull(window));
                }
            }
            StepPlace::TenderCard => {
                self.tenders.write(OpenTenderCard);
            }
            StepPlace::TrialCard => self.commands.trigger(ShowTheTrial),
            StepPlace::Hall(bench) => self.selection.select(Some(Place::BenchHall(bench))),
            StepPlace::TreeWall => {
                self.tree_wall.0 = true;
                self.commands.trigger(OpenInFull(TREE_WALL_WINDOW));
            }
            StepPlace::BenchPanel => self.commands.trigger(OpenBenchPanel),
            StepPlace::Lamp => self.show_from_above(Place::CovenantLamp),
            StepPlace::Plot(plot) => self.show_from_above(Place::Plot(plot)),
            StepPlace::TheMonth => self.commands.trigger(OpenTheMonth),
        }
    }

    /// The Month would lie over the place. On foot the view is the walker's own, and no flight
    /// moves it.
    fn show_from_above(&mut self, place: Place) {
        if self.walk.is_some() {
            let words = self.look.text.line("next.seen_from_above");
            show_in_notice(&mut self.notices, words);
        } else {
            self.month.set_if_neq(MonthView::default());
            fly(&self.look.table, place, &mut self.looks);
        }
    }
}

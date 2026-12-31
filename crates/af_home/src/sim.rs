use crate::{
    carried::CarriedOver,
    command::{HomeAction, HomeCommand, HomeEvent, HomeRefusal, Prompt, answers},
    covenant::{self, UseButton},
    data::{CalendarDate, HomeData},
    day_book::{Before, DayBook, DayBookMisfit, Moment},
    docket::{self, CovenantView, DocketDay},
    events,
    ids::BenchId,
    jobs::{self, JobChoice},
    ledger::{Bench, DiscoveryState, HomeState, Ledger},
    measures, question,
    save::{SAVE_FORMAT, SAVE_GAME, SaveFile},
    save_fit::{
        check_events_are_of_the_month, check_no_card_is_proved_again, check_state, fit_to_rules,
    },
    schedule::{EventDay, Schedule, days_to_keep},
    summary::{self, Aim, Summary},
    tender,
    time::{Day, DayPhase, HomeTick, day_of, phase_of, tick_of_day},
    trial, weighing,
};
use af_cards::{
    pack::{PackStamp, SlicePack},
    tree::{DiscoveryKind, TreeEntry},
};
use af_sim::hash::Fnv64;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    hash::{Hash, Hasher},
    num::NonZeroU16,
    sync::Arc,
};

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HomeSetup {
    pub age_seed: u64,
    pub fast_from_start: bool,
    /// What the Month before handed on; left out of the file when that is nothing, as it is in
    /// the files of builds from before there was a next Month.
    #[serde(default, skip_serializing_if = "CarriedOver::is_nothing")]
    pub carried: CarriedOver,
    /// The days this Month drew for its events as it began; `None`, and left out of the file, in a
    /// Month that the data writes out, as it is before the draw.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_days: Option<Vec<EventDay>>,
}

impl HomeSetup {
    /// A home that has played no Month yet.
    pub const fn first_month(age_seed: u64) -> Self {
        Self {
            age_seed,
            fast_from_start: false,
            carried: CarriedOver::NOTHING,
            event_days: None,
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct HomeSetupError {
    pub message: String,
}
impl std::fmt::Display for HomeSetupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for HomeSetupError {}

/// Refuses a save made with a pack of other content than the installed one (HA 3.16). No pack
/// on both sides is a match.
fn check_pack(
    saved: Option<&PackStamp>,
    installed: Option<&SlicePack>,
) -> Result<(), HomeSetupError> {
    let saved = saved.map(|stamp| stamp.content_hash.as_str());
    let installed = installed.map(|pack| pack.pack.content_hash.as_str());
    if saved == installed {
        return Ok(());
    }
    Err(HomeSetupError {
        message: format!(
            "save was made with pack {}, the installed pack is {}",
            saved.unwrap_or("none"),
            installed.unwrap_or("none")
        ),
    })
}

/// Every discovery of the tree as a first Month holds it: the held rows are free (V2 L1668).
pub(crate) fn starting_discoveries(data: &HomeData) -> BTreeMap<String, DiscoveryState> {
    let state_of = |entry: &TreeEntry| match entry.kind {
        DiscoveryKind::Held => DiscoveryState::Free,
        _ => DiscoveryState::Open,
    };
    data.tree
        .iter()
        .map(|entry| (entry.id.clone(), state_of(entry)))
        .collect()
}

pub struct HomeSim {
    data: Arc<HomeData>,
    setup: HomeSetup,
    state: HomeState,
    events: Vec<HomeEvent>,
    pack: Option<SlicePack>,
    /// The cards of `pack` that no earlier Month has proved: a question is asked of these.
    unproved_cards: Option<SlicePack>,
    schedule: Schedule,
    /// Written here at each moment and read by no rule.
    day_book: DayBook,
    refused_day_book: Option<DayBookMisfit>,
}
impl HomeSim {
    /// The Month of `setup` at its first dawn. Draws the days of its events where `setup` holds none
    /// and the data writes none, and keeps them in the setup it saves.
    pub fn new(
        data: HomeData,
        setup: &HomeSetup,
        pack: Option<SlicePack>,
    ) -> Result<Self, HomeSetupError> {
        let carried = &setup.carried;
        carried.check(&data, pack.as_ref())?;
        let setup = HomeSetup {
            event_days: days_to_keep(setup, &data)?,
            ..setup.clone()
        };
        let schedule = Schedule::of_month(&setup, &data)?;
        let measures = carried.start_measures(&data);
        let ledger = Ledger {
            day: 1,
            fast_unlocked: setup.fast_from_start || carried.fast_unlocked,
            prompts: vec![],
            aether: af_sim::fixed::aether(data.start.aether.into()),
            discoveries: carried.discoveries(&data),
            benches: [0, 1].map(|id| Bench {
                id: BenchId(id),
                project: None,
                away: None,
            }),
            projects: Default::default(),
            next_project: 1,
            shelves: vec![],
            readied: Default::default(),
            nets_rounds: 0,
            measures,
            start_measures: measures,
            trust: data.start.trust(),
            causes: vec![],
            tenders: vec![],
            weighing: None,
            weighing_starts: 0,
            covenant: None,
            built: carried.built_uses(),
            marks: carried.marks.clone(),
            echo: Default::default(),
            dissents: Default::default(),
            notes: Default::default(),
            tally_line: None,
            closed: false,
            age_seed: setup.age_seed,
            pack: pack.as_ref().map(SlicePack::stamp),
            question: None,
            draws: carried.draws.clone(),
            cards_met: Default::default(),
            pending: vec![],
            events_done: vec![],
            quiet_says: vec![],
            trial_manners: Default::default(),
        };
        let state = HomeState { tick: 0, ledger };
        Ok(Self::standing_at(data, setup, state, pack, schedule))
    }

    /// A sim resuming at the saved tick with no events; the app keeps the clock paused (H8).
    /// Refuses a save of another format, game or pack (H48), one whose clock stands beyond the
    /// Month, that names what does not exist, that holds a use or a card twice or whose events do
    /// not fit their days, and one made under other rules that the loaded rules do not fit (HA 3.16).
    /// It draws nothing, so it does not ask whether the loaded rules could draw the Month's events.
    /// A day book that does not fit refuses no save: another begins today, and `refused_day_book`
    /// says why.
    pub fn from_save(
        data: HomeData,
        save: SaveFile,
        pack: Option<SlicePack>,
    ) -> Result<Self, HomeSetupError> {
        let refused = |message| HomeSetupError { message };
        save.check_loadable().map_err(refused)?;
        check_pack(save.state.ledger.pack.as_ref(), pack.as_ref())?;
        save.setup.carried.check(&data, pack.as_ref())?;
        let schedule = Schedule::of_month(&save.setup, &data)?;
        check_state(&save.state, &data).map_err(refused)?;
        check_no_card_is_proved_again(&save.state.ledger, &save.setup.carried).map_err(refused)?;
        check_events_are_of_the_month(&save.state.ledger, &schedule).map_err(refused)?;
        let refused_day_book = save.day_book_misfit(&data);
        let state = if save.made_with_other_rules(&data) {
            fit_to_rules(save.state, &data).map_err(refused)?
        } else {
            save.state
        };
        let mut day_book = match &refused_day_book {
            Some(_) => DayBook::default(),
            None => save.day_book,
        };
        day_book.turn_to_today(&state.ledger, &data);
        Ok(Self {
            day_book,
            refused_day_book,
            ..Self::standing_at(data, save.setup, state, pack, schedule)
        })
    }

    /// The save file of this home as it stands now (HA 3.16).
    pub fn save(&self) -> SaveFile {
        SaveFile {
            format: SAVE_FORMAT,
            game: SAVE_GAME.into(),
            data_hash: self.data.hash(),
            setup: self.setup.clone(),
            state: self.state.clone(),
            day_book: self.day_book.clone(),
        }
    }

    /// A sim standing at `state` on `pack`, with no events yet and an empty day book. `schedule` is
    /// `setup`'s own.
    fn standing_at(
        data: HomeData,
        setup: HomeSetup,
        state: HomeState,
        pack: Option<SlicePack>,
        schedule: Schedule,
    ) -> Self {
        let unproved_cards = pack.as_ref().map(|pack| setup.carried.unproved_cards(pack));
        Self {
            data: Arc::new(data),
            setup,
            state,
            events: vec![],
            pack,
            unproved_cards,
            schedule,
            day_book: DayBook::default(),
            refused_day_book: None,
        }
    }

    /// A sim standing at `state` on `pack`, with no events yet.
    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn from_state(
        data: HomeData,
        setup: HomeSetup,
        state: HomeState,
        pack: Option<SlicePack>,
    ) -> Self {
        let schedule = Schedule::of_month(&setup, &data).expect("a setup whose Month has days");
        Self::standing_at(data, setup, state, pack, schedule)
    }

    /// What this Month hands on to the next; `None` until "Close the Month" is pressed (H8).
    pub fn carried_over(&self) -> Option<CarriedOver> {
        CarriedOver::from_closed(&self.state, &self.setup, &self.data)
    }

    pub fn step(&mut self, commands: &[HomeCommand]) {
        self.apply_held(commands);
        if self.clock_stopped() {
            return;
        }
        let (before, told) = (Before::of(self.ledger()), self.events.len());
        self.run_one_tick();
        self.write_down(before, None, told);
    }

    fn run_one_tick(&mut self) {
        if tick_of_day(self.tick()) == 0 {
            self.begin_day();
        }
        if tick_of_day(self.tick()) == crate::time::DUSK_TICK {
            crate::purse::bank_at_dusk(&mut self.state, &self.data, &mut self.events);
            jobs::credit_at_dusk(
                &mut self.state,
                &self.data,
                &mut self.events,
                self.unproved_cards.as_ref(),
            );
            jobs::complete_at_dusk(&mut self.state, &self.data, &mut self.events);
        }
        self.state.tick += 1;
    }

    /// Clears the previous events and applies commands stamped with the current
    /// tick without advancing the clock or running dawn and dusk rules.
    pub fn apply_held(&mut self, commands: &[HomeCommand]) {
        self.events.clear();
        // A closed Month takes no command and never moves again (HA 3.15 step 1).
        if self.ledger().closed {
            return;
        }
        weighing::open_gate(&mut self.state, &mut self.events);
        self.apply_commands(commands);
    }

    /// A blocking prompt holds the clock; a closed Month stops it for good (HA 3.15 steps 1, 3).
    fn clock_stopped(&self) -> bool {
        self.ledger().closed || self.blocked()
    }

    fn apply_commands(&mut self, commands: &[HomeCommand]) {
        for command in commands {
            if command.tick != self.tick() {
                continue;
            }
            let (before, told) = (Before::of(self.ledger()), self.events.len());
            match self.apply(&command.action) {
                Ok(()) => self.write_down(before, Some(&command.action), told),
                Err(reason) => self.events.push(HomeEvent::Refused { reason }),
            }
        }
    }

    /// Writes into the day book what the moment since `before` did: an accepted `command`, or a
    /// tick of the clock. The moment raised the events after the first `told`.
    fn write_down(&mut self, before: Before, command: Option<&HomeAction>, told: usize) {
        self.day_book.record(&Moment {
            before,
            command,
            events: &self.events[told..],
            after: &self.state.ledger,
            data: &self.data,
        });
    }

    fn apply(&mut self, action: &HomeAction) -> Result<(), HomeRefusal> {
        self.check(action)?;
        match action {
            HomeAction::PlaceShelf { plot } => {
                crate::shelf::place(&mut self.state, &self.data, &mut self.events, *plot)?
            }
            HomeAction::Stop { bench } => jobs::stop(&mut self.state, &mut self.events, *bench),
            HomeAction::Dismiss(prompt) => self.state.ledger.prompts.retain(|p| p != prompt),
            HomeAction::Assign { bench, job } => jobs::assign(
                &mut self.state,
                &self.data,
                &mut self.events,
                *bench,
                job.clone(),
            )?,
            HomeAction::FileTender { area } => {
                tender::file(&mut self.state, &self.data, &mut self.events, *area)?
            }
            HomeAction::GoToWeighing => weighing::go_to(&mut self.state, &mut self.events),
            HomeAction::StartWeighing => weighing::count_start(&mut self.state),
            HomeAction::RecordWeighing(report) => weighing::record(
                &mut self.state,
                &self.data,
                &mut self.events,
                report.clone(),
            )?,
            HomeAction::BuildUse { use_id } => {
                covenant::build_use(&mut self.state, &self.data, &mut self.events, use_id)?
            }
            HomeAction::CloseMonth => covenant::close_month(&mut self.state, &mut self.events),
            HomeAction::PickLead { card } => {
                question::pick(&mut self.state, &mut self.events, card)?
            }
            HomeAction::AnswerEvent {
                id,
                choice,
                bench,
                project,
            } => events::answer(
                &mut self.state,
                &self.data,
                &mut self.events,
                id,
                choice,
                *bench,
                *project,
            )?,
            HomeAction::NameQuietArea { area } => {
                covenant::name_quiet_area(&mut self.state, &self.data, &mut self.events, *area)?
            }
            HomeAction::ChooseTrial { discovery, manner } => {
                trial::choose(&mut self.state, &mut self.events, discovery, *manner)?
            }
        }
        Ok(())
    }
    fn begin_day(&mut self) {
        let day = self.day();
        self.state.ledger.day = day;
        self.events.push(HomeEvent::DayBegan { day });
        if day == 1 {
            self.state.ledger.prompts.push(Prompt::StartCard);
            self.events.push(HomeEvent::PromptOpened(Prompt::StartCard));
        }
        // Dawn item 2 (HA 3.15): the events go before the Echo, which comes last.
        events::pending_at_dawn(&mut self.state, &self.data, &mut self.events);
        events::benches_back_at_dawn(&mut self.state, &mut self.events);
        events::open_at_dawn(
            &mut self.state,
            &self.data,
            &mut self.events,
            &self.schedule,
        );
        covenant::echo_at_dawn(&mut self.state, &self.data, &mut self.events);
        jobs::fixed_jobs_at_dawn(&mut self.state, &self.data, &mut self.events);
        question::default_pick_at_dawn(&mut self.state, &mut self.events);
        trial::close_all_unanswered(&mut self.state, &mut self.events);
        jobs::trial_check_at_dawn(
            &mut self.state,
            &self.data,
            &mut self.events,
            self.unproved_cards.as_ref(),
        );
        crate::shelf::appear_at_dawn(&mut self.state, &self.data, &mut self.events);
        tender::keepers_at_dawn(&mut self.state, &self.data, &mut self.events);
        tender::rival_at_dawn(&mut self.state, &self.data, &mut self.events);
        weighing::call_at_dawn(&mut self.state, &mut self.events);
        covenant::say_at_dawn(&mut self.state, &self.data, &mut self.events);
        covenant::burn_at_dawn(&mut self.state, &self.data, &mut self.events);
        covenant::open_quiet_say_at_dawn(&mut self.state, &self.data, &mut self.events);
        covenant::close_at_dawn(&mut self.state, &self.data, &mut self.events);
    }
    pub fn offers(&self, bench: BenchId) -> Vec<JobChoice> {
        jobs::offers(&self.state, &self.data, self.unproved_cards.as_ref(), bench)
    }
    /// The Aether that `Assign` takes from the purse for `choice` now, every discount off; 0 for
    /// a job that is free or paid for already. The one price a screen shows.
    pub fn price(&self, choice: &JobChoice) -> af_sim::fixed::Aether60 {
        jobs::price(&self.state, &self.data, choice)
    }
    /// What research of `discovery` costs today, every discount off, started or not.
    pub fn research_price(&self, discovery: &str) -> af_sim::fixed::Aether60 {
        jobs::research_price(&self.state, &self.data, discovery)
    }
    pub fn check(&self, action: &HomeAction) -> Result<(), HomeRefusal> {
        if self.ledger().closed {
            return Err(HomeRefusal::MonthClosed);
        }
        match action {
            // A button build answers the free-use prompt yet keeps its own refusals (HA 3.9).
            HomeAction::BuildUse { use_id } => {
                self.check_not_held(action)?;
                covenant::check_build_use(&self.state, &self.data, use_id)
            }
            HomeAction::CloseMonth => covenant::check_close(&self.state),
            // The leads card takes one pick, and is put away only after it (HA 3.11).
            HomeAction::PickLead { card } => {
                self.check_not_held(action)?;
                question::check_pick(&self.state, card)
            }
            HomeAction::Dismiss(Prompt::Leads { project }) => {
                self.check_not_held(action)?;
                question::check_dismiss_leads(&self.state, *project)
            }
            // An answer to the open card keeps its own refusals (HA 3.10).
            HomeAction::AnswerEvent {
                id,
                choice,
                bench,
                project,
            } => {
                self.check_not_held(action)?;
                events::check_answer(&self.state, &self.data, id, choice, *bench, *project)
            }
            // An area the finding has no use for is refused on the open card too.
            HomeAction::NameQuietArea { area } => {
                self.check_not_held(action)?;
                covenant::check_quiet_say(&self.state, &self.data, *area)
            }
            HomeAction::ChooseTrial { discovery, .. } => {
                self.check_not_held(action)?;
                trial::check_choice(&self.state, discovery)
            }
            _ if self.answers_an_open_prompt(action) => Ok(()),
            _ if self.blocked() => Err(HomeRefusal::Blocked),
            HomeAction::PlaceShelf { plot } => {
                crate::shelf::check_place(&self.state, &self.data, *plot)
            }
            HomeAction::Stop { bench } => jobs::check_stop(&self.state, &self.data, *bench),
            HomeAction::Assign { bench, job } => jobs::check_assign(
                &self.state,
                &self.data,
                self.unproved_cards.as_ref(),
                *bench,
                job,
            ),
            HomeAction::FileTender { area } => tender::check_file(&self.state, &self.data, *area),
            HomeAction::Dismiss(_) => Err(HomeRefusal::NotOffered),
            HomeAction::GoToWeighing => Err(HomeRefusal::NotCalled),
            HomeAction::RecordWeighing(_) | HomeAction::StartWeighing => Err(HomeRefusal::NoGate),
        }
    }
    fn answers_an_open_prompt(&self, action: &HomeAction) -> bool {
        self.ledger().prompts.iter().any(|p| answers(action, p))
    }
    /// While a blocking prompt holds the clock, only an action that answers an open prompt passes.
    fn check_not_held(&self, action: &HomeAction) -> Result<(), HomeRefusal> {
        if self.blocked() && !self.answers_an_open_prompt(action) {
            return Err(HomeRefusal::Blocked);
        }
        Ok(())
    }
    /// The free-use buttons; empty until the lamp is out (HA 3.9).
    pub fn buttons(&self) -> Vec<UseButton> {
        covenant::buttons(&self.state, &self.data)
    }

    /// The Month's summary; `None` until "Close the Month" is pressed (HA 3.12).
    pub fn summary(&self) -> Option<Summary> {
        summary::summary(&self.state, &self.setup, &self.data)
    }
    /// The whole Aether the purse Aim asks for now (HA 3.12).
    pub fn purse_target(&self) -> i64 {
        summary::purse_target(&self.data)
    }
    /// What each Aim asks for now, in the order the cards show them (HA 3.12).
    pub fn aim_targets(&self) -> Vec<(Aim, i64)> {
        summary::aim_targets(&self.data)
    }
    /// Whether Season Tables shortens the jobs started now (HA 3.9).
    pub fn tables_in_effect(&self) -> bool {
        covenant::tables_in_effect(&self.state, &self.data)
    }
    /// The last day a question can be asked and still be answered inside the Month (HA 3.11).
    pub fn last_day_to_ask(&self) -> Day {
        question::last_day_to_ask(&self.data, self.tables_in_effect())
    }

    pub fn income_per_day(&self) -> af_sim::fixed::Aether60 {
        crate::purse::income_per_day(&self.state, &self.data)
    }
    /// The window boxes lit at night, out of `lit_boxes.boxes`; Hearth sets them (V2 L1415).
    pub fn lit_boxes(&self) -> u8 {
        measures::lit_boxes(self.ledger().measures.hearth, &self.data.lit_boxes)
    }
    /// Projects the month's Docket from the current simulation state.
    pub fn docket(&self) -> Vec<DocketDay> {
        docket::docket(&self.state, &self.data)
    }
    /// The covenant the stack and lamp draw; `None` until the Say lights the lamp.
    pub fn covenant_view(&self) -> Option<CovenantView> {
        docket::covenant_view(&self.state, &self.data)
    }
    #[cfg(test)]
    pub(crate) fn state_mut(&mut self) -> &mut HomeState {
        &mut self.state
    }
    /// Opens the card of event `id` now; `events()` then holds only what that raised.
    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn open_event(&mut self, id: &str) {
        self.events.clear();
        events::open(&mut self.state, &self.data, &mut self.events, id);
    }
    pub fn tick(&self) -> HomeTick {
        self.state.tick
    }
    pub fn day(&self) -> Day {
        day_of(self.tick())
    }
    pub fn phase(&self) -> DayPhase {
        phase_of(self.tick())
    }
    pub fn ledger(&self) -> &Ledger {
        &self.state.ledger
    }
    pub fn data(&self) -> &HomeData {
        &self.data
    }
    /// The same rules, for one who needs them longer than this home lasts.
    pub fn shared_data(&self) -> Arc<HomeData> {
        self.data.clone()
    }
    /// The card pack this home runs on; `None` when it was started without one.
    pub fn pack(&self) -> Option<&SlicePack> {
        self.pack.as_ref()
    }
    /// The cards of the pack that no earlier Month has proved, from which a question draws.
    pub fn unproved_cards(&self) -> Option<&SlicePack> {
        self.unproved_cards.as_ref()
    }
    /// What this Month has seen, a page a day.
    pub fn day_book(&self) -> &DayBook {
        &self.day_book
    }
    /// Why the day book of the save this home was loaded from was left behind, if it was.
    pub fn refused_day_book(&self) -> Option<&DayBookMisfit> {
        self.refused_day_book.as_ref()
    }
    pub fn setup(&self) -> &HomeSetup {
        &self.setup
    }
    /// The days this Month has its events on.
    pub fn schedule(&self) -> &Schedule {
        &self.schedule
    }
    /// The number of this Month, counted from the first one played.
    pub fn month(&self) -> NonZeroU16 {
        self.setup.carried.month
    }
    pub fn date_of(&self, day: Day) -> CalendarDate {
        self.data.date_of(self.month(), day)
    }
    pub fn events(&self) -> &[HomeEvent] {
        &self.events
    }
    pub fn blocked(&self) -> bool {
        self.ledger().prompts.iter().any(Prompt::blocks)
    }
    pub fn fast_allowed(&self) -> bool {
        self.ledger().fast_unlocked
    }
    pub fn state_hash(&self) -> u64 {
        let mut hash = Fnv64::default();
        self.state.hash(&mut hash);
        hash.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ids::{PlotId, ProjectId},
        measures::{Cause, CauseLine},
        testkit::{self, dismiss_start_card, quiet_answer, run_to_tick},
        time::DUSK_TICK,
    };
    use HomeEvent::*;
    use Prompt::*;
    use af_cards::use_row::Measure;
    use af_sim::fixed::aether;
    fn home(fast_from_start: bool) -> HomeSim {
        HomeSim::new(
            HomeData::builtin().unwrap(),
            &HomeSetup {
                fast_from_start,
                ..HomeSetup::first_month(1)
            },
            None,
        )
        .unwrap()
    }
    fn dismiss(tick: HomeTick, prompt: Prompt) -> HomeCommand {
        HomeCommand {
            tick,
            action: HomeAction::Dismiss(prompt),
        }
    }
    /// Steps `steps` times, dismissing the Start card and answering each event card quietly.
    fn run(sim: &mut HomeSim, steps: u32) -> Vec<(HomeTick, HomeEvent)> {
        let mut events = vec![];
        for _ in 0..steps {
            let tick = sim.tick();
            let command = if tick == 1 {
                Some(dismiss(1, StartCard))
            } else {
                quiet_answer(sim).map(|action| HomeCommand { tick, action })
            };
            sim.step(command.as_slice());
            events.extend(sim.events().iter().cloned().map(|e| (tick, e)));
        }
        events
    }
    #[test]
    fn a_new_home_starts_at_tick_0_on_day_1_at_dawn() {
        let sim = home(false);
        assert_eq!(
            (sim.tick(), sim.day(), sim.phase(), sim.ledger().day),
            (0, 1, DayPhase::Dawn, 1)
        );
        assert!(sim.ledger().prompts.is_empty());
        assert!(!sim.blocked());
    }
    #[test]
    fn a_new_home_starts_at_hearth_55_guard_60_accord_50_and_trust_50() {
        let sim = testkit::home();
        let l = sim.ledger();
        assert_eq!(
            (l.measures.hearth, l.measures.guard, l.measures.accord),
            (55, 60, 50)
        );
        assert_eq!(l.start_measures, l.measures);
        assert_eq!((l.trust.tidewardens, l.trust.ironcrown), (50, 50));
        assert!(l.causes.is_empty());
    }
    #[test]
    fn the_lit_boxes_follow_the_homes_hearth() {
        let mut sim = testkit::home();
        assert_eq!((sim.ledger().measures.hearth, sim.lit_boxes()), (55, 28));
        let mut measures = sim.ledger().measures;
        measures.hearth = 100;
        testkit::set_measures(&mut sim, measures);
        assert_eq!(sim.lit_boxes(), 37);
    }
    /// `HomeData::hash` of the rules before they had `lit_boxes`, as every save of then holds it.
    const DATA_HASH_BEFORE_LIT_BOXES: u64 = 0xb4e9_87f3_0d59_964c;
    #[test]
    fn a_save_from_before_the_lit_boxes_loads_and_lights_by_the_loaded_rules() {
        let saved = testkit::home();
        let mut save = saved.save();
        save.data_hash = DATA_HASH_BEFORE_LIT_BOXES;
        let shipped = HomeData::builtin().unwrap();
        let mut brighter = shipped.clone();
        brighter.lit_boxes.high_lit = 40;
        for (rules, lit) in [(shipped, 28), (brighter, 30)] {
            assert!(save.made_with_other_rules(&rules));
            let loaded = HomeSim::from_save(rules, save.clone(), None).unwrap();
            assert_eq!(loaded.state_hash(), saved.state_hash());
            assert_eq!(loaded.lit_boxes(), lit);
        }
    }
    fn a_cause_line() -> CauseLine {
        CauseLine {
            day: 1,
            measure: Measure::Hearth,
            delta: 1,
            cause: Cause::Echo,
        }
    }
    fn state_hash_after(edit: impl FnOnce(&mut Ledger)) -> u64 {
        let mut sim = home(false);
        edit(&mut sim.state_mut().ledger);
        sim.state_hash()
    }
    #[test]
    fn every_m11_ledger_field_is_in_the_state_hash() {
        let unchanged = state_hash_after(|_| {});
        let changed = [
            state_hash_after(|l| l.measures.hearth += 1),
            state_hash_after(|l| l.start_measures.guard += 1),
            state_hash_after(|l| l.trust.ironcrown += 1),
            state_hash_after(|l| l.causes.push(a_cause_line())),
        ];
        for hash in changed {
            assert_ne!(hash, unchanged);
        }
    }
    #[test]
    fn the_start_card_opens_on_day_1_and_holds_the_clock_until_dismissed() {
        let mut sim = home(false);
        sim.step(&[]);
        assert_eq!(sim.events(), [DayBegan { day: 1 }, PromptOpened(StartCard)]);
        assert_eq!(sim.ledger().prompts, [StartCard]);
        assert!(sim.blocked());
        for _ in 0..10 {
            sim.step(&[]);
            assert_eq!(sim.tick(), 1);
            assert!(sim.events().is_empty());
        }
        sim.step(&[dismiss(1, Say)]);
        assert_eq!(
            sim.events(),
            [Refused {
                reason: HomeRefusal::Blocked
            }]
        );
        assert_eq!(sim.tick(), 1);
        sim.step(&[dismiss(1, StartCard)]);
        assert!(sim.events().is_empty());
        assert!(sim.ledger().prompts.is_empty());
        assert_eq!(sim.tick(), 2);
    }
    #[test]
    fn dismissing_the_start_card_at_tick_0_is_refused() {
        let mut sim = home(false);
        sim.step(&[dismiss(0, StartCard)]);
        assert_eq!(
            sim.events(),
            [
                Refused {
                    reason: HomeRefusal::NotOffered
                },
                DayBegan { day: 1 },
                PromptOpened(StartCard)
            ]
        );
        assert!(sim.blocked());
        assert_eq!(sim.tick(), 1);
    }
    #[test]
    fn commands_apply_only_at_their_tick_and_in_order() {
        let mut sim = home(false);
        sim.step(&[]);
        sim.step(&[
            dismiss(2, StartCard),
            dismiss(1, Say),
            dismiss(1, StartCard),
            dismiss(1, Say),
        ]);
        assert_eq!(
            sim.events(),
            [
                Refused {
                    reason: HomeRefusal::Blocked
                },
                Refused {
                    reason: HomeRefusal::NotOffered
                }
            ]
        );
        assert_eq!(sim.tick(), 2);
    }

    #[test]
    fn apply_held_then_an_empty_step_equals_one_step_with_the_commands() {
        let mut held = home(false);
        let mut direct = home(false);
        dismiss_start_card(&mut held);
        dismiss_start_card(&mut direct);
        let plot = PlotId(0);
        let commands = [HomeCommand {
            tick: 2,
            action: HomeAction::PlaceShelf { plot },
        }];

        held.apply_held(&commands);
        assert_eq!(held.tick(), 2);
        assert_eq!(held.events(), [ShelfPlaced { plot }]);
        assert_eq!(held.ledger().aether, aether(310));

        held.step(&[]);
        direct.step(&commands);
        assert!(held.events().is_empty());
        assert_eq!(held.tick(), 3);
        assert_eq!(held.state_hash(), direct.state_hash());
        run_to_tick(&mut held, 603);
        run_to_tick(&mut direct, 603);
        assert_eq!(held.state_hash(), direct.state_hash());
    }

    #[test]
    fn apply_held_answers_a_blocking_prompt_without_moving_the_clock() {
        let mut sim = home(false);
        let initial_hash = sim.state_hash();
        sim.apply_held(&[]);
        assert_eq!(sim.tick(), 0);
        assert_eq!(sim.state_hash(), initial_hash);
        assert!(sim.events().is_empty());

        sim.step(&[]);
        assert!(sim.blocked());
        sim.apply_held(&[dismiss(1, StartCard)]);
        assert_eq!(sim.tick(), 1);
        assert!(sim.ledger().prompts.is_empty());
        assert!(!sim.blocked());
        assert!(sim.events().is_empty());
    }

    #[test]
    fn apply_held_batches_at_dusk_clear_events_and_replay_in_order() {
        let mut held = home(false);
        let mut direct = home(false);
        for sim in [&mut held, &mut direct] {
            dismiss_start_card(sim);
            run_to_tick(sim, DUSK_TICK);
        }
        let [first, second] = [PlotId(0), PlotId(1)];
        let place = |tick, plot| HomeCommand {
            tick,
            action: HomeAction::PlaceShelf { plot },
        };
        let commands = [
            place(DUSK_TICK - 1, second),
            place(DUSK_TICK, first),
            place(DUSK_TICK, first),
            place(DUSK_TICK + 1, second),
            place(DUSK_TICK, second),
        ];

        held.apply_held(&commands[..2]);
        assert_eq!(held.tick(), DUSK_TICK);
        assert_eq!(held.events(), [ShelfPlaced { plot: first }]);
        held.apply_held(&commands[2..]);
        assert_eq!(held.tick(), DUSK_TICK);
        assert_eq!(
            held.events(),
            [
                Refused {
                    reason: HomeRefusal::PlotTaken,
                },
                ShelfPlaced { plot: second },
            ]
        );
        assert_eq!(held.ledger().aether, aether(220));

        let held_hash = held.state_hash();
        held.apply_held(&[]);
        assert!(held.events().is_empty());
        assert_eq!(held.state_hash(), held_hash);

        held.step(&[]);
        direct.step(&commands);
        assert_eq!(held.tick(), DUSK_TICK + 1);
        assert_eq!(held.ledger().aether, aether(235));
        assert_eq!(held.state_hash(), direct.state_hash());
    }

    #[test]
    fn apply_held_refuses_actions_while_the_close_prompt_blocks() {
        let mut held = home(false);
        let mut direct = home(false);
        for sim in [&mut held, &mut direct] {
            dismiss_start_card(sim);
            sim.state_mut().ledger.prompts.push(Close);
        }
        let hash = held.state_hash();
        let commands = [HomeCommand {
            tick: held.tick(),
            action: HomeAction::PlaceShelf { plot: PlotId(0) },
        }];

        held.apply_held(&commands);
        assert_eq!(
            held.events(),
            [Refused {
                reason: HomeRefusal::Blocked,
            }]
        );
        assert_eq!(held.tick(), 2);
        assert_eq!(held.state_hash(), hash);

        direct.step(&commands);
        assert_eq!(held.events(), direct.events());
        held.step(&[]);
        assert!(held.events().is_empty());
        assert_eq!(held.state_hash(), direct.state_hash());
    }

    #[test]
    fn the_clock_raises_day_began_at_each_dawn() {
        assert_eq!(
            run(&mut home(false), 720),
            [
                (0, DayBegan { day: 1 }),
                (0, PromptOpened(StartCard)),
                (
                    180,
                    HomeEvent::Dusk {
                        banked: af_sim::fixed::aether(15)
                    }
                ),
                (
                    180,
                    HomeEvent::BenchDay {
                        bench: BenchId(1),
                        project: ProjectId(1)
                    }
                ),
                (240, DayBegan { day: 2 }),
                (
                    420,
                    HomeEvent::Dusk {
                        banked: af_sim::fixed::aether(15)
                    }
                ),
                (
                    420,
                    HomeEvent::BenchDay {
                        bench: BenchId(1),
                        project: ProjectId(1)
                    }
                ),
                (480, DayBegan { day: 3 }),
                (
                    660,
                    HomeEvent::Dusk {
                        banked: af_sim::fixed::aether(15)
                    }
                ),
                (
                    660,
                    HomeEvent::BenchDay {
                        bench: BenchId(1),
                        project: ProjectId(1)
                    }
                )
            ]
        );
    }
    #[test]
    fn the_date_turns_at_tick_240() {
        let mut sim = home(false);
        run(&mut sim, 240);
        assert_eq!(
            (sim.tick(), sim.day(), sim.phase(), sim.ledger().day),
            (240, 2, DayPhase::Dawn, 1)
        );
        sim.step(&[]);
        assert_eq!(sim.ledger().day, 2);
    }
    #[test]
    fn dismissing_a_prompt_that_is_not_open_is_refused_and_changes_nothing() {
        let mut a = home(false);
        let mut b = home(false);
        run(&mut a, 100);
        run(&mut b, 37);
        b.step(&[dismiss(37, Say)]);
        assert_eq!(
            b.events(),
            [Refused {
                reason: HomeRefusal::NotOffered
            }]
        );
        run(&mut b, 62);
        assert_eq!(a.state_hash(), b.state_hash());
    }
    #[test]
    fn home_debug_unlocks_3x_from_day_1() {
        assert!(home(true).fast_allowed());
        assert!(!home(false).fast_allowed());
    }
    #[test]
    fn two_homes_stepped_alike_hash_alike_and_the_setup_changes_the_hash() {
        let [a, b, c] = [false, false, true].map(|fast| {
            let mut sim = home(fast);
            run(&mut sim, 500);
            sim.state_hash()
        });
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
    fn prompts() -> [Prompt; 11] {
        [
            StartCard,
            Tender,
            Call,
            AwaitResult,
            Say,
            Event { id: "test".into() },
            Leads {
                project: ProjectId(1),
            },
            Echo,
            FreeUse,
            Close,
            QuietSay {
                discovery: "test".into(),
            },
        ]
    }
    #[test]
    fn exactly_seven_prompts_block() {
        assert_eq!(
            prompts()
                .into_iter()
                .filter(Prompt::blocks)
                .collect::<Vec<_>>(),
            [
                StartCard,
                Call,
                AwaitResult,
                Say,
                Event { id: "test".into() },
                Close,
                QuietSay {
                    discovery: "test".into()
                }
            ]
        );
    }
    #[test]
    fn dismiss_answers_only_the_four_dismissable_prompts() {
        assert_eq!(
            prompts()
                .into_iter()
                .filter(|p| answers(&HomeAction::Dismiss(p.clone()), p))
                .collect::<Vec<_>>(),
            [
                StartCard,
                Say,
                Leads {
                    project: ProjectId(1)
                },
                Echo
            ]
        );
        assert!(!answers(&HomeAction::Dismiss(Say), &StartCard));
    }
    #[test]
    fn a_whole_month_steps_without_a_panic() {
        let mut sim = home(false);
        let events = run(&mut sim, 10800);
        assert_eq!(sim.day(), 46);
        assert_eq!(
            events
                .iter()
                .filter(|(_, e)| matches!(e, DayBegan { .. }))
                .count(),
            45
        );
    }
}

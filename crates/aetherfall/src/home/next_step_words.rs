//! The words of the hint line: what to do next, and why or at what cost. It says what
//! [`NextStep`] says and no more, in two lines at most, so that The Month below stays in its place.

use af_cards::use_row::Measure;
use af_home::{
    command::Prompt,
    ids::PlotId,
    jobs::JobChoice,
    next_step::{
        HarmedAim, NextStep, OpenOrder, PurseAim, ShortAim, Work, WorkEnd, WorkReason, WorkStart,
    },
    sim::HomeSim,
    summary::Aim,
    time::{Day, tick_of_day},
};
use af_sim::fixed::{Aether60, aether};

use super::{
    hud_format::whole_aether,
    month_words::plot_name,
    text::{
        HomeText, bench_title, discovery_name, event_title, measure_word, offered_job_words,
        use_object_name,
    },
};

/// "Put Bench 1 to work: Storm Salt, 200 Aether." and "An idle Bench earns nothing."
#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct HintWords {
    pub(super) what: String,
    pub(super) why: String,
}

pub(super) fn hint_words(step: &NextStep, sim: &HomeSim, t: &HomeText) -> HintWords {
    Words { sim, t }.of_step(step)
}

struct Words<'a> {
    sim: &'a HomeSim,
    t: &'a HomeText,
}

impl Words<'_> {
    fn of_step(&self, step: &NextStep) -> HintWords {
        match step {
            NextStep::BeginNextMonth => HintWords {
                what: self.line("next.begin_month"),
                why: self.line("next.why.month_closed"),
            },
            NextStep::Answer(card) => HintWords {
                what: self.card(card),
                why: self.line("next.why.clock_waits"),
            },
            NextStep::LookAt { card, settled_on } => HintWords {
                what: self.card(card),
                why: self.settled(*settled_on),
            },
            NextStep::PutToWork { work, reason } => HintWords {
                what: self.work(work),
                why: self
                    .purse_aim(work.purse_aim)
                    .unwrap_or_else(|| self.reason(reason)),
            },
            NextStep::BuildUse {
                use_id,
                price,
                reason,
                harms,
            } => HintWords {
                what: self.build(use_id, *price),
                why: joined([Some(self.short_aim(reason)), self.harms(harms)]).unwrap_or_default(),
            },
            NextStep::LetTimeRun { until, open } => HintWords {
                what: self.time(*until),
                why: match open {
                    Some(order) => self.other_order(order),
                    None => self.line("next.why.nothing_open"),
                },
            },
        }
    }

    fn line(&self, key: &str) -> String {
        self.t.line(key).to_owned()
    }

    fn card(&self, card: &Prompt) -> String {
        let topic = |key: &str, discovery: &str| {
            let name = discovery_name(discovery, self.sim.data());
            self.t.line(key).replace("{topic}", name)
        };
        match card {
            Prompt::StartCard => self.line("next.card.start_card"),
            Prompt::Tender => self.line("next.card.tender"),
            Prompt::Call => self.line("next.card.call"),
            Prompt::AwaitResult => self.line("next.card.await_result"),
            Prompt::Say => self.line("next.card.say"),
            Prompt::Event { id } => self
                .t
                .line("next.card.event")
                .replace("{event}", event_title(id, self.t)),
            Prompt::Leads { .. } => self.line("next.card.leads"),
            Prompt::Echo => self.line("next.card.echo"),
            Prompt::FreeUse => self.line("next.card.free_use"),
            Prompt::Close => self.line("next.card.close"),
            Prompt::QuietSay { discovery } => topic("next.card.quiet_say", discovery),
            Prompt::Trial { discovery } => topic("next.card.trial", discovery),
        }
    }

    /// The Call is open on the day itself, and going to the Weighing settles the card. The Ledger
    /// begins its day with the first step of the dawn: until then the clock can read `on` already.
    fn settled(&self, on: Day) -> String {
        if on == self.sim.ledger().day {
            return self.line("next.why.settled_by_going");
        }
        if on == self.sim.day() {
            return self.line("next.why.settled_at_once");
        }
        self.t
            .line("next.why.settled_on")
            .replace("{d}", &on.to_string())
    }

    fn work(&self, work: &Work) -> String {
        if let JobChoice::AskQuestion { tag } = &work.job {
            let key = match work.start {
                WorkStart::Begin => "next.ask",
                WorkStart::GoOn => "next.ask_again",
            };
            return self.order_to_a_bench(key, work).replace("{tag}", tag);
        }
        let key = match work.start {
            WorkStart::Begin => "next.work",
            WorkStart::GoOn => "next.work_again",
        };
        self.order_to_a_bench(key, work)
            .replace("{job}", &self.job(&work.job))
    }

    fn order_to_a_bench(&self, key: &str, work: &Work) -> String {
        self.t
            .line(key)
            .replace("{bench}", &bench_title(work.bench, self.t))
            .replace("{price}", &self.price(work.price))
    }

    fn job(&self, job: &JobChoice) -> String {
        match job {
            JobChoice::ReadyUse { use_id } => self
                .t
                .line("next.ready_use")
                .replace("{use}", use_object_name(use_id, self.sim.data())),
            JobChoice::AskQuestion { tag } => self.t.line("next.ask_about").replace("{tag}", tag),
            JobChoice::Research { .. } | JobChoice::MendingNets => {
                offered_job_words(self.sim, job, self.t).label
            }
        }
    }

    fn build(&self, use_id: &str, price: Aether60) -> String {
        self.t
            .line("next.build")
            .replace("{use}", use_object_name(use_id, self.sim.data()))
            .replace("{price}", &self.price(price))
    }

    fn price(&self, price: Aether60) -> String {
        if price == 0 {
            return self.line("next.free");
        }
        self.aether("next.price", price)
    }

    fn aether(&self, key: &str, amount: Aether60) -> String {
        self.t
            .line(key)
            .replace("{aether}", &whole_aether(amount).to_string())
    }

    fn reason(&self, reason: &WorkReason) -> String {
        match reason {
            WorkReason::NewFinding => self.line("next.why.new_finding"),
            WorkReason::QuestionAim => self.line("next.why.question_aim"),
            WorkReason::NetsPay { aether } => self.aether("next.why.nets_pay", *aether),
        }
    }

    fn short_aim(&self, short: &ShortAim) -> String {
        self.t
            .line("next.why.short_aim")
            .replace("{aim}", self.aim(short.aim))
            .replace("{lacks}", &short.lacks.to_string())
            .replace("{gains}", &short.gains.to_string())
    }

    fn aim(&self, aim: Aim) -> &str {
        match aim {
            Aim::Hearth => measure_word(Measure::Hearth, self.t),
            Aim::Guard => measure_word(Measure::Guard, self.t),
            Aim::Purse => self.t.line("purse.aether"),
            Aim::Question => self.t.line("next.question"),
        }
    }

    fn purse_aim(&self, purse_aim: PurseAim) -> Option<String> {
        match purse_aim {
            PurseAim::Kept => None,
            PurseAim::OutOfReach { lacks } => Some(
                self.t
                    .line("next.warn.purse_aim")
                    .replace("{n}", &whole_aether_or_more(lacks).to_string()),
            ),
        }
    }

    fn harms(&self, harms: &[HarmedAim]) -> Option<String> {
        joined(harms.iter().map(|harm| {
            Some(
                self.t
                    .line("next.warn.harm")
                    .replace("{aim}", self.aim(harm.aim))
                    .replace("{from}", &harm.from.to_string())
                    .replace("{to}", &harm.to.to_string()),
            )
        }))
    }

    fn time(&self, until: Option<Day>) -> String {
        let Some(day) = until else {
            return self.line("next.time");
        };
        let key = if day > self.sim.day() {
            "next.time_until"
        } else if self.is_about_to_dawn() {
            "next.time_dawn"
        } else if self.is_on_the_way_to_the_weighing() {
            "next.time"
        } else {
            // What the dawn brings has come, so the rest of a day is its dusk.
            "next.time_dusk"
        };
        self.t.line(key).replace("{d}", &day.to_string())
    }

    /// The Call is answered, and the gate opens only at the dawn after this day.
    fn is_on_the_way_to_the_weighing(&self) -> bool {
        let weighing = self.sim.ledger().weighing.as_ref();
        weighing.is_some_and(|weighing| weighing.day == self.sim.day() && weighing.report.is_none())
    }

    fn is_about_to_dawn(&self) -> bool {
        tick_of_day(self.sim.tick()) == 0
    }

    /// "Or put Bench 2 to work: Mending nets, free.", with what it costs.
    fn other_order(&self, order: &OpenOrder) -> String {
        let (offered, warnings) = match order {
            OpenOrder::PutToWork(work) => (self.open_work(work), self.purse_aim(work.purse_aim)),
            OpenOrder::BuildUse {
                use_id,
                price,
                purse_aim,
                harms,
            } => (
                self.or(&self.build(use_id, *price)),
                joined([self.purse_aim(*purse_aim), self.harms(harms)]),
            ),
            OpenOrder::PlaceShelf {
                plot,
                price,
                purse_aim,
            } => (
                self.or(&self.shelf(*plot, *price)),
                self.purse_aim(*purse_aim),
            ),
        };
        joined([Some(offered), warnings]).unwrap_or_default()
    }

    fn or(&self, order: &str) -> String {
        self.t
            .line("next.or")
            .replace("{order}", &uncapitalised(order))
    }

    /// Work that ends after the Month is told in fewer words, and not that it was stopped: with the
    /// warning for the purse it would take a third line.
    fn open_work(&self, work: &Work) -> String {
        match work.end {
            WorkEnd::OnDay(_) => self.or(&self.work(work)),
            WorkEnd::AfterTheMonth => self
                .order_to_a_bench("next.or_late", work)
                .replace("{job}", &self.job(&work.job)),
        }
    }

    fn shelf(&self, plot: PlotId, price: Aether60) -> String {
        self.t
            .line("next.shelf")
            .replace("{plot}", plot_name(plot, self.t))
            .replace("{price}", &self.price(price))
    }
}

fn joined(sentences: impl IntoIterator<Item = Option<String>>) -> Option<String> {
    let said: Vec<String> = sentences.into_iter().flatten().collect();
    (!said.is_empty()).then(|| said.join(" "))
}

/// What the purse lacks in whole Aether: a part of one is lacking too.
fn whole_aether_or_more(lacks: Aether60) -> i64 {
    let whole = whole_aether(lacks);
    whole + i64::from(aether(whole) < lacks)
}

fn uncapitalised(words: &str) -> String {
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(letters).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::table_fixture::{
        a_shelf_to_place, after_a_close_weighing, with_both_benches_at_work,
    };
    use af_cards::use_row::Area;
    use af_home::{
        command::HomeAction,
        ids::{BenchId, ProjectId},
        measures::Measures,
        next_step::next_step,
        testkit::{
            act_accepted, home, run_quietly_to_tick, run_to_tick, set_measures, start_day1,
            with_purse,
        },
        time::{dawn_of, dusk_of},
    };

    const BENCH_1: BenchId = BenchId(0);
    const SEASON_BOARD: &str = "PLA-2c.People";

    fn hearth_from_58_to_54() -> HarmedAim {
        HarmedAim {
            aim: Aim::Hearth,
            from: 58,
            to: 54,
        }
    }

    fn words_of(step: &NextStep) -> (String, String) {
        let words = hint_words(step, &home(), &HomeText::builtin().unwrap());
        (words.what, words.why)
    }

    fn says(step: &NextStep, what: &str, why: &str) {
        assert_eq!(words_of(step), (what.to_owned(), why.to_owned()));
    }

    fn storm_salt() -> Work {
        Work {
            bench: BENCH_1,
            job: JobChoice::Research {
                discovery: "PLA-2d".into(),
            },
            start: WorkStart::Begin,
            price: aether(200),
            end: WorkEnd::OnDay(10),
            purse_aim: PurseAim::Kept,
        }
    }

    fn question() -> Work {
        Work {
            job: JobChoice::AskQuestion {
                tag: "weather".into(),
            },
            ..storm_salt()
        }
    }

    fn put_to_work(work: Work, reason: WorkReason) -> NextStep {
        NextStep::PutToWork { work, reason }
    }

    #[test]
    fn work_is_told_as_in_the_approved_picture() {
        says(
            &put_to_work(storm_salt(), WorkReason::NewFinding),
            "Put Bench 1 to work: Storm Salt, 200 Aether.",
            "An idle Bench earns nothing.",
        );
    }

    #[test]
    fn every_reason_for_work_has_its_words() {
        says(
            &put_to_work(question(), WorkReason::QuestionAim),
            "Have Bench 1 ask about weather, 200 Aether.",
            "An answered question is an Aim.",
        );
        let nets = Work {
            job: JobChoice::MendingNets,
            price: 0,
            ..storm_salt()
        };
        says(
            &put_to_work(nets, WorkReason::NetsPay { aether: aether(60) }),
            "Put Bench 1 to work: Mending nets, free.",
            "The nets pay 60 Aether.",
        );
    }

    #[test]
    fn work_that_was_stopped_goes_on() {
        let go_on = |work: Work| Work {
            start: WorkStart::GoOn,
            price: 0,
            ..work
        };
        let (research, _) = words_of(&put_to_work(go_on(storm_salt()), WorkReason::NewFinding));
        assert_eq!(research, "Put Bench 1 back to work: Storm Salt, free.");
        let (asked, _) = words_of(&put_to_work(go_on(question()), WorkReason::QuestionAim));
        assert_eq!(asked, "Have Bench 1 go on asking about weather, free.");
    }

    #[test]
    fn work_that_costs_the_purse_aim_says_what_is_lacking_and_that_more_may_come() {
        let lacks = |lacks| Work {
            purse_aim: PurseAim::OutOfReach { lacks },
            ..storm_salt()
        };
        let (_, why) = words_of(&put_to_work(lacks(aether(200)), WorkReason::NewFinding));
        assert_eq!(why, "Aether aim then 200 short, unless more comes.");
        let (_, why) = words_of(&put_to_work(lacks(1), WorkReason::NewFinding));
        assert_eq!(why, "Aether aim then 1 short, unless more comes.");
    }

    #[test]
    fn work_that_ends_after_the_month_says_so() {
        let late = Work {
            end: WorkEnd::AfterTheMonth,
            ..storm_salt()
        };
        let stopped = Work {
            start: WorkStart::GoOn,
            price: 0,
            ..late.clone()
        };
        let question = Work {
            job: JobChoice::AskQuestion {
                tag: "climate".into(),
            },
            purse_aim: PurseAim::OutOfReach { lacks: aether(40) },
            ..late.clone()
        };
        for (work, why) in [
            (late, "Or Bench 1: Storm Salt, 200 Aether, ends too late."),
            (stopped, "Or Bench 1: Storm Salt, free, ends too late."),
            (
                question,
                "Or Bench 1: ask about climate, 200 Aether, ends too late. \
                 Aether aim then 40 short, unless more comes.",
            ),
        ] {
            let run = NextStep::LetTimeRun {
                until: None,
                open: Some(OpenOrder::PutToWork(work)),
            };
            says(&run, "Let time run.", why);
        }
    }

    #[test]
    fn a_use_says_which_aim_it_helps_and_which_it_harms() {
        says(
            &NextStep::BuildUse {
                use_id: SEASON_BOARD.into(),
                price: aether(100),
                reason: ShortAim {
                    aim: Aim::Guard,
                    lacks: 3,
                    gains: 2,
                },
                harms: vec![hearth_from_58_to_54()],
            },
            "Build Season Board, 100 Aether.",
            "Guard ends 3 short, this adds 2. Hearth ends at 54, not 58.",
        );
    }

    #[test]
    fn a_card_that_holds_the_clock_says_that_it_waits() {
        for (card, what) in [
            (Prompt::StartCard, "Begin the Month."),
            (Prompt::Call, "Go to the Weighing."),
            (Prompt::AwaitResult, "Finish the Weighing."),
            (Prompt::Say, "Read the Say."),
            (
                Prompt::Event {
                    id: "fever-on-a-terrace".into(),
                },
                "Answer: Fever on a terrace.",
            ),
            (
                Prompt::QuietSay {
                    discovery: "PLA-2d".into(),
                },
                "Name an area for Storm Salt.",
            ),
            (Prompt::Close, "Close the Month."),
            (Prompt::Echo, "Read the Echo."),
            (Prompt::FreeUse, "Choose a use, the lamp is out."),
        ] {
            says(&NextStep::Answer(card), what, "The clock waits for it.");
        }
    }

    #[test]
    fn a_card_that_waits_says_when_it_is_settled_without_the_player() {
        let settled_on = 12;
        for (card, what) in [
            (Prompt::Tender, "Look at the Tender card."),
            (
                Prompt::Leads {
                    project: ProjectId(1),
                },
                "Pick a lead for your question.",
            ),
            (
                Prompt::Trial {
                    discovery: "PLA-2c".into(),
                },
                "Choose who may see the Trial of Long Count.",
            ),
        ] {
            says(
                &NextStep::LookAt { card, settled_on },
                what,
                "It is settled without you at dawn of day 12.",
            );
        }
    }

    #[test]
    fn a_trial_beside_the_open_call_is_settled_by_going() {
        let sim = after_a_close_weighing(21);
        assert_eq!(
            why_of_a_trial(sim.ledger().day, &sim),
            "Going to the Weighing settles it."
        );
    }

    fn why_of_a_trial(settled_on: Day, sim: &HomeSim) -> String {
        let card = Prompt::Trial {
            discovery: "PLA-2c".into(),
        };
        let step = NextStep::LookAt { card, settled_on };
        hint_words(&step, sim, &HomeText::builtin().unwrap()).why
    }

    #[test]
    fn a_card_that_the_dawn_at_hand_settles_does_not_wait_for_another_day() {
        let mut sim = after_a_close_weighing(21);
        run_quietly_to_tick(&mut sim, dawn_of(22));
        assert_eq!(
            why_of_a_trial(sim.day(), &sim),
            "It is settled without you once time runs."
        );
    }

    #[test]
    fn a_closed_month_asks_for_the_next() {
        says(
            &NextStep::BeginNextMonth,
            "Begin the next Month.",
            "This one is closed.",
        );
    }

    #[test]
    fn time_that_runs_names_its_day_and_the_order_that_is_open() {
        let run = |until, open| NextStep::LetTimeRun { until, open };
        says(
            &run(Some(12), None),
            "Let time run to day 12.",
            "No order is open now.",
        );
        says(
            &run(None, Some(OpenOrder::PutToWork(storm_salt()))),
            "Let time run.",
            "Or put Bench 1 to work: Storm Salt, 200 Aether.",
        );
    }

    #[test]
    fn time_that_runs_to_something_today_names_the_hour() {
        let today = 22;
        let mut sim = after_a_close_weighing(21);
        let step = NextStep::LetTimeRun {
            until: Some(today),
            open: None,
        };
        for (tick, what) in [
            (dusk_of(21), "Let time run to day 22."),
            (dawn_of(today), "Let time run: day 22 begins."),
            (dawn_of(today) + 1, "Let time run to dusk."),
            (dusk_of(today), "Let time run to dusk."),
        ] {
            run_quietly_to_tick(&mut sim, tick);
            let words = hint_words(&step, &sim, &HomeText::builtin().unwrap());
            assert_eq!(words.what, what, "tick {tick}");
        }
    }

    #[test]
    fn on_the_way_to_the_weighing_no_hour_is_named() {
        let mut sim = home();
        start_day1(&mut sim);
        run_to_tick(&mut sim, dusk_of(10) + 1);
        act_accepted(&mut sim, HomeAction::FileTender { area: Area::People });
        run_to_tick(&mut sim, dawn_of(15) + 1);
        act_accepted(&mut sim, HomeAction::GoToWeighing);
        for tick in [sim.tick(), dusk_of(15) + 1] {
            run_to_tick(&mut sim, tick);
            assert_eq!(sim.day(), 15);
            let step = NextStep::LetTimeRun {
                until: Some(15),
                open: None,
            };
            let words = hint_words(&step, &sim, &HomeText::builtin().unwrap());
            assert_eq!(words.what, "Let time run.", "tick {tick}");
        }
    }

    #[test]
    fn no_hint_of_a_played_month_waits_for_the_day_it_is() {
        let t = HomeText::builtin().unwrap();
        let mut sim = with_both_benches_at_work(&after_a_close_weighing(21), 0);
        let mut hints = vec![];
        for day in 22..=45 {
            for tick in [dawn_of(day), dawn_of(day) + 1, dusk_of(day)] {
                if sim.blocked() {
                    act_accepted(&mut sim, HomeAction::NameQuietArea { area: Area::War });
                }
                run_quietly_to_tick(&mut sim, tick);
                let words = hint_words(&next_step(&sim), &sim, &t);
                let said = format!("{} {}", words.what, words.why);
                assert!(!said.contains(&format!("day {day}.")), "{said}");
                hints.push(said);
            }
        }
        assert!(
            hints.iter().any(|said| said.contains("to dusk.")),
            "{hints:#?}"
        );
    }

    #[test]
    fn an_open_order_says_what_it_costs_the_aims() {
        let out_of_reach = PurseAim::OutOfReach { lacks: aether(40) };
        let why = |open| {
            words_of(&NextStep::LetTimeRun {
                until: None,
                open: Some(open),
            })
            .1
        };
        let board = OpenOrder::BuildUse {
            use_id: SEASON_BOARD.into(),
            price: aether(100),
            purse_aim: out_of_reach,
            harms: vec![hearth_from_58_to_54()],
        };
        assert_eq!(
            why(board),
            "Or build Season Board, 100 Aether. Aether aim then 40 short, unless more comes. \
             Hearth ends at 54, not 58."
        );
        let shelf = OpenOrder::PlaceShelf {
            plot: PlotId(1),
            price: aether(90),
            purse_aim: PurseAim::Kept,
        };
        assert_eq!(why(shelf), "Or place a Garden shelf on Plot 2, 90 Aether.");
    }

    /// What kind of order `step` names and the price it has by the rules; `None` where it names none.
    fn price_by_the_rules(step: &NextStep, sim: &HomeSim) -> Option<(&'static str, Aether60)> {
        let price_of_use = |use_id: &str| {
            let buttons = sim.buttons();
            let button = buttons.iter().find(|button| button.use_id == use_id);
            button.expect("the use has a button").price
        };
        Some(match step {
            NextStep::PutToWork { work, .. } => ("work", sim.price(&work.job)),
            NextStep::BuildUse { use_id, .. } => ("use", price_of_use(use_id)),
            NextStep::LetTimeRun {
                open: Some(order), ..
            } => match order {
                OpenOrder::PutToWork(work) => ("open work", sim.price(&work.job)),
                OpenOrder::BuildUse { use_id, .. } => ("open use", price_of_use(use_id)),
                OpenOrder::PlaceShelf { .. } => {
                    ("open shelf", aether(sim.data().shelf.aether.into()))
                }
            },
            NextStep::BeginNextMonth
            | NextStep::Answer(_)
            | NextStep::LookAt { .. }
            | NextStep::LetTimeRun { open: None, .. } => return None,
        })
    }

    fn as_written(price: Aether60) -> String {
        match price {
            0 => ", free".to_owned(),
            price => format!(", {} Aether", whole_aether(price)),
        }
    }

    fn lamp_out_with_hearth(hearth: i32) -> HomeSim {
        let mut sim = with_both_benches_at_work(&after_a_close_weighing(31), aether(800));
        let measures = Measures {
            hearth,
            guard: 65,
            ..sim.ledger().measures
        };
        set_measures(&mut sim, measures);
        sim
    }

    #[test]
    fn every_price_the_hint_names_is_the_one_the_rules_take() {
        let t = HomeText::builtin().unwrap();
        let day_21 = after_a_close_weighing(21);
        for (kind, sim) in [
            ("work", with_purse(&day_21, aether(625))),
            ("work", with_purse(&day_21, 0)),
            ("use", lamp_out_with_hearth(40)),
            ("open work", with_purse(&after_a_close_weighing(45), 0)),
            ("open use", lamp_out_with_hearth(65)),
            ("open shelf", a_shelf_to_place()),
        ] {
            let step = next_step(&sim);
            let words = hint_words(&step, &sim, &t);
            let said = format!("{} {}", words.what, words.why);
            let (named, price) = price_by_the_rules(&step, &sim).expect("the hint names an order");
            assert_eq!(named, kind, "{said}");
            assert!(said.contains(&as_written(price)), "{price} in {said:?}");
        }
    }
}

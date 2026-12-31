//! A search for orders that serve the player better than the hint. Months are played with varied
//! orders. On some of their dawns and dusks each order that is open is given in a copy, which then
//! obeys the hint to the close. A copy that obeys the hint from the start must meet as many Aims as
//! the best of them.
//!
//! The hint names no answer to a card, so all copies of a Month answer their cards by the same rule.
//! To stop a job is no open order (`OpenOrder`), and is not tried; the Months themselves do stop jobs.

use super::{
    NextStep, Work, next_step,
    player::{
        BENCH_1, BENCH_2, after, answers_to, copy_of, every_order, give, home_with_the_pack, obey,
    },
    work_on,
};
use crate::{
    command::{HomeAction, Prompt},
    sim::HomeSim,
    summary::AimResult,
    testkit::{carried, close, report_b, weighing_report},
    time::{Day, HomeTick},
    weighing::WeighingReport,
};
use af_cards::hash::{HashValue, h};
use af_sim::{
    fixed::{AETHER60_PER_AETHER, Aether60, aether},
    ids::Faction,
    outcome::EndReason,
};
use std::{collections::BTreeMap, fmt, ops::Range};

/// So many Months are searched with the other tests, and so many by `--ignored`.
const FEW_MONTHS: Range<u64> = 0..600;
const MANY_MONTHS: Range<u64> = 0..12_000;

/// One dawn or dusk of so many is looked at, and the last dawn always.
const MOMENTS_FOR_A_LOOK: usize = 12;

const HIGHEST_PURSE_AETHER: usize = 1_200;

/// The same row of numbers for the same seed.
struct Random {
    seed: u64,
    drawn: u64,
}

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.drawn += 1;
        let number = h(&[HashValue::Int(self.seed), HashValue::Int(self.drawn)]);
        let end = u64::try_from(end).unwrap();
        usize::try_from(number % end).unwrap()
    }

    fn one_in(&mut self, chances: usize) -> bool {
        self.below(chances) == 0
    }

    fn pick<T>(&mut self, mut choices: Vec<T>) -> Option<T> {
        (!choices.is_empty()).then(|| choices.swap_remove(self.below(choices.len())))
    }

    fn purse(&mut self) -> Aether60 {
        let whole = self.below(HIGHEST_PURSE_AETHER / 5 + 1) * 5;
        aether(i64::try_from(whole).unwrap())
    }
}

/// How every copy of a Month settles its cards.
struct Answers {
    battle: WeighingReport,
    /// Which use of the finding its Tender names.
    tender: usize,
}

impl Answers {
    fn settle(&self, sim: &HomeSim, card: &Prompt) -> HomeAction {
        let mut answers = answers_to(sim, card, &self.battle);
        let at = match card {
            Prompt::Tender => self.tender % answers.len(),
            // It costs neither Aether nor a Bench, so a fuller purse does not answer differently.
            Prompt::Event { .. } => answers.len() - 1,
            _ => 0,
        };
        answers.swap_remove(at)
    }
}

/// A Month in play. Half of the Months obey the hint for their first days. The orders after that,
/// and all those of the other Months, are given by chance.
struct Month {
    sim: HomeSim,
    random: Random,
    answers: Answers,
    obeys_to_day: Day,
    /// One dawn or dusk of so many brings an order.
    moments_for_an_order: usize,
}

impl Month {
    fn of(seed: u64) -> Self {
        let mut random = Random { seed, drawn: 0 };
        let won_poorly = weighing_report(
            Some(Faction::Tidewardens),
            EndReason::CommandCore,
            1_050,
            450,
        );
        // The first three light a lamp of 30 days, the last one of 15.
        let battles = vec![
            carried(Faction::Tidewardens),
            won_poorly,
            report_b(),
            close(Faction::Tidewardens),
        ];
        let answers = Answers {
            battle: random.pick(battles).unwrap(),
            tender: random.below(3),
        };
        let mut sim = home_with_the_pack();
        sim.state_mut().ledger.aether = random.purse();
        sim.step(&[]);
        let last_day_of_obeying = if random.one_in(2) {
            random.below(46)
        } else {
            0
        };
        Self {
            obeys_to_day: Day::try_from(last_day_of_obeying).unwrap(),
            moments_for_an_order: 1 << random.below(5),
            sim,
            random,
            answers,
        }
    }

    fn is_at_its_close(&self) -> bool {
        let mut cards = self.sim.ledger().prompts.iter();
        cards.find(|card| card.blocks()) == Some(&Prompt::Close)
    }

    /// Settles each card that holds the clock, but for the close, and some of those that wait.
    fn answer_cards(&mut self) {
        for card in self.sim.ledger().prompts.clone() {
            let waits = !card.blocks();
            if card == Prompt::Close || waits && self.random.one_in(2) {
                continue;
            }
            let answers = answers_to(&self.sim, &card, &self.answers.battle);
            if let Some(answer) = self.random.pick(answers) {
                give(&mut self.sim, answer);
            }
        }
    }

    fn give_orders(&mut self) {
        if self.sim.day() <= self.obeys_to_day {
            self.do_the_hinted_work();
        } else if self.random.one_in(self.moments_for_an_order) {
            let mut orders = open_orders(&self.sim);
            let stops = [BENCH_1, BENCH_2].map(|bench| HomeAction::Stop { bench });
            orders.extend(
                stops
                    .into_iter()
                    .filter(|stop| self.sim.check(stop).is_ok()),
            );
            if let Some(order) = self.random.pick(orders) {
                give(&mut self.sim, order);
            }
        }
    }

    fn do_the_hinted_work(&mut self) {
        loop {
            let step = next_step(&self.sim);
            if !matches!(step, NextStep::PutToWork { .. } | NextStep::BuildUse { .. }) {
                return;
            }
            let order = obey(&self.sim, &step, |_, _| unreachable!("no card is hinted"));
            give(&mut self.sim, order.expect("work is an order"));
        }
    }

    /// The home as it stands, half of the times with another purse.
    fn sight(&mut self) -> HomeSim {
        let mut sight = copy_of(&self.sim);
        if self.random.one_in(2) {
            sight.state_mut().ledger.aether = self.random.purse();
        }
        sight
    }
}

/// Between two dawns and dusks no rule changes the home.
fn run_to_the_next_moment(sim: &mut HomeSim) {
    assert!(!sim.blocked(), "{:?}", sim.ledger().prompts);
    loop {
        sim.step(&[]);
        if !sim.events().is_empty() {
            return;
        }
    }
}

fn open_orders(sim: &HomeSim) -> Vec<HomeAction> {
    let mut orders = every_order(sim.data());
    orders.retain(|order| sim.check(order).is_ok());
    orders
}

/// The Aims at the close of a Month that obeys every hint from now on.
fn aims_of_obeying(mut sim: HomeSim, answers: &Answers) -> Aims {
    while !sim.ledger().closed {
        let step = next_step(&sim);
        match obey(&sim, &step, |sim, card| answers.settle(sim, card)) {
            Some(action) => give(&mut sim, action),
            None => run_to_the_next_moment(&mut sim),
        }
    }
    Aims(sim.summary().expect("the Month is closed").aims)
}

struct Aims(Vec<AimResult>);

impl Aims {
    fn met(&self) -> usize {
        self.0.iter().filter(|aim| aim.met).count()
    }
}

impl fmt::Display for Aims {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} met:", self.met())?;
        for aim in &self.0 {
            write!(f, " {} {}/{}", aim.aim.word(), aim.value, aim.target)?;
        }
        Ok(())
    }
}

/// An order that ends with more met Aims than the hint. `Month::of(seed)` plays to it again.
struct Case {
    kind: String,
    seed: u64,
    day: Day,
    tick: HomeTick,
    purse: Aether60,
    hint: NextStep,
    better: HomeAction,
    obeyed: Aims,
    after_the_better: Aims,
}

/// The hint and the better order without their particulars.
fn kind_of(sim: &HomeSim, hint: &NextStep, better: &HomeAction) -> String {
    let name = |text: String| text.split([' ', '(']).next().unwrap().to_owned();
    let kind_of_work = |work: &Work| format!("{:?} {:?}", work.start, work.job.kind());
    let hint = match hint {
        NextStep::PutToWork { work, .. } => kind_of_work(work),
        NextStep::Answer(card) | NextStep::LookAt { card, .. } => name(format!("{card:?}")),
        hint => name(format!("{hint:?}")),
    };
    let better = match better {
        HomeAction::Assign { bench, job } => {
            let work = work_on(sim, *bench, job.clone());
            kind_of_work(&work.expect("the order is open"))
        }
        better => name(format!("{better:?}")),
    };
    format!("hint {hint}, better {better}")
}

impl fmt::Display for Case {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            seed, day, tick, ..
        } = self;
        let purse = self.purse / AETHER60_PER_AETHER;
        writeln!(f, "seed {seed}, day {day}, tick {tick}, purse {purse}")?;
        writeln!(f, "  hint:   {:?}", self.hint)?;
        writeln!(f, "  better: {:?}", self.better)?;
        writeln!(f, "  obeyed: {}", self.obeyed)?;
        write!(f, "  better: {}", self.after_the_better)
    }
}

/// What a search has seen.
#[derive(Default)]
struct Found {
    states: usize,
    orders: usize,
    cases: Vec<Case>,
    /// Known, and not the hint's to recommend: a shelf on a Plot.
    shelves: Vec<Case>,
}

impl Found {
    fn in_months(seeds: Range<u64>) -> Self {
        let mut found = Self::default();
        for seed in seeds {
            found.look_through(Month::of(seed));
        }
        found
    }

    fn look_through(&mut self, mut month: Month) {
        loop {
            month.answer_cards();
            let is_the_last = month.is_at_its_close();
            if is_the_last || month.random.one_in(MOMENTS_FOR_A_LOOK) {
                let sight = month.sight();
                self.look_at(&sight, &month);
            }
            if is_the_last {
                return;
            }
            month.give_orders();
            run_to_the_next_moment(&mut month.sim);
        }
    }

    fn look_at(&mut self, sim: &HomeSim, month: &Month) {
        let (shelves, others): (Vec<_>, Vec<_>) = open_orders(sim)
            .into_iter()
            .partition(|order| matches!(order, HomeAction::PlaceShelf { .. }));
        self.states += 1;
        self.orders += shelves.len() + others.len();
        let better_shelf = better_order(sim, month, shelves);
        self.shelves.extend(better_shelf);
        self.cases.extend(better_order(sim, month, others));
    }

    fn tell(&self) {
        let Self { states, orders, .. } = self;
        println!("{states} states, {orders} orders");
        for (name, cases) in [("shelves", &self.shelves), ("others", &self.cases)] {
            println!("\n{} cases, {name}", cases.len());
            let mut kinds = BTreeMap::<&str, usize>::new();
            for case in cases {
                *kinds.entry(&case.kind).or_default() += 1;
            }
            for (kind, count) in kinds {
                println!("{count:5} {kind}");
            }
            for case in cases {
                println!("{case}");
            }
        }
    }
}

/// The best of `orders`, where it ends with more met Aims than the hint.
fn better_order(sim: &HomeSim, month: &Month, orders: Vec<HomeAction>) -> Option<Case> {
    let tried = orders.into_iter().map(|order| {
        let aims = aims_of_obeying(after(sim, order.clone()), &month.answers);
        (order, aims)
    });
    let (better, after_the_better) = tried.max_by_key(|(_, aims)| aims.met())?;
    let obeyed = aims_of_obeying(copy_of(sim), &month.answers);
    let hint = next_step(sim);
    (after_the_better.met() > obeyed.met()).then(|| Case {
        kind: kind_of(sim, &hint, &better),
        seed: month.random.seed,
        day: sim.ledger().day,
        tick: sim.tick(),
        purse: sim.ledger().aether,
        hint,
        better,
        obeyed,
        after_the_better,
    })
}

fn assert_no_order_beats_the_hint(months: Range<u64>) {
    let found = Found::in_months(months);
    found.tell();
    assert!(found.states > 0 && found.orders > 0);
    let cases = found.cases.len();
    assert_eq!(cases, 0, "orders other than a shelf that beat the hint");
}

#[test]
fn no_single_order_beats_the_hint() {
    assert_no_order_beats_the_hint(FEW_MONTHS);
}

#[test]
#[ignore = "takes minutes"]
fn no_single_order_beats_the_hint_in_many_months() {
    assert_no_order_beats_the_hint(MANY_MONTHS);
}

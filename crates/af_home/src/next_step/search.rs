//! A search for orders that serve the player better than the hint. Months are played with varied
//! orders. On some of their dawns and dusks each order that is open is given in a copy, which then
//! obeys the hint to the close. Where the best of them meets more Aims than a copy that obeys the
//! hint from the start, that is a case. `left_out` holds the hint against doing without it.
//!
//! The hint has a rule against two kinds of case, and of those none may be left. It is no perfect
//! player: of each other kind there may be as many as `CEILINGS` counts.
//!
//! The hint names no answer to a card, so all copies of a Month answer their cards by the same rule.
//! To stop a job is no open order (`OpenOrder`), and is not tried; the Months themselves do stop jobs.

mod left_out;

use super::{
    NextStep, Work, WorkEnd,
    forecast::{Outlook, outlooks},
    next_step,
    player::{
        BENCH_1, BENCH_2, after, answers_to, assign, build_use, copy_of, every_order, give,
        home_with_the_pack, obey, research,
    },
    state_of, work_on,
};
use crate::{
    command::{HomeAction, Prompt},
    data::JobKind,
    ids::PlotId,
    jobs::JobChoice,
    sim::HomeSim,
    summary::{Aim, AimResult},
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
use left_out::{Cost, StepsLeftOut};
use std::{cmp::Ordering, collections::BTreeMap, fmt, ops::Range, sync::LazyLock};

/// So many Months are searched with the other tests, and so many by `--ignored`.
const FEW_MONTHS: Range<u64> = 0..600;
const MANY_MONTHS: Range<u64> = 0..12_000;

/// One dawn or dusk of so many is looked at, and the last dawn always.
const MOMENTS_FOR_A_LOOK: usize = 12;

const HIGHEST_PURSE_AETHER: usize = 1_200;

/// The cases in `FEW_MONTHS` of each kind that no rule of the hint is against.
const CEILINGS: [(Kind, usize); 6] = [
    (Kind::UseWithAnotherGain, 1),
    (Kind::Finding, 30),
    (Kind::Readying, 12),
    (Kind::Nets, 0),
    (Kind::LateByForecast, 18),
    (Kind::Shelf, 308),
];

/// The steps in `FEW_MONTHS` that lose an Aim which the Month without them meets. No rule of the
/// hint is against them.
const COSTLY_STEPS: [(Cost, usize); 4] = [
    (Cost::Unwarned, 4),
    (Cost::Warned, 9),
    (Cost::TradeUnwarned, 106),
    (Cost::TradeWarned, 75),
];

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
#[derive(Clone)]
struct Answers {
    battle: WeighingReport,
    /// Which use of the finding its Tender names.
    tender: usize,
    /// Which area a quiet Say names.
    quiet_area: usize,
    /// Which answer an event gets, counted from its last.
    event_from_the_last: usize,
}

/// So many answers to each kind of card are tried.
const ANSWERS_TRIED: usize = 3;

impl Answers {
    fn settle(&self, sim: &HomeSim, card: &Prompt) -> HomeAction {
        let mut answers = answers_to(sim, card, &self.battle);
        let at = match card {
            Prompt::Tender => self.tender % answers.len(),
            Prompt::QuietSay { .. } => self.quiet_area % answers.len(),
            // The last costs neither Aether nor a Bench, so a fuller purse does not answer differently.
            Prompt::Event { .. } => answers.len() - 1 - self.event_from_the_last % answers.len(),
            _ => 0,
        };
        answers.swap_remove(at)
    }

    /// The same battle with its cards settled in each way that is tried.
    fn in_all_ways(&self) -> impl Iterator<Item = Self> {
        let ways = ANSWERS_TRIED.pow(3);
        (0..ways).map(|way| Self {
            tender: way % ANSWERS_TRIED,
            quiet_area: way / ANSWERS_TRIED % ANSWERS_TRIED,
            event_from_the_last: way / ANSWERS_TRIED.pow(2),
            ..self.clone()
        })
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
            quiet_area: 0,
            event_from_the_last: 0,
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
fn aims_of_obeying(sim: HomeSim, answers: &Answers) -> Aims {
    aims_of_taking(sim, answers, next_step)
}

/// The Aims at the close of a Month that from now on takes the steps that `step_in` names.
fn aims_of_taking(
    mut sim: HomeSim,
    answers: &Answers,
    step_in: impl Fn(&HomeSim) -> NextStep,
) -> Aims {
    while !sim.ledger().closed {
        let step = step_in(&sim);
        match obey(&sim, &step, |sim, card| answers.settle(sim, card)) {
            Some(action) => give(&mut sim, action),
            None => run_to_the_next_moment(&mut sim),
        }
    }
    Aims(sim.summary().expect("the Month is closed").aims)
}

#[derive(Clone)]
struct Aims(Vec<AimResult>);

impl Aims {
    fn met(&self) -> usize {
        self.0.iter().filter(|aim| aim.met).count()
    }

    /// The Aims met here and missed in `other`.
    fn gained_over(&self, other: &Self) -> Vec<Aim> {
        let results = self.0.iter();
        results
            .filter(|result| result.met && !other.result(result.aim).met)
            .map(|result| result.aim)
            .collect()
    }

    fn result(&self, aim: Aim) -> &AimResult {
        let mut results = self.0.iter();
        results
            .find(|result| result.aim == aim)
            .expect("each Aim is told at the close")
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

/// What the hint missed, by the order that would have been better.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind {
    /// A use that brings a short Hearth or Guard, and with it the Aim.
    RefusedUse,
    /// A use that brings no short measure, or not to its Aim. It helped in another way: Season
    /// Tables shorten the question until it ends in the Month.
    UseWithAnotherGain,
    /// The question, while it could still end in the Month.
    LateQuestion,
    /// Research of a finding, while it could still end in the Month.
    Finding,
    /// A use to ready, while it could still end in the Month.
    Readying,
    /// The nets, while they could still end in the Month.
    Nets,
    /// Work that by the forecast ends after the Month.
    LateByForecast,
    /// Known, and not the hint's to recommend.
    Shelf,
}

impl Kind {
    fn of(sim: &HomeSim, better: &HomeAction, gained: &[Aim]) -> Self {
        match better {
            HomeAction::PlaceShelf { .. } => Self::Shelf,
            HomeAction::BuildUse { .. } if brings_one_of(gained, sim, better) => Self::RefusedUse,
            HomeAction::BuildUse { .. } => Self::UseWithAnotherGain,
            HomeAction::Assign { bench, job } => {
                let work = work_on(sim, *bench, job.clone()).expect("the order is open");
                Self::of_work(&work)
            }
            other => unreachable!("{other:?} is no open order"),
        }
    }

    fn of_work(work: &Work) -> Self {
        if work.end == WorkEnd::AfterTheMonth {
            return Self::LateByForecast;
        }
        match work.job.kind() {
            JobKind::Research => Self::Finding,
            JobKind::AskQuestion => Self::LateQuestion,
            JobKind::ReadyUse => Self::Readying,
            JobKind::MendingNets => Self::Nets,
        }
    }
}

/// Whether the use that `build` builds raises the measure of one of the `aims` that is short by all
/// that is known.
fn brings_one_of(aims: &[Aim], sim: &HomeSim, build: &HomeAction) -> bool {
    let now = state_of(sim);
    let built = state_of(&after(sim, build.clone()));
    let outlooks = outlooks(&now, &built, sim.data()).into_iter();
    outlooks
        .filter(Outlook::is_helped)
        .any(|outlook| aims.contains(&outlook.short_aim().aim))
}

/// An order that ends with more met Aims than the hint. `Month::of(seed)` plays to it again.
struct Case {
    kind: Kind,
    /// The hint and the better order without their particulars.
    pair: String,
    seed: u64,
    day: Day,
    tick: HomeTick,
    purse: Aether60,
    hint: NextStep,
    better: HomeAction,
    obeyed: Aims,
    after_the_better: Aims,
}

fn pair_of(sim: &HomeSim, hint: &NextStep, better: &HomeAction) -> String {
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
        writeln!(
            f,
            "{:?}: seed {seed}, day {day}, tick {tick}, purse {purse}",
            self.kind
        )?;
        writeln!(f, "  hint:   {:?}", self.hint)?;
        writeln!(f, "  better: {:?}", self.better)?;
        writeln!(f, "  obeyed: {}", self.obeyed)?;
        write!(f, "  better: {}", self.after_the_better)
    }
}

/// The orders that are looked at apart, so that the best of one group hides no case of another.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Group {
    /// The hint never names one.
    Shelves,
    /// The hint has a rule against a case of these, and of the questions.
    Uses,
    Questions,
    OtherWork,
}

impl Group {
    fn of(order: &HomeAction) -> Self {
        match order {
            HomeAction::PlaceShelf { .. } => Self::Shelves,
            HomeAction::BuildUse { .. } => Self::Uses,
            HomeAction::Assign { job, .. } if job.kind() == JobKind::AskQuestion => Self::Questions,
            HomeAction::Assign { .. } => Self::OtherWork,
            other => unreachable!("{other:?} is no open order"),
        }
    }
}

fn in_groups(orders: Vec<HomeAction>) -> BTreeMap<Group, Vec<HomeAction>> {
    let mut groups = BTreeMap::<Group, Vec<HomeAction>>::new();
    for order in orders {
        groups.entry(Group::of(&order)).or_default().push(order);
    }
    groups
}

/// What a search has seen.
#[derive(Default)]
struct Found {
    states: usize,
    orders: usize,
    cases: Vec<Case>,
    left_out: StepsLeftOut,
    /// The Aims of each Month that obeys the hint from its first day.
    obedient: Vec<Aims>,
}

impl Found {
    fn in_months(seeds: Range<u64>) -> Self {
        let mut found = Self::default();
        for seed in seeds {
            let month = Month::of(seed);
            let obedient = aims_of_obeying(copy_of(&month.sim), &month.answers);
            found.obedient.push(obedient);
            found.look_through(month);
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
        let orders = open_orders(sim);
        self.states += 1;
        self.orders += orders.len();
        let obeyed = aims_of_obeying(copy_of(sim), &month.answers);
        self.left_out.look_at(sim, month, &obeyed);
        for group in in_groups(orders).into_values() {
            self.cases.extend(better_order(sim, month, group, &obeyed));
        }
    }

    fn of_kind(&self, kind: Kind) -> impl Iterator<Item = &Case> {
        self.cases.iter().filter(move |case| case.kind == kind)
    }

    fn count(&self, kind: Kind) -> usize {
        self.of_kind(kind).count()
    }

    fn list(&self, kind: Kind) -> String {
        let cases = self.of_kind(kind).map(Case::to_string);
        cases.collect::<Vec<_>>().join("\n")
    }

    /// What to do where the cases of `kind` are not as many as its `ceiling`.
    fn complaint(&self, kind: Kind, ceiling: usize) -> Option<String> {
        let count = self.count(kind);
        match count.cmp(&ceiling) {
            Ordering::Equal => None,
            Ordering::Less => Some(format!(
                "{kind:?}: {count} cases, fewer than the {ceiling} in CEILINGS. The hint is better: \
                 put the ceiling down to {count}."
            )),
            Ordering::Greater => Some(format!(
                "{kind:?}: {count} cases, more than the {ceiling} in CEILINGS. The hint is worse:\n{}",
                self.list(kind)
            )),
        }
    }

    fn assert_none_of(&self, kind: Kind) {
        let count = self.count(kind);
        assert_eq!(
            count,
            0,
            "{kind:?}: orders that beat the hint\n{}",
            self.list(kind)
        );
    }

    fn tell(&self) {
        let Self { states, orders, .. } = self;
        println!("{states} states, {orders} orders");
        self.tell_what_obeying_reaches();
        let mut kinds = BTreeMap::<Kind, BTreeMap<&str, usize>>::new();
        for case in &self.cases {
            *kinds
                .entry(case.kind)
                .or_default()
                .entry(&case.pair)
                .or_default() += 1;
        }
        for (kind, pairs) in kinds {
            println!("{:5} {kind:?}", self.count(kind));
            for (pair, count) in pairs {
                println!("{count:11} {pair}");
            }
        }
        for case in &self.cases {
            println!("{case}");
        }
        self.left_out.tell();
    }

    fn tell_what_obeying_reaches(&self) {
        let months = self.obedient.len();
        println!("{months} Months that obey from day 1:");
        for aim in [Aim::Hearth, Aim::Guard, Aim::Purse, Aim::Question] {
            let results = || self.obedient.iter().map(|aims| aims.result(aim));
            let met = results().filter(|result| result.met).count();
            let hundredths = results().map(|result| result.value * 100).sum::<i64>()
                / i64::try_from(months).unwrap();
            let (whole, rest) = (hundredths / 100, hundredths % 100);
            println!("  {}: met {met}, mean {whole}.{rest:02}", aim.word());
        }
        let met: usize = self.obedient.iter().map(Aims::met).sum();
        println!("  Aims met in all: {met}");
    }
}

/// The best of `orders`, where it ends with more met Aims than the hint, which ends with those of
/// `obeyed`.
fn better_order(
    sim: &HomeSim,
    month: &Month,
    orders: Vec<HomeAction>,
    obeyed: &Aims,
) -> Option<Case> {
    let tried = orders.into_iter().map(|order| {
        let aims = aims_of_obeying(after(sim, order.clone()), &month.answers);
        (order, aims)
    });
    let (better, after_the_better) = tried.max_by_key(|(_, aims)| aims.met())?;
    if after_the_better.met() <= obeyed.met() {
        return None;
    }
    let hint = next_step(sim);
    Some(Case {
        kind: Kind::of(sim, &better, &after_the_better.gained_over(obeyed)),
        pair: pair_of(sim, &hint, &better),
        seed: month.random.seed,
        day: sim.ledger().day,
        tick: sim.tick(),
        purse: sim.ledger().aether,
        hint,
        better,
        obeyed: obeyed.clone(),
        after_the_better,
    })
}

fn search(months: Range<u64>) -> Found {
    let found = Found::in_months(months);
    found.tell();
    assert!(found.states > 0 && found.orders > 0);
    found
}

/// One search for all the tests that read it.
static IN_FEW_MONTHS: LazyLock<Found> = LazyLock::new(|| search(FEW_MONTHS));

#[test]
fn questions_and_uses_are_looked_at_apart_from_work_that_could_do_as_well() {
    let ask = assign(
        BENCH_1,
        JobChoice::AskQuestion {
            tag: "weather".into(),
        },
    );
    let nets = assign(BENCH_2, JobChoice::MendingNets);
    let study = assign(BENCH_1, research("PLA-2d"));
    let board = build_use("PLA-2c.People");
    let shelf = HomeAction::PlaceShelf { plot: PlotId(0) };
    let groups = in_groups(vec![
        ask.clone(),
        nets.clone(),
        board.clone(),
        study.clone(),
        shelf.clone(),
    ]);
    let expected = [
        (Group::Shelves, vec![shelf]),
        (Group::Uses, vec![board]),
        (Group::Questions, vec![ask]),
        (Group::OtherWork, vec![nets, study]),
    ];
    assert_eq!(groups, BTreeMap::from(expected));
}

#[test]
fn no_use_is_refused_that_would_bring_its_aim() {
    IN_FEW_MONTHS.assert_none_of(Kind::RefusedUse);
}

#[test]
fn no_question_comes_too_late() {
    IN_FEW_MONTHS.assert_none_of(Kind::LateQuestion);
}

#[test]
fn the_other_kinds_of_case_are_as_many_as_their_ceilings() {
    let complaints = CEILINGS.map(|(kind, ceiling)| IN_FEW_MONTHS.complaint(kind, ceiling));
    let complaints: Vec<_> = complaints.into_iter().flatten().collect();
    assert!(complaints.is_empty(), "{}", complaints.join("\n"));
}

#[test]
fn the_steps_that_lose_an_aim_are_as_many_as_known() {
    let counts = Cost::ALL.map(|cost| (cost, IN_FEW_MONTHS.left_out.count(cost)));
    assert_eq!(counts, COSTLY_STEPS);
}

#[test]
#[ignore = "takes minutes"]
fn no_use_is_refused_and_no_question_comes_too_late_in_many_months() {
    let found = search(MANY_MONTHS);
    found.assert_none_of(Kind::RefusedUse);
    found.assert_none_of(Kind::LateQuestion);
}

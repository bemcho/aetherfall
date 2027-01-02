//! The Covenant: what a built use does in the slice's terms, the Say and the Quiet Say that build
//! one, and the lamp.

use crate::{
    command::{HomeEvent, HomeRefusal, Prompt},
    data::{CovenantRules, FreeUseRules, HomeData, MarkRules, TrustRules, WeighRules},
    ledger::{
        BuiltUse, Covenant, DiscoveryState, EchoState, HomeState, Job, Ledger, QuietSay, Rider,
        TallyLine, TrialManner, Weighing,
    },
    measures::{self, BuildFrom, Cause, TrustReason},
    purse,
    tender::{self, TenderOption},
    trial,
    weighing::{ResultName, WeighingReport, aether_home, dissent_to, notes_earned},
};
use af_cards::use_row::{Area, Discount, DiscountTarget, Effect, Field, Measure, Use};
use af_sim::{
    fixed::{Aether60, aether},
    ids::Faction,
};

/// What a use row moves in the slice (V2 L3420 to L3426, C8): Hearth and Guard changes, the
/// Aether gleaned per day, whether the Bench jobs take their `tables` lengths and what comes off
/// a study's Aether.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SliceEffect {
    pub measures: Vec<(Measure, i32)>,
    pub glean_per_day: i32,
    pub bench_cut: bool,
    pub study_discounts: Vec<StudyDiscount>,
}

/// What a use takes off the Aether of a study, a research or a question, of its fields and tiers.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StudyDiscount {
    pub fields: Vec<Field>,
    pub tiers: Vec<u8>,
    pub amount: Discount,
}

impl SliceEffect {
    /// What a study of `field` and `tier` costs once this use has taken its share off `price`.
    pub fn study_price(&self, field: Field, tier: u8, price: Aether60) -> Aether60 {
        self.study_discounts
            .iter()
            .filter(|discount| discount.covers(field, tier))
            .fold(price, |price, discount| discount.taken_off(price))
    }
}

impl StudyDiscount {
    fn covers(&self, field: Field, tier: u8) -> bool {
        self.fields.contains(&field) && self.tiers.contains(&tier)
    }

    fn taken_off(&self, price: Aether60) -> Aether60 {
        match self.amount {
            Discount::Percent(percent) => {
                price * Aether60::from(100_u8.saturating_sub(percent)) / 100
            }
            Discount::Flat(off) => (price - aether(off.into())).max(0),
        }
    }
}

/// Reads `row` in the slice's terms; a use built from the button gains less (F6).
pub fn slice_effect(row: &Use, from: BuildFrom, rules: &FreeUseRules) -> SliceEffect {
    SliceEffect {
        measures: slice_measures(row, from, rules),
        glean_per_day: glean_per_day(row),
        bench_cut: row
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::BenchDayDiscount { .. })),
        study_discounts: study_discounts(row),
    }
}

/// The row's lasting discounts on research; the slice has no timed one.
fn study_discounts(row: &Use) -> Vec<StudyDiscount> {
    row.effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::AetherDiscount {
                target: DiscountTarget::Research { fields, tiers },
                amount,
                days: None,
            } => Some(StudyDiscount {
                fields: fields.clone(),
                tiers: tiers.clone(),
                amount: *amount,
            }),
            _ => None,
        })
        .collect()
}

/// The Aether a study of `field` and `tier` costs once every built use has taken its share off.
pub(crate) fn discounted(
    state: &HomeState,
    data: &HomeData,
    field: Field,
    tier: u8,
    price: Aether60,
) -> Aether60 {
    built_effects(state, data).fold(price, |price, effect| {
        effect.study_price(field, tier, price)
    })
}

/// Whether Season Tables is in effect: some built use cuts the Bench jobs' lengths, whatever it
/// was built from (V2 L1546, L3420 to L3426). The one definition of it (HA 3.9).
pub fn tables_in_effect(state: &HomeState, data: &HomeData) -> bool {
    built_effects(state, data).any(|effect| effect.bench_cut)
}

/// The slice effect of every use in `ledger.built`, in build order.
pub(crate) fn built_effects(
    state: &HomeState,
    data: &HomeData,
) -> impl Iterator<Item = SliceEffect> {
    state
        .ledger
        .built
        .iter()
        .map(move |built| built_effect(built, data))
}

/// Loading validates every use id against the tree (HA 4.1), so a missing row is a broken ledger.
pub(crate) fn built_effect(built: &BuiltUse, data: &HomeData) -> SliceEffect {
    let row = data
        .use_row(&built.use_id)
        .unwrap_or_else(|| panic!("built use {} is not in the tree", built.use_id));
    slice_effect(row, built.from, &data.free_use)
}

fn slice_measures(row: &Use, from: BuildFrom, rules: &FreeUseRules) -> Vec<(Measure, i32)> {
    row.measures
        .iter()
        .filter(|(measure, _, _)| moves_in_the_slice(*measure))
        .map(|&(measure, change, _)| (measure, built_change(change, from, rules)))
        .filter(|&(_, change)| change != 0)
        .collect()
}

fn moves_in_the_slice(measure: Measure) -> bool {
    matches!(measure, Measure::Hearth | Measure::Guard)
}

/// A button build divides each gain, rounding down, and keeps each loss whole.
fn built_change(change: i32, from: BuildFrom, rules: &FreeUseRules) -> i32 {
    match from {
        BuildFrom::Button if change > 0 => change / rules.later_gain_divisor,
        _ => change,
    }
}

fn glean_per_day(row: &Use) -> i32 {
    row.effects
        .iter()
        .map(|effect| match effect {
            Effect::GleanPerDay { aether, .. } => *aether,
            _ => 0,
        })
        .sum()
}

/// One Trust change the Say makes; `say_at_dawn` applies it through `measures::move_trust`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TrustMove {
    pub faction: Faction,
    pub delta: i32,
    pub reason: TrustReason,
}

/// Within each group of Say moves, and among the kept-covenant moves, Tidewardens comes before
/// Ironcrown.
const SAY_FACTION_ORDER: [Faction; 2] = [Faction::Tidewardens, Faction::Ironcrown];

/// The Trust moves of the Say, in the order they apply (the order is binding, as the hash depends
/// on it): the result moves (V2 L2093, owner call V2 16.1 #7), then the set-down moves (V2 L583),
/// then the moves for the covenant's area (V2 L2090, owner call F8), favoured before wary. Moves
/// of 0 are left out.
pub fn say_trust_moves(
    result: ResultName,
    winner: Option<Faction>,
    area: Area,
    rider: Option<Rider>,
    rules: &TrustRules,
) -> Vec<TrustMove> {
    result_moves(result, winner, rider, rules)
        .into_iter()
        .chain(set_down_moves(result, rules))
        .chain(area_moves(area, rules))
        .filter(|trust_move| trust_move.delta != 0)
        .collect()
}

/// The winner gains, the loser loses (or loses the rider's amount); a draw moves none (H25).
fn result_moves(
    result: ResultName,
    winner: Option<Faction>,
    rider: Option<Rider>,
    rules: &TrustRules,
) -> Vec<TrustMove> {
    let Some(winner) = winner.filter(|_| result != ResultName::Unweighed) else {
        return Vec::new();
    };
    let loser_delta = match rider {
        Some(Rider::Shorten) => rules.loser_with_rider,
        None => rules.loser,
    };
    SAY_FACTION_ORDER
        .into_iter()
        .map(|faction| {
            if faction == winner {
                trust_move(faction, rules.winner, TrustReason::ResultWin)
            } else {
                trust_move(faction, loser_delta, TrustReason::ResultLoss)
            }
        })
        .collect()
}

/// A set-down match moves both factions' Trust by the same amount (V2 L583).
fn set_down_moves(result: ResultName, rules: &TrustRules) -> Vec<TrustMove> {
    if result != ResultName::SetDown {
        return Vec::new();
    }
    SAY_FACTION_ORDER
        .into_iter()
        .map(|faction| trust_move(faction, rules.set_down_both, TrustReason::SetDown))
        .collect()
}

/// The factions that favour `area`, then those wary of it, each read from the data table.
fn area_moves(area: Area, rules: &TrustRules) -> Vec<TrustMove> {
    let favoured = factions_paired_with(area, &rules.favours)
        .map(|faction| trust_move(faction, rules.area_favoured, TrustReason::AreaFavoured));
    let wary = factions_paired_with(area, &rules.wary)
        .map(|faction| trust_move(faction, rules.area_wary, TrustReason::AreaWary));
    favoured.chain(wary).collect()
}

/// The factions, in Say order, that `table` pairs with `area`.
fn factions_paired_with(area: Area, table: &[(Faction, Area)]) -> impl Iterator<Item = Faction> {
    SAY_FACTION_ORDER
        .into_iter()
        .filter(move |&faction| table.contains(&(faction, area)))
}

fn trust_move(faction: Faction, delta: i32, reason: TrustReason) -> TrustMove {
    TrustMove {
        faction,
        delta,
        reason,
    }
}

/// The Say holder and the named area: the winner's Tender, or the finder's (index 0) on a draw
/// (R75, C19).
pub fn say_area(w: &Weighing) -> (Faction, Area) {
    let winner = w.report.as_ref().and_then(|report| report.winner);
    let tender = w
        .tenders
        .iter()
        .find(|tender| Some(tender.faction) == winner)
        .unwrap_or(&w.tenders[0]);
    (tender.faction, tender.area)
}

/// One step of the Say. Each reads what it needs from the ledger, so no step passes values on.
type SayStep = fn(&mut HomeState, &HomeData, &mut Vec<HomeEvent>);

/// The Say in V2 14.2's order (V2 L1569, R77, R78). The order is binding: the hash and the
/// events depend on it (HA 3.9).
pub(crate) const SAY_STEPS: &[SayStep] = &[
    read_say,
    build_say_use,
    move_board,
    set_mark,
    write_tally,
    move_say_trust,
    bank_hold,
    free_benches,
    unlock_fast,
    open_say,
];

/// Runs the Say at the dawn after the Weighing, once its report is recorded. The covenant it
/// writes keeps it from running again, whatever is reloaded or re-sent.
pub(crate) fn say_at_dawn(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    if !say_is_due(state, data) {
        return;
    }
    for step in SAY_STEPS {
        step(state, data, events);
    }
}

fn say_is_due(state: &HomeState, data: &HomeData) -> bool {
    let ledger = &state.ledger;
    ledger.day == data.tender.weighing_day + 1
        && ledger
            .weighing
            .as_ref()
            .is_some_and(|weighing| weighing.report.is_some())
        && ledger.covenant.is_none()
}

fn read_say(state: &mut HomeState, _data: &HomeData, events: &mut Vec<HomeEvent>) {
    let (_, area) = say_area(say_weighing(state));
    let holder = say_report(state).winner;
    events.push(HomeEvent::SayRead { holder, area });
}

/// Builds the named use, covenants the discovery and lights the lamp (R74, R75, R67, H25).
fn build_say_use(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    let covenant = covenant_begun_today(state, data);
    build_by_say(state, events, &covenant.discovery, &covenant.use_id);
    state.ledger.covenant = Some(covenant);
}

/// Builds `use_id` by a Say, today, and covenants its discovery.
fn build_by_say(state: &mut HomeState, events: &mut Vec<HomeEvent>, discovery: &str, use_id: &str) {
    state.ledger.built.push(BuiltUse {
        use_id: use_id.to_owned(),
        from: BuildFrom::Say,
        day: state.ledger.day,
    });
    state
        .ledger
        .discoveries
        .insert(discovery.to_owned(), DiscoveryState::Covenanted);
    events.push(HomeEvent::UseBuilt {
        use_id: use_id.to_owned(),
        from: BuildFrom::Say,
    });
}

/// The covenant the Say begins today, its lamp lit with every ring (V2 14.2's fourth item).
fn covenant_begun_today(state: &HomeState, data: &HomeData) -> Covenant {
    let weighing = say_weighing(state);
    let result = say_result(state);
    let (holder, area) = say_area(weighing);
    let discovery = weighing.tenders[0].discovery.clone();
    let rider = say_rider(result, &data.covenant);
    let length_days = lamp_length(rider, &data.covenant);
    Covenant {
        use_id: say_use_id(data, &discovery, area),
        discovery,
        area,
        say_holder: holder,
        first_holders: first_holders(holder, data.tender.finder),
        day_begun: state.ledger.day,
        length_days,
        rider,
        breached: false,
        weighed: result != ResultName::Unweighed,
        rings_left: length_days,
        out: false,
    }
}

/// Shorten rides a Weighed close and a draw whoever lost; otherwise the data's default (R74, R75).
fn say_rider(result: ResultName, rules: &CovenantRules) -> Option<Rider> {
    match result {
        ResultName::WeighedClose | ResultName::Unweighed => Some(Rider::Shorten),
        _ => rules.default_rider,
    }
}

fn lamp_length(rider: Option<Rider>, rules: &CovenantRules) -> u16 {
    match rider {
        Some(Rider::Shorten) => rules.shorten_days,
        None => rules.length_days,
    }
}

/// The holder, and the finder too when the rival holds the Say (R67, V2 L1545).
fn first_holders(holder: Faction, finder: Faction) -> Vec<Faction> {
    if holder == finder {
        vec![holder]
    } else {
        vec![holder, finder]
    }
}

/// Loading validates the tree (HA 4.1) and a Tender names one of its uses, so a missing row is a
/// broken ledger.
fn say_use_id(data: &HomeData, discovery: &str, area: Area) -> String {
    data.area_use(discovery, area)
        .map(|row| row.id.clone())
        .unwrap_or_else(|| panic!("{discovery} has no use for {area:?}"))
}

/// The covenant use moves the board in full on covenant day 1 (R80).
fn move_board(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    let use_id = say_covenant(state).use_id.clone();
    move_board_for(state, data, events, &use_id, BuildFrom::Say);
}

/// Applies the slice's measure changes of `use_id` built from `from`, in the row's order.
fn move_board_for(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    use_id: &str,
    from: BuildFrom,
) {
    let row = tree_row(data, use_id);
    for (measure, delta) in slice_effect(row, from, &data.free_use).measures {
        let cause = Cause::Use {
            use_id: use_id.to_string(),
            from,
        };
        measures::change(state, data, events, measure, delta, cause);
    }
}

/// Sets the covenant use's Mark.
fn set_mark(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    let use_id = say_covenant(state).use_id.clone();
    set_mark_of(state, data, events, &use_id);
}

/// Sets the use's Mark when the slice keeps it, and queues the Echo for its Mark unless the
/// Echo's day is past (R84).
fn set_mark_of(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>, use_id: &str) {
    let Some(mark) = slice_mark(tree_row(data, use_id), &data.mark) else {
        return;
    };
    let today = state.ledger.day;
    if mark == data.echo.mark && data.echo.day >= today {
        // Today's dawn has already told its Echo, so a Mark set on that day is told at the next.
        let day = data.echo.day.max(today + 1);
        state.ledger.echo = EchoState::Queued { day };
    }
    state.ledger.marks.insert(mark.clone());
    events.push(HomeEvent::MarkSet { mark });
}

fn slice_mark(row: &Use, rules: &MarkRules) -> Option<String> {
    row.mark
        .clone()
        .filter(|mark| rules.slice_marks.contains(mark))
}

/// The Tally line, the Dissent and the Notes; none raises an event.
fn write_tally(state: &mut HomeState, data: &HomeData, _events: &mut Vec<HomeEvent>) {
    let line = tally_line(state);
    let report = say_report(state).clone();
    let ledger = &mut state.ledger;
    ledger.tally_line = Some(line);
    add_dissent(ledger, &report, &data.weighing);
    add_notes(ledger, &report, &data.weighing);
}

fn tally_line(state: &HomeState) -> TallyLine {
    let weighing = say_weighing(state);
    let report = say_report(state);
    TallyLine {
        day: weighing.day,
        discovery: weighing.tenders[0].discovery.clone(),
        tenders: weighing.tenders.clone(),
        result: say_result(state),
        standing: report.standing,
        say_holder: report.winner,
    }
}

fn add_dissent(ledger: &mut Ledger, report: &WeighingReport, rules: &WeighRules) {
    if let Some(faction) = dissent_to(report, rules) {
        ledger
            .dissents
            .set(faction, ledger.dissents.get(faction) + 1);
    }
}

fn add_notes(ledger: &mut Ledger, report: &WeighingReport, rules: &WeighRules) {
    for &(faction, field) in &rules.home_fields {
        *ledger.notes.entry((faction, field)).or_default() += notes_earned(report, faction, rules);
    }
}

/// The covenant's rider decides the loser's move, so a default Shorten reads as a Weighed close.
fn move_say_trust(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    let covenant = say_covenant(state);
    let moves = say_trust_moves(
        say_result(state),
        say_report(state).winner,
        covenant.area,
        covenant.rider,
        &data.trust,
    );
    for trust_move in moves {
        let TrustMove {
            faction,
            delta,
            reason,
        } = trust_move;
        measures::move_trust(state, data, events, faction, delta, reason);
    }
}

/// Banks the Aether the finder carries home, win or lose (R79).
fn bank_hold(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    let carried = aether_home(say_report(state), data.tender.finder, &data.weighing);
    let banked = aether(carried.into());
    state.ledger.aether += banked;
    events.push(HomeEvent::AetherBanked { aether: banked });
}

/// Both Benches may take a new job from today (V2 L1569). A running job is kept (H6): the event
/// means free to reassign, not idle.
fn free_benches(state: &mut HomeState, _data: &HomeData, events: &mut Vec<HomeEvent>) {
    for bench in &state.ledger.benches {
        events.push(HomeEvent::BenchFree { bench: bench.id });
    }
}

/// 3x is free from day 1 (owner, 02/01/2027). The mark stays, as it is part of every save's hash.
fn unlock_fast(state: &mut HomeState, _data: &HomeData, _events: &mut Vec<HomeEvent>) {
    state.ledger.fast_unlocked = true;
}

fn open_say(state: &mut HomeState, _data: &HomeData, events: &mut Vec<HomeEvent>) {
    state.ledger.prompts.push(Prompt::Say);
    events.push(HomeEvent::PromptOpened(Prompt::Say));
}

/// The proved findings that no Weighing takes: each is settled by a Quiet Say. A finding under an
/// open Tender card waits for its Tender.
pub(crate) fn quiet_findings<'a>(
    state: &'a HomeState,
    data: &'a HomeData,
) -> impl Iterator<Item = &'a str> {
    let under_the_tender_card = state.ledger.prompts.contains(&Prompt::Tender);
    tender::proved_topics(state, data).filter(move |_| !under_the_tender_card)
}

/// Opens the card of each such finding, at the first dawn after its proof.
pub(crate) fn open_quiet_say_at_dawn(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
) {
    let waiting: Vec<Prompt> = quiet_findings(state, data)
        .map(|discovery| Prompt::QuietSay {
            discovery: discovery.to_owned(),
        })
        .filter(|card| !state.ledger.prompts.contains(card))
        .collect();
    for card in waiting {
        state.ledger.prompts.push(card.clone());
        events.push(HomeEvent::PromptOpened(card));
    }
}

/// The finding the open quiet Say card asks an area for.
fn finding_asked_for(state: &HomeState) -> Option<&str> {
    state.ledger.prompts.iter().find_map(|prompt| match prompt {
        Prompt::QuietSay { discovery } => Some(discovery.as_str()),
        _ => None,
    })
}

/// The quiet Say card's columns, one for each use of its finding in the tree row's order; empty
/// with no card open.
pub fn quiet_options(state: &HomeState, data: &HomeData) -> Vec<TenderOption> {
    finding_asked_for(state)
        .map(|discovery| tender::options_of(data, discovery))
        .unwrap_or_default()
}

/// The rival's bid for a finding that no Weighing takes: `aether` if it is first used for `area`,
/// and nothing for any other use (owner 30/12/2026).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct QuietBid {
    pub faction: Faction,
    pub area: Area,
    pub aether: i32,
}

/// The bid an open Trial of `discovery` has drawn; none after a closed one.
pub fn quiet_bid(ledger: &Ledger, data: &HomeData, discovery: &str) -> Option<QuietBid> {
    match trial::manner_of(ledger, discovery) {
        TrialManner::Open => bid_after_an_open_trial(data, discovery),
        TrialManner::Closed => None,
    }
}

/// The bid that opening the Trial of `discovery` would draw; none for one that is no topic.
pub fn bid_after_an_open_trial(data: &HomeData, discovery: &str) -> Option<QuietBid> {
    data.jobs.research.topic(discovery).map(|topic| QuietBid {
        faction: data.tender.rival,
        area: topic.rival_names,
        aether: data.quiet_say.aether,
    })
}

/// The quiet Say that naming `area` today would make: `NotOffered` with no card open, or for an
/// area its finding has no use for.
fn quiet_say_naming(
    state: &HomeState,
    data: &HomeData,
    area: Area,
) -> Result<QuietSay, HomeRefusal> {
    let discovery = finding_asked_for(state).ok_or(HomeRefusal::NotOffered)?;
    let row = data
        .area_use(discovery, area)
        .ok_or(HomeRefusal::NotOffered)?;
    Ok(QuietSay {
        discovery: discovery.to_owned(),
        area,
        use_id: row.id.clone(),
        day: state.ledger.day,
        bid: quiet_bid(&state.ledger, data, discovery).map(|bid| bid.area),
    })
}

/// Why the open quiet Say cannot name `area`, if it cannot.
pub(crate) fn check_quiet_say(
    state: &HomeState,
    data: &HomeData,
    area: Area,
) -> Result<(), HomeRefusal> {
    quiet_say_naming(state, data, area).map(drop)
}

/// A Quiet Say (V2 L402, L1975, L2055): the named use is built at its full Say gains and the
/// dividend is paid, once, unless the use refuses the rival's bid. No Trust moves and nobody holds
/// the Say.
pub(crate) fn name_quiet_area(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    area: Area,
) -> Result<(), HomeRefusal> {
    let quiet = quiet_say_naming(state, data, area)?;
    events.push(HomeEvent::QuietSayNamed {
        discovery: quiet.discovery.clone(),
        area,
    });
    close_quiet_say(state, &quiet);
    build_by_say(state, events, &quiet.discovery, &quiet.use_id);
    move_board_for(state, data, events, &quiet.use_id, BuildFrom::Say);
    set_mark_of(state, data, events, &quiet.use_id);
    if !quiet.refuses_the_bid() {
        pay_quiet_dividend(state, data, events);
    }
    Ok(())
}

/// Closes the card and keeps the quiet Say on record.
fn close_quiet_say(state: &mut HomeState, quiet: &QuietSay) {
    state.ledger.prompts.retain(
        |prompt| !matches!(prompt, Prompt::QuietSay { discovery } if *discovery == quiet.discovery),
    );
    state.ledger.quiet_says.push(quiet.clone());
}

fn pay_quiet_dividend(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    let dividend = aether(data.quiet_say.aether.into());
    state.ledger.aether += dividend;
    events.push(HomeEvent::AetherBanked { aether: dividend });
}

/// Burns one ring of a lit lamp at each dawn from `burn_from_day`; the last ring puts it out
/// (C7; HA 3.15, dawn item 5).
pub(crate) fn burn_at_dawn(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    if state.ledger.day < data.covenant.burn_from_day {
        return;
    }
    let Some(lamp) = lit_covenant(state) else {
        return;
    };
    lamp.rings_left -= 1;
    let left = lamp.rings_left;
    events.push(HomeEvent::RingBurned { left });
    if left == 0 {
        lamp_out(state, data, events);
    }
}

/// The covenant whose lamp still burns. A lit lamp has a ring left: `lamp_out` runs at zero.
fn lit_covenant(state: &mut HomeState) -> Option<&mut Covenant> {
    state
        .ledger
        .covenant
        .as_mut()
        .filter(|covenant| !covenant.out)
}

/// Puts the lamp out, then frees the discovery, pays the kept-covenant Trust and opens the free
/// use, in that order (HA 3.9). The only code that sets `Covenant::out`.
pub(crate) fn lamp_out(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    put_out_the_lamp(state, events);
    free_the_discovery(state);
    pay_kept_covenant_trust(state, data, events);
    open_free_use(state, events);
}

fn put_out_the_lamp(state: &mut HomeState, events: &mut Vec<HomeEvent>) {
    let covenant = state
        .ledger
        .covenant
        .as_mut()
        .expect("only a covenant's lamp goes out");
    covenant.out = true;
    events.push(HomeEvent::LampOut);
}

/// The covenanted discovery is free to all once its lamp is out (V2 L1668, L1999).
fn free_the_discovery(state: &mut HomeState) {
    let discovery = say_covenant(state).discovery.clone();
    state
        .ledger
        .discoveries
        .insert(discovery, DiscoveryState::Free);
}

/// A covenant decided by a Weighing and never breached pays each faction that did not hold it
/// first, Tidewardens before Ironcrown (V2 L1975, L1995; H26; owner call F2).
fn pay_kept_covenant_trust(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    let payees = kept_covenant_payees(say_covenant(state));
    let delta = data.trust.kept_covenant;
    for faction in payees {
        measures::move_trust(
            state,
            data,
            events,
            faction,
            delta,
            TrustReason::KeptCovenant,
        );
    }
}

fn kept_covenant_payees(covenant: &Covenant) -> Vec<Faction> {
    if !covenant.weighed || covenant.breached {
        return vec![];
    }
    SAY_FACTION_ORDER
        .into_iter()
        .filter(|faction| !covenant.first_holders.contains(faction))
        .collect()
}

/// The free-use buttons open with the lamp out; the prompt does not stop the clock (H23).
fn open_free_use(state: &mut HomeState, events: &mut Vec<HomeEvent>) {
    state.ledger.prompts.push(Prompt::FreeUse);
    events.push(HomeEvent::PromptOpened(Prompt::FreeUse));
}

/// Fires the Echo queued for today, whether or not the lamp is lit: its measure moves with
/// `Cause::Echo` and `Prompt::Echo` opens without holding the clock (V2 L1548; HA 3.9, 3.15
/// dawn item 2, last).
pub(crate) fn echo_at_dawn(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    if !echo_is_due_today(&state.ledger) {
        return;
    }
    let echo = &data.echo;
    measures::change(state, data, events, echo.measure, echo.delta, Cause::Echo);
    state.ledger.echo = EchoState::Fired;
    events.push(HomeEvent::EchoFired);
    state.ledger.prompts.push(Prompt::Echo);
    events.push(HomeEvent::PromptOpened(Prompt::Echo));
}

fn echo_is_due_today(ledger: &Ledger) -> bool {
    ledger.echo == EchoState::Queued { day: ledger.day }
}

/// A free-use button: a locked use not yet built, its price and what it would do (HA 3.9).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct UseButton {
    pub use_id: String,
    pub price: Aether60,
    pub readied: bool,
    pub effect: SliceEffect,
}

/// Once the lamp is out, one button per locked use not yet built, in the tree row's order: free
/// if a Bench readied it, `free_use.button_aether` otherwise, at the button's gains (V2 L1550, F6).
pub fn buttons(state: &HomeState, data: &HomeData) -> Vec<UseButton> {
    if !lamp_is_out(state) {
        return vec![];
    }
    locked_uses(state, data)
        .filter(|row| !is_built(&state.ledger, &row.id))
        .map(|row| UseButton {
            use_id: row.id.clone(),
            price: button_price(state, data, &row.id),
            readied: state.ledger.readied.contains(&row.id),
            effect: slice_effect(row, BuildFrom::Button, &data.free_use),
        })
        .collect()
}

/// Refuses a button build: `NotBuildable` unless the lamp is out and `use_id` is a locked use,
/// then `AlreadyBuilt`, then `NotEnoughAether` (H11).
pub(crate) fn check_build_use(
    state: &HomeState,
    data: &HomeData,
    use_id: &str,
) -> Result<(), HomeRefusal> {
    if !lamp_is_out(state) || !locked_uses(state, data).any(|row| row.id == use_id) {
        return Err(HomeRefusal::NotBuildable);
    }
    if is_built(&state.ledger, use_id) {
        return Err(HomeRefusal::AlreadyBuilt);
    }
    if button_price(state, data, use_id) > state.ledger.aether {
        return Err(HomeRefusal::NotEnoughAether);
    }
    Ok(())
}

/// Builds a locked use from its button: pays, records it, moves the board at once, releases the
/// Benches readying it and closes the free use when no button is left. It sets no Mark and queues
/// no Echo (V2 L545, L2026); its glean and bench cut act through `ledger.built` (H28, H20).
pub(crate) fn build_use(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    use_id: &str,
) -> Result<(), HomeRefusal> {
    check_build_use(state, data, use_id)?;
    let price = button_price(state, data, use_id);
    purse::pay(state, price)?;
    state.ledger.built.push(BuiltUse {
        use_id: use_id.to_string(),
        from: BuildFrom::Button,
        day: state.ledger.day,
    });
    move_board_for(state, data, events, use_id, BuildFrom::Button);
    drop_ready_projects(state, events, use_id);
    events.push(HomeEvent::UseBuilt {
        use_id: use_id.to_string(),
        from: BuildFrom::Button,
    });
    close_free_use_when_no_button_is_left(state, data);
    Ok(())
}

fn lamp_is_out(state: &HomeState) -> bool {
    state
        .ledger
        .covenant
        .as_ref()
        .is_some_and(|covenant| covenant.out)
}

/// The covenanted discovery's uses other than the covenant's own, in the tree row's order (H7);
/// none without a covenant. The one read behind the Ready a use offers and the free-use buttons.
pub(crate) fn locked_uses<'a>(
    state: &'a HomeState,
    data: &'a HomeData,
) -> impl Iterator<Item = &'a Use> {
    state.ledger.covenant.iter().flat_map(move |covenant| {
        data.entry(&covenant.discovery)
            .expect("validated covenant discovery")
            .uses
            .iter()
            .filter(move |row| row.id != covenant.use_id)
    })
}

fn is_built(ledger: &Ledger, use_id: &str) -> bool {
    ledger.built.iter().any(|built| built.use_id == use_id)
}

/// A readied use is free; any other costs the button price (V2 L1550, L1606).
fn button_price(state: &HomeState, data: &HomeData, use_id: &str) -> Aether60 {
    if state.ledger.readied.contains(use_id) {
        return 0;
    }
    aether(data.free_use.button_aether.into())
}

/// Removes every Ready a use project for `use_id`, running or paused; a Bench that held one is
/// free. The bench-days are not refunded (HA 3.6).
fn drop_ready_projects(state: &mut HomeState, events: &mut Vec<HomeEvent>, use_id: &str) {
    let readying = |job: &Job| matches!(job, Job::ReadyUse { use_id: id } if id == use_id);
    let dropped: Vec<_> = state
        .ledger
        .projects
        .extract_if(.., |_, project| readying(&project.job))
        .filter_map(|(_, project)| project.bench)
        .collect();
    for bench in dropped {
        state.ledger.benches[usize::from(bench.0)].project = None;
        events.push(HomeEvent::BenchFree { bench });
    }
}

/// `Prompt::FreeUse` cannot be dismissed: it closes once every locked use stands (HA 3.14).
fn close_free_use_when_no_button_is_left(state: &mut HomeState, data: &HomeData) {
    if buttons(state, data).is_empty() {
        state
            .ledger
            .prompts
            .retain(|prompt| *prompt != Prompt::FreeUse);
    }
}

/// At the dawn of day `month_days + 1`, after the ring burn: a lamp still lit goes out, then
/// "Close the Month" opens and holds the clock (V2 L1578; HA 3.9, 3.15 dawn item 5). Without a
/// covenant only the prompt opens.
pub(crate) fn close_at_dawn(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    if state.ledger.day != close_day(data) {
        return;
    }
    if lit_covenant(state).is_some() {
        lamp_out(state, data, events);
    }
    state.ledger.prompts.push(Prompt::Close);
    events.push(HomeEvent::PromptOpened(Prompt::Close));
}

/// The day whose dawn closes the Month: the one after the last (V2 L1578).
fn close_day(data: &HomeData) -> crate::time::Day {
    data.clock.month_days + 1
}

/// "Close the Month" is offered only while its prompt is open (HA 3.9), and waits for a finding
/// that still asks for its use.
pub(crate) fn check_close(state: &HomeState) -> Result<(), HomeRefusal> {
    if !state.ledger.prompts.contains(&Prompt::Close) {
        return Err(HomeRefusal::NotOffered);
    }
    if finding_asked_for(state).is_some() {
        return Err(HomeRefusal::Blocked);
    }
    Ok(())
}

/// Closes the Month for good: the free use and the close prompt go and the clock never moves
/// again (HA 3.9, 3.15 step 1).
pub(crate) fn close_month(state: &mut HomeState, events: &mut Vec<HomeEvent>) {
    state.ledger.closed = true;
    state
        .ledger
        .prompts
        .retain(|prompt| !matches!(prompt, Prompt::FreeUse | Prompt::Close));
    events.push(HomeEvent::MonthClosed);
}

/// `say_at_dawn`'s guard has checked that the Weighing and its report are recorded.
fn say_weighing(state: &HomeState) -> &Weighing {
    state
        .ledger
        .weighing
        .as_ref()
        .expect("the Say runs only after a recorded Weighing")
}

fn say_report(state: &HomeState) -> &WeighingReport {
    say_weighing(state)
        .report
        .as_ref()
        .expect("the Say runs only after a recorded report")
}

/// Recording the report names its result in the same command (M12).
fn say_result(state: &HomeState) -> ResultName {
    say_weighing(state)
        .result
        .expect("a recorded report has its result")
}

/// `build_say_use` writes the covenant before any step that reads it.
fn say_covenant(state: &HomeState) -> &Covenant {
    state
        .ledger
        .covenant
        .as_ref()
        .expect("the Say has begun the covenant")
}

/// Loading validates every use id the ledger holds (HA 3.16), so a missing row is a broken
/// ledger.
fn tree_row<'a>(data: &'a HomeData, use_id: &str) -> &'a Use {
    data.use_row(use_id)
        .unwrap_or_else(|| panic!("use {use_id} is not in the tree"))
}

/// A fresh home whose ledger lists `built` as built on day 16.
#[cfg(test)]
pub(crate) fn state_with_built(built: &[(&str, BuildFrom)]) -> HomeState {
    let mut state = crate::testkit::state_of(&crate::testkit::home());
    for &(use_id, from) in built {
        state.ledger.built.push(BuiltUse {
            use_id: use_id.to_string(),
            from,
            day: 16,
        });
    }
    state
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{command::HomeAction, ids::BenchId, sim::HomeSim, testkit, weighing::result_name};
    use Faction::{Ironcrown as Ir, Tidewardens as Tw};
    use Measure::{Guard, Hearth};
    use TrustReason::*;

    fn row(id: &str) -> Use {
        HomeData::builtin().unwrap().use_row(id).unwrap().clone()
    }

    #[test]
    fn the_three_uses_named_by_the_say_move_the_slice_as_v2_writes() {
        let fu = &HomeData::builtin().unwrap().free_use;
        assert_eq!(
            slice_effect(&row("PLA-2c.People"), BuildFrom::Say, fu),
            SliceEffect {
                measures: vec![(Hearth, 3), (Guard, -1)],
                glean_per_day: 3,
                bench_cut: false,
                study_discounts: vec![]
            }
        );
        assert_eq!(
            slice_effect(&row("PLA-2c.Planet"), BuildFrom::Say, fu),
            SliceEffect {
                measures: vec![(Guard, 2), (Hearth, -1)],
                glean_per_day: -2,
                bench_cut: false,
                study_discounts: vec![]
            }
        );
        assert_eq!(
            slice_effect(&row("PLA-2c.Science"), BuildFrom::Say, fu),
            SliceEffect {
                measures: vec![(Guard, 1)],
                glean_per_day: 0,
                bench_cut: true,
                study_discounts: vec![]
            }
        );
    }

    #[test]
    fn a_button_build_halves_gains_and_keeps_losses() {
        let fu = &HomeData::builtin().unwrap().free_use;
        assert_eq!(
            slice_effect(&row("PLA-2c.People"), BuildFrom::Button, fu).measures,
            vec![(Hearth, 1), (Guard, -1)]
        );
        assert_eq!(
            slice_effect(&row("PLA-2c.Planet"), BuildFrom::Button, fu).measures,
            vec![(Guard, 1), (Hearth, -1)]
        );
        assert_eq!(
            slice_effect(&row("PLA-2c.Science"), BuildFrom::Button, fu),
            SliceEffect {
                measures: vec![],
                glean_per_day: 0,
                bench_cut: true,
                study_discounts: vec![]
            }
        );
    }

    #[test]
    fn season_tables_is_in_effect_only_once_built() {
        let d = HomeData::builtin().unwrap();
        assert!(!tables_in_effect(&state_with_built(&[]), &d));
        assert!(!tables_in_effect(
            &state_with_built(&[("PLA-2c.People", BuildFrom::Say)]),
            &d
        ));
        assert!(tables_in_effect(
            &state_with_built(&[("PLA-2c.Science", BuildFrom::Say)]),
            &d
        ));
        assert!(tables_in_effect(
            &state_with_built(&[("PLA-2c.Science", BuildFrom::Button)]),
            &d
        ));
    }

    fn rules() -> TrustRules {
        HomeData::builtin().unwrap().trust
    }

    fn moved(faction: Faction, delta: i32, reason: TrustReason) -> TrustMove {
        TrustMove {
            faction,
            delta,
            reason,
        }
    }

    #[test]
    fn a_carried_people_say_moves_only_the_result() {
        // Nobody favours or is wary of People (V2 L4190).
        assert_eq!(
            say_trust_moves(ResultName::Carried, Some(Tw), Area::People, None, &rules()),
            vec![moved(Tw, 1, ResultWin), moved(Ir, -1, ResultLoss)]
        );
    }

    #[test]
    fn a_planet_say_gives_the_tidewardens_2_more() {
        assert_eq!(
            say_trust_moves(ResultName::Carried, Some(Tw), Area::Planet, None, &rules()),
            vec![
                moved(Tw, 1, ResultWin),
                moved(Ir, -1, ResultLoss),
                moved(Tw, 2, AreaFavoured)
            ]
        );
    }

    #[test]
    fn set_down_adds_1_to_both_on_top_of_the_result() {
        assert_eq!(
            say_trust_moves(ResultName::SetDown, Some(Tw), Area::Planet, None, &rules()),
            vec![
                moved(Tw, 1, ResultWin),
                moved(Ir, -1, ResultLoss),
                moved(Tw, 1, SetDown),
                moved(Ir, 1, SetDown),
                moved(Tw, 2, AreaFavoured)
            ]
        );
    }

    #[test]
    fn a_loser_with_the_shorten_rider_loses_no_trust() {
        assert_eq!(
            say_trust_moves(
                ResultName::WeighedClose,
                Some(Ir),
                Area::People,
                Some(Rider::Shorten),
                &rules()
            ),
            vec![moved(Ir, 1, ResultWin)]
        );
    }

    #[test]
    fn a_draw_moves_only_the_area() {
        assert_eq!(
            say_trust_moves(
                ResultName::Unweighed,
                None,
                Area::Planet,
                Some(Rider::Shorten),
                &rules()
            ),
            vec![moved(Tw, 2, AreaFavoured)]
        );
        assert_eq!(
            say_trust_moves(
                ResultName::Unweighed,
                None,
                Area::Science,
                Some(Rider::Shorten),
                &rules()
            ),
            vec![]
        );
    }

    /// A home at the gate with `area` filed, standing on day 16 with `report` and its result
    /// written into the Weighing, and nothing of the Say run yet.
    fn gate_state(area: Area, report: WeighingReport) -> (HomeState, HomeData) {
        let mut sim = testkit::home();
        testkit::to_gate(&mut sim, area);
        let data = sim.data().clone();
        let mut state = testkit::state_of(&sim);
        state.ledger.day = 16;
        let weighing = state.ledger.weighing.as_mut().unwrap();
        weighing.result = Some(result_name(&report, &data.weighing));
        weighing.report = Some(report);
        (state, data)
    }

    /// Runs the first `n` steps of the Say and returns their events.
    fn run_steps(state: &mut HomeState, data: &HomeData, n: usize) -> Vec<HomeEvent> {
        let mut events = vec![];
        for step in &SAY_STEPS[..n] {
            step(state, data, &mut events);
        }
        events
    }

    /// Runs step `n` (counted from 1) alone, on a state that has run the steps before it.
    fn run_step(state: &mut HomeState, data: &HomeData, n: usize) -> Vec<HomeEvent> {
        let mut events = vec![];
        SAY_STEPS[n - 1](state, data, &mut events);
        events
    }

    /// Runs the steps before step `n` (counted from 1), then returns the events of step `n` alone.
    fn events_of_step(state: &mut HomeState, data: &HomeData, n: usize) -> Vec<HomeEvent> {
        run_steps(state, data, n - 1);
        run_step(state, data, n)
    }

    #[test]
    fn read_say_names_the_winners_area_or_the_finders_on_a_draw() {
        let (mut s, d) = gate_state(Area::People, testkit::report_a());
        assert_eq!(
            run_steps(&mut s, &d, 1),
            vec![HomeEvent::SayRead {
                holder: Some(Tw),
                area: Area::People
            }]
        );
        let (mut s, d) = gate_state(Area::Planet, testkit::report_d());
        assert_eq!(
            run_steps(&mut s, &d, 1),
            vec![HomeEvent::SayRead {
                holder: None,
                area: Area::Planet
            }]
        );
    }

    #[test]
    fn build_say_use_writes_the_covenant_and_covenants_long_count() {
        // Ironcrown wins naming Science (the rival's answer to People, V2 L1541).
        let (mut s, d) = gate_state(Area::People, testkit::report_b());
        run_steps(&mut s, &d, 2);
        let c = s.ledger.covenant.clone().unwrap();
        assert_eq!(
            (
                c.use_id.as_str(),
                c.say_holder,
                c.first_holders.clone(),
                c.day_begun,
                c.rings_left,
                c.rider
            ),
            ("PLA-2c.Science", Ir, vec![Ir, Tw], 16, 30, None)
        );
        assert_eq!(
            s.ledger.built,
            vec![BuiltUse {
                use_id: "PLA-2c.Science".into(),
                from: BuildFrom::Say,
                day: 16
            }]
        );
        assert_eq!(s.ledger.discoveries["PLA-2c"], DiscoveryState::Covenanted);
    }

    #[test]
    fn move_board_applies_the_slice_lines_in_order() {
        // V2 L1546
        let (mut s, d) = gate_state(Area::People, testkit::report_a());
        let ev = run_steps(&mut s, &d, 3);
        assert_eq!(
            (s.ledger.measures.hearth, s.ledger.measures.guard),
            (58, 59)
        );
        assert_eq!(
            ev.iter()
                .filter(|e| matches!(e, HomeEvent::MeasureMoved(_)))
                .count(),
            2
        );
    }

    #[test]
    fn set_mark_queues_the_echo_only_for_open_almanac() {
        let (mut s, d) = gate_state(Area::People, testkit::report_a());
        let ev = events_of_step(&mut s, &d, 4);
        assert_eq!(
            ev,
            vec![HomeEvent::MarkSet {
                mark: "Open Almanac".into()
            }]
        );
        assert!(s.ledger.marks.contains("Open Almanac"));
        assert_eq!(s.ledger.echo, EchoState::Queued { day: 35 });

        // Planet's row carries "Storm Watch", which the slice does not keep (R84).
        let (mut s, d) = gate_state(Area::Planet, testkit::report_a());
        assert!(events_of_step(&mut s, &d, 4).is_empty());
        assert!(s.ledger.marks.is_empty());
        assert_eq!(s.ledger.echo, EchoState::NotQueued);
    }

    #[test]
    fn write_tally_records_the_dissent_the_notes_and_the_line() {
        let (mut s, d) = gate_state(Area::People, testkit::report_a());
        assert!(events_of_step(&mut s, &d, 5).is_empty());
        let l = &s.ledger;
        assert_eq!((l.dissents.tidewardens, l.dissents.ironcrown), (0, 1));
        assert_eq!(
            (l.notes[&(Tw, Field::PLA)], l.notes[&(Ir, Field::ENG)]),
            (3, 2)
        );
        let line = l.tally_line.clone().unwrap();
        assert_eq!((line.day, line.say_holder), (15, Some(Tw)));
    }

    #[test]
    fn move_say_trust_applies_say_trust_moves_in_order() {
        let (mut s, d) = gate_state(Area::Planet, testkit::report_a());
        let ev = events_of_step(&mut s, &d, 6);
        assert_eq!(
            (s.ledger.trust.tidewardens, s.ledger.trust.ironcrown),
            (53, 49)
        );
        let trust_moves: Vec<_> = ev
            .into_iter()
            .filter(|e| matches!(e, HomeEvent::TrustMoved { .. }))
            .collect();
        assert_eq!(
            trust_moves,
            [(Tw, 1), (Ir, -1), (Tw, 2)]
                .map(|(faction, delta)| HomeEvent::TrustMoved { faction, delta })
        );
    }

    #[test]
    fn bank_hold_banks_the_players_hold() {
        // Report A rings the bell with 410: capped at 300 (V2 L2052).
        let (mut s, d) = gate_state(Area::People, testkit::report_a());
        run_steps(&mut s, &d, 6);
        let before = s.ledger.aether;
        let ev = run_step(&mut s, &d, 7);
        assert_eq!(s.ledger.aether - before, aether(300));
        assert_eq!(
            ev,
            vec![HomeEvent::AetherBanked {
                aether: aether(300)
            }]
        );
    }

    #[test]
    fn free_benches_raises_bench_free_for_both_and_keeps_bench_2s_round() {
        let (mut s, d) = gate_state(Area::People, testkit::report_a());
        let round = s.ledger.benches[1].project;
        assert!(round.is_some(), "Bench 2 runs a nets round at the gate");
        let ev = events_of_step(&mut s, &d, 8);
        assert_eq!(
            ev,
            [BenchId(0), BenchId(1)].map(|bench| HomeEvent::BenchFree { bench })
        );
        assert_eq!(s.ledger.benches[1].project, round);
    }

    #[test]
    fn unlock_fast_and_open_say_end_the_say() {
        let (mut s, d) = gate_state(Area::People, testkit::report_a());
        let ev = run_steps(&mut s, &d, SAY_STEPS.len());
        assert_eq!(SAY_STEPS.len(), 10);
        assert!(s.ledger.fast_unlocked);
        assert_eq!(s.ledger.prompts.last(), Some(&Prompt::Say));
        assert_eq!(ev.last(), Some(&HomeEvent::PromptOpened(Prompt::Say)));
    }

    #[test]
    fn the_say_waits_for_its_day_and_its_report_and_runs_once() {
        let (mut s, d) = gate_state(Area::People, testkit::report_a());
        s.ledger.day = 15;
        let mut ev = vec![];
        say_at_dawn(&mut s, &d, &mut ev);
        assert!(ev.is_empty() && s.ledger.covenant.is_none());

        let (mut s, d) = gate_state(Area::People, testkit::report_a());
        s.ledger.weighing.as_mut().unwrap().report = None;
        say_at_dawn(&mut s, &d, &mut ev);
        assert!(ev.is_empty() && s.ledger.covenant.is_none());

        let (mut s, d) = gate_state(Area::People, testkit::report_a());
        say_at_dawn(&mut s, &d, &mut ev);
        let once = s.clone();
        ev.clear();
        say_at_dawn(&mut s, &d, &mut ev);
        assert!(ev.is_empty());
        assert_eq!(s, once);
    }

    #[test]
    fn the_wary_and_war_rows_come_from_data() {
        // Not reachable in the slice; proves the table is read, not hard-coded.
        assert_eq!(
            say_trust_moves(ResultName::Unweighed, None, Area::Horizon, None, &rules()),
            vec![moved(Tw, -2, AreaWary), moved(Ir, -2, AreaWary)]
        );
        assert_eq!(
            say_trust_moves(ResultName::Unweighed, None, Area::War, None, &rules()),
            vec![moved(Ir, 2, AreaFavoured)]
        );
    }

    /// A home after People's Say whose lamp has `rings` left on `day`. A state, not a sim, so
    /// later milestones' blocking events (day 19 on) cannot stop the tests.
    fn lit(rings: u16, day: crate::time::Day) -> HomeState {
        let (mut state, data) = gate_state(Area::People, testkit::report_a());
        say_at_dawn(&mut state, &data, &mut vec![]);
        state.ledger.covenant.as_mut().unwrap().rings_left = rings;
        state.ledger.day = day;
        state
    }

    #[test]
    fn no_ring_burns_on_day_16() {
        let d = HomeData::builtin().unwrap();
        let mut s = lit(30, 16);
        let mut ev = vec![];
        burn_at_dawn(&mut s, &d, &mut ev);
        assert_eq!((s.ledger.covenant.unwrap().rings_left, ev.len()), (30, 0));
    }

    #[test]
    fn a_shortened_lamp_goes_out_at_the_dawn_of_day_31() {
        let d = HomeData::builtin().unwrap();
        let mut s = lit(1, 31);
        let mut ev = vec![];
        burn_at_dawn(&mut s, &d, &mut ev);
        let c = s.ledger.covenant.unwrap();
        assert_eq!((c.rings_left, c.out), (0, true));
        // lamp_out's own events (M14) follow the burn.
        assert!(ev.starts_with(&[HomeEvent::RingBurned { left: 0 }, HomeEvent::LampOut]));
    }

    #[test]
    fn a_full_lamp_burns_its_last_ring_at_the_dawn_of_day_46() {
        let d = HomeData::builtin().unwrap();
        let mut s = lit(1, 46);
        let mut ev = vec![];
        burn_at_dawn(&mut s, &d, &mut ev);
        let c = s.ledger.covenant.unwrap();
        assert_eq!((c.rings_left, c.out), (0, true));
        // lamp_out's own events (M14) follow the burn.
        assert!(ev.starts_with(&[HomeEvent::RingBurned { left: 0 }, HomeEvent::LampOut]));
    }

    #[test]
    fn an_out_lamp_burns_nothing() {
        let d = HomeData::builtin().unwrap();
        let mut s = lit(0, 47);
        s.ledger.covenant.as_mut().unwrap().out = true;
        let mut ev = vec![];
        burn_at_dawn(&mut s, &d, &mut ev);
        let c = s.ledger.covenant.unwrap();
        assert_eq!((c.rings_left, c.out, ev.len()), (0, true, 0));
    }

    /// Runs `sim` to the dawn of `day` and returns the events of that dawn step. The event cards
    /// on the way, and one that this dawn opens, get their quiet answer.
    fn dawn_step_of(sim: &mut HomeSim, day: crate::time::Day) -> Vec<HomeEvent> {
        testkit::run_quietly_to_dawn(sim, day);
        let events = testkit::act_nothing(sim);
        testkit::answer_quietly(sim);
        events
    }

    /// A Science Say the Tidewardens win close: Shorten, so the lamp goes out at the dawn of 31.
    fn science_won_close_by_the_tidewardens() -> HomeSim {
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, Area::Science, testkit::close(Tw));
        sim
    }

    fn moves_trust(events: &[HomeEvent]) -> bool {
        events
            .iter()
            .any(|e| matches!(e, HomeEvent::TrustMoved { .. }))
    }

    #[test]
    fn the_last_ring_burns_at_the_dawn_of_31_with_shorten_and_46_without() {
        let mut a = science_won_close_by_the_tidewardens();
        testkit::run_quietly_to_dawn(&mut a, 31);
        assert_eq!(a.ledger().covenant.as_ref().unwrap().rings_left, 1);
        let ev = testkit::act_nothing(&mut a); // the dawn step of day 31
        assert!(ev.contains(&HomeEvent::LampOut));
        assert!(a.ledger().covenant.as_ref().unwrap().out);
        let mut b = testkit::home();
        testkit::to_covenant(&mut b, Area::Science, testkit::carried(Tw));
        testkit::run_quietly_to_dawn(&mut b, 46);
        assert!(!b.ledger().covenant.as_ref().unwrap().out);
        assert_eq!(b.ledger().covenant.as_ref().unwrap().rings_left, 1);
        let ev = testkit::act_nothing(&mut b); // the dawn step of day 46
        assert!(ev.contains(&HomeEvent::LampOut));
    }

    #[test]
    fn lamp_out_makes_long_count_free_and_opens_the_free_use_prompt() {
        let mut sim = science_won_close_by_the_tidewardens();
        let ev = dawn_step_of(&mut sim, 31);
        assert_eq!(sim.ledger().discoveries["PLA-2c"], DiscoveryState::Free);
        assert!(sim.ledger().prompts.contains(&Prompt::FreeUse));
        assert!(ev.contains(&HomeEvent::PromptOpened(Prompt::FreeUse)));
        assert!(!sim.blocked());
    }

    #[test]
    fn lamp_out_puts_out_pays_then_opens_in_that_order() {
        let mut sim = science_won_close_by_the_tidewardens();
        let ev = dawn_step_of(&mut sim, 31);
        let at = |wanted: &HomeEvent| ev.iter().position(|e| e == wanted).unwrap();
        let paid = HomeEvent::TrustMoved {
            faction: Ir,
            delta: 1,
        };
        assert!(at(&HomeEvent::LampOut) < at(&paid));
        assert!(at(&paid) < at(&HomeEvent::PromptOpened(Prompt::FreeUse)));
    }

    #[test]
    fn a_tidewarden_say_pays_ironcrown_one_trust_at_lamp_out_once() {
        // Ironcrown took the Rider (Trust +0 at the Say) and did not hold the covenant first.
        let mut sim = science_won_close_by_the_tidewardens();
        testkit::run_quietly_to_dawn(&mut sim, 31);
        let trust_before = sim.ledger().trust;
        testkit::act_nothing(&mut sim); // the dawn step of day 31
        assert_eq!(trust_before.ironcrown + 1, sim.ledger().trust.ironcrown); // V2 L1975; F2
        assert_eq!(trust_before.tidewardens, sim.ledger().trust.tidewardens);
        testkit::run_quietly_to_dawn(&mut sim, 46); // and not again
        assert_eq!(trust_before.ironcrown + 1, sim.ledger().trust.ironcrown);
    }

    #[test]
    fn an_ironcrown_say_pays_no_kept_covenant_trust() {
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, Area::People, testkit::close(Ir));
        assert_eq!(
            sim.ledger().covenant.as_ref().unwrap().first_holders,
            [Ir, Tw]
        );
        let ev = dawn_step_of(&mut sim, 31);
        assert!(ev.contains(&HomeEvent::LampOut));
        assert!(!moves_trust(&ev));
    }

    #[test]
    fn a_draw_lamp_out_pays_no_trust() {
        // A draw adopts the player's Tender (Science, filed by to_gate) with Shorten; weighed is
        // false (H25); Science queues no Echo.
        let mut sim = testkit::home();
        let draw = testkit::report(
            None,
            af_sim::outcome::EndReason::Timeout,
            (450, 450),
            (3, 2),
            (2, 3),
            (250, 300),
        );
        testkit::to_covenant(&mut sim, Area::Science, draw);
        let ev = dawn_step_of(&mut sim, 31);
        assert!(!moves_trust(&ev));
        assert!(ev.contains(&HomeEvent::LampOut));
    }

    #[test]
    fn a_breached_covenant_pays_no_kept_covenant_trust() {
        let mut covenant = science_won_close_by_the_tidewardens()
            .ledger()
            .covenant
            .clone()
            .unwrap();
        assert_eq!(kept_covenant_payees(&covenant), [Ir]);
        covenant.breached = true;
        assert!(kept_covenant_payees(&covenant).is_empty());
    }

    // M14 Task 4: the free-use buttons (T7).

    const PEOPLE: &str = "PLA-2c.People";
    const PLANET: &str = "PLA-2c.Planet";
    const SCIENCE: &str = "PLA-2c.Science";

    /// A Say for `area` the Tidewardens win close: Shorten, so the lamp goes out at the dawn of
    /// day 31. Returns right after that dawn step.
    fn lamp_out_on_day_31(area: Area) -> HomeSim {
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, area, testkit::close(Tw));
        dawn_step_of(&mut sim, 31);
        sim
    }

    fn ready(bench: u8, use_id: &str) -> crate::command::HomeAction {
        crate::command::HomeAction::Assign {
            bench: BenchId(bench),
            job: crate::jobs::JobChoice::ReadyUse {
                use_id: use_id.into(),
            },
        }
    }

    fn mend(bench: u8) -> crate::command::HomeAction {
        crate::command::HomeAction::Assign {
            bench: BenchId(bench),
            job: crate::jobs::JobChoice::MendingNets,
        }
    }

    fn needed_on(sim: &HomeSim, bench: u8) -> crate::time::BenchDays {
        let project = sim.ledger().benches[usize::from(bench)].project.unwrap();
        sim.ledger().projects[&project].needed
    }

    /// Whether a Ready a use project for `use_id` stands, running or paused.
    fn has_ready_project(sim: &HomeSim, use_id: &str) -> bool {
        sim.ledger()
            .projects
            .values()
            .any(|p| matches!(&p.job, Job::ReadyUse { use_id: id } if id == use_id))
    }

    fn assert_accepted(events: &[HomeEvent]) {
        assert_eq!(testkit::refusal(events), None, "{events:?}");
    }

    #[test]
    fn a_readied_use_is_built_free_and_an_unreadied_one_costs_100() {
        // T7, V2 L1606
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, Area::Science, testkit::carried(Tw));
        testkit::act(&mut sim, ready(0, PEOPLE));
        testkit::run_to_close(&mut sim);
        let b = sim.buttons();
        assert_eq!(
            (b[0].use_id.as_str(), b[0].price, b[0].readied),
            (PEOPLE, aether(0), true)
        );
        assert_eq!(
            (b[1].use_id.as_str(), b[1].price, b[1].readied),
            (PLANET, aether(100), false)
        );
        let purse = sim.ledger().aether;
        testkit::act(&mut sim, testkit::build(PEOPLE));
        assert_eq!(sim.ledger().aether, purse);
        testkit::act(&mut sim, testkit::build(PLANET));
        assert_eq!(sim.ledger().aether, purse - aether(100));
        assert!(sim.buttons().is_empty());
        assert!(!sim.ledger().prompts.contains(&Prompt::FreeUse));
    }

    #[test]
    fn the_buttons_open_at_lamp_out_free_if_readied_and_close_the_free_use_when_all_stand() {
        // T7 at a Shorten lamp-out; Season Tables readies People in 4 bench-days (by day 19).
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, Area::Science, testkit::close(Tw));
        assert_accepted(&testkit::act(&mut sim, ready(0, PEOPLE)));
        testkit::run_quietly_to_dawn(&mut sim, 31);
        assert!(sim.buttons().is_empty());
        testkit::act_nothing(&mut sim); // the dawn step of day 31
        let rules = &sim.data().free_use;
        let button = |use_id: &str, price, readied| UseButton {
            use_id: use_id.into(),
            price,
            readied,
            effect: slice_effect(&row(use_id), BuildFrom::Button, rules),
        };
        assert_eq!(
            sim.buttons(),
            [
                button(PEOPLE, aether(0), true),
                button(PLANET, aether(100), false)
            ]
        );
        let purse = sim.ledger().aether;
        assert_accepted(&testkit::act(&mut sim, testkit::build(PEOPLE)));
        assert_eq!(sim.ledger().aether, purse);
        assert!(sim.ledger().prompts.contains(&Prompt::FreeUse));
        assert_accepted(&testkit::act(&mut sim, testkit::build(PLANET)));
        assert_eq!(sim.ledger().aether, purse - aether(100));
        assert!(sim.buttons().is_empty());
        assert!(!sim.ledger().prompts.contains(&Prompt::FreeUse));
    }

    #[test]
    fn a_button_build_moves_the_board_at_once_and_sets_no_mark() {
        let mut sim = lamp_out_on_day_31(Area::Science);
        let before = sim.ledger().measures;
        let ev = testkit::act(&mut sim, testkit::build(PEOPLE));
        assert!(ev.contains(&HomeEvent::UseBuilt {
            use_id: PEOPLE.into(),
            from: BuildFrom::Button
        }));
        let m = sim.ledger().measures;
        assert_eq!((m.hearth - before.hearth, m.guard - before.guard), (1, -1)); // V2 L1550
        assert!(sim.ledger().marks.is_empty());
        assert_eq!(sim.ledger().echo, EchoState::NotQueued);
        assert_eq!(
            sim.ledger().built.last().unwrap(),
            &BuiltUse {
                use_id: PEOPLE.into(),
                from: BuildFrom::Button,
                day: 31
            }
        );
    }

    #[test]
    fn button_glean_is_whole_and_adds_to_the_income() {
        // People Say (18 a day); Fallow Trim from the button: 18 - 2 = 16 a day (V2 L1546, L1550; H28)
        let mut sim = lamp_out_on_day_31(Area::People);
        dawn_step_of(&mut sim, 40); // the net left torn on day 30 holds 5 a day until here (V2 L1572)
        assert_eq!(sim.income_per_day(), aether(18));
        assert_accepted(&testkit::act(&mut sim, testkit::build(PLANET)));
        assert_eq!(sim.income_per_day(), aether(16));
    }

    #[test]
    fn a_season_tables_button_shortens_jobs_started_after_it_only() {
        // Planet Say; Bench 2 is free since its nets round ended at the dusk of day 20 (V2 L1546; H20)
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, Area::Planet, testkit::close(Tw));
        dawn_step_of(&mut sim, 30);
        assert_accepted(&testkit::act(&mut sim, mend(1)));
        assert_eq!(needed_on(&sim, 1), 10);
        dawn_step_of(&mut sim, 31);
        assert_accepted(&testkit::act(&mut sim, testkit::build(SCIENCE)));
        assert_accepted(&testkit::act(&mut sim, ready(0, PEOPLE)));
        assert_eq!(needed_on(&sim, 0), 4);
        assert_eq!(needed_on(&sim, 1), 10);
    }

    #[test]
    fn free_use_can_be_built_on_any_day_after_a_shorten_lamp_out() {
        // R97, V2 L1573
        let mut sim = lamp_out_on_day_31(Area::Science);
        dawn_step_of(&mut sim, 40);
        assert_accepted(&testkit::act(&mut sim, testkit::build(PEOPLE)));
        assert_eq!(sim.ledger().built.last().unwrap().day, 40);
    }

    #[test]
    fn a_use_cannot_be_built_before_the_lamp_is_out_or_twice() {
        let mut sim = science_won_close_by_the_tidewardens();
        dawn_step_of(&mut sim, 20);
        let build_planet = testkit::act(&mut sim, testkit::build(PLANET));
        assert_eq!(
            testkit::refusal(&build_planet),
            Some(HomeRefusal::NotBuildable)
        );
        dawn_step_of(&mut sim, 31);
        assert_accepted(&testkit::act(&mut sim, testkit::build(PLANET)));
        let again = testkit::act(&mut sim, testkit::build(PLANET));
        assert_eq!(testkit::refusal(&again), Some(HomeRefusal::AlreadyBuilt));
        let say_use = testkit::act(&mut sim, testkit::build(SCIENCE)); // the Say's own use
        assert_eq!(testkit::refusal(&say_use), Some(HomeRefusal::NotBuildable));
    }

    #[test]
    fn a_month_without_a_covenant_has_no_button() {
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        let ev = testkit::act(&mut sim, testkit::build(PEOPLE));
        assert_eq!(testkit::refusal(&ev), Some(HomeRefusal::NotBuildable));
        assert!(sim.buttons().is_empty());
    }

    #[test]
    fn building_a_use_while_it_is_being_readied_frees_that_bench() {
        // Review Focus 1: Bench 1 starts readying Fallow Trim on day 29 (needs 5; 2 done by the
        // dawn of 31) and Fallow Trim is then built from its button for 100.
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, Area::People, testkit::close(Tw));
        dawn_step_of(&mut sim, 29);
        assert_accepted(&testkit::act(&mut sim, ready(0, PLANET)));
        dawn_step_of(&mut sim, 31);
        let project = sim.ledger().benches[0].project.unwrap();
        assert_eq!(sim.ledger().projects[&project].done, 2);
        let fallow_trim = &sim.buttons()[0];
        assert_eq!(
            (fallow_trim.use_id.as_str(), fallow_trim.price),
            (PLANET, aether(100))
        );
        let ev = testkit::act(&mut sim, testkit::build(PLANET));
        assert!(ev.contains(&HomeEvent::BenchFree { bench: BenchId(0) }));
        assert!(sim.ledger().benches[0].project.is_none());
        assert!(!has_ready_project(&sim, PLANET));
        assert_eq!(
            sim.ledger()
                .built
                .iter()
                .filter(|b| b.use_id == PLANET)
                .count(),
            1
        );
    }

    #[test]
    fn a_paused_ready_project_goes_with_its_build_and_frees_no_bench() {
        // HA 3.6, M14 rule: running or paused, the bench-days are not refunded.
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, Area::People, testkit::close(Tw));
        dawn_step_of(&mut sim, 29);
        assert_accepted(&testkit::act(&mut sim, ready(0, PLANET)));
        dawn_step_of(&mut sim, 30);
        let stop = crate::command::HomeAction::Stop { bench: BenchId(0) };
        assert_accepted(&testkit::act(&mut sim, stop));
        dawn_step_of(&mut sim, 31);
        let ev = testkit::act(&mut sim, testkit::build(PLANET));
        assert_accepted(&ev);
        assert!(!ev.iter().any(|e| matches!(e, HomeEvent::BenchFree { .. })));
        assert!(!has_ready_project(&sim, PLANET));
    }

    #[test]
    fn a_purse_of_exactly_100_builds_and_one_sixtieth_less_is_refused() {
        // Review Focus 2
        let sim = lamp_out_on_day_31(Area::Science);
        let mut exact = testkit::with_purse(&sim, aether(100));
        assert_accepted(&testkit::act(&mut exact, testkit::build(PLANET)));
        assert_eq!(exact.ledger().aether, aether(0));
        let mut short = testkit::with_purse(&sim, aether(100) - 1);
        let mut idle = testkit::with_purse(&sim, aether(100) - 1);
        let ev = testkit::act(&mut short, testkit::build(PLANET));
        testkit::act_nothing(&mut idle);
        assert_eq!(testkit::refusal(&ev), Some(HomeRefusal::NotEnoughAether));
        assert_eq!(short.state_hash(), idle.state_hash());
    }

    // M14 Task 5: the Echo on day 35.

    #[test]
    fn the_echo_fires_at_the_dawn_of_day_35_with_hearth_plus_one_after_a_people_say() {
        // V2 L1548, L1574
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, Area::People, testkit::carried(Tw));
        testkit::run_quietly_to_dawn(&mut sim, 35);
        let hearth = sim.ledger().measures.hearth;
        let ev = testkit::act_nothing(&mut sim);
        assert!(ev.contains(&HomeEvent::EchoFired));
        assert_eq!(sim.ledger().measures.hearth, hearth + 1);
        let cause = measures::cause_of(sim.ledger(), Hearth).unwrap();
        assert_eq!(
            (cause.day, cause.delta, &cause.cause),
            (35, 1, &Cause::Echo)
        );
        assert_eq!(sim.ledger().echo, EchoState::Fired);
        assert!(!sim.blocked());
        testkit::act(&mut sim, crate::command::HomeAction::Dismiss(Prompt::Echo));
        assert!(!sim.ledger().prompts.contains(&Prompt::Echo));
    }

    #[test]
    fn the_echo_fires_after_a_shorten_lamp_out_too() {
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, Area::People, testkit::close(Tw));
        assert!(dawn_step_of(&mut sim, 31).contains(&HomeEvent::LampOut));
        let ev = dawn_step_of(&mut sim, 35);
        assert!(ev.contains(&HomeEvent::EchoFired));
        assert!(ev.contains(&HomeEvent::PromptOpened(Prompt::Echo)));
        assert_eq!(sim.ledger().echo, EchoState::Fired);
    }

    #[test]
    fn no_echo_without_open_almanac() {
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, Area::Science, testkit::carried(Tw));
        while sim.tick() <= crate::time::dawn_of(46) {
            assert!(!sim.blocked(), "blocked at tick {}", sim.tick());
            let ev = testkit::act_nothing(&mut sim);
            assert!(
                !ev.contains(&HomeEvent::EchoFired),
                "Echo on day {}",
                sim.day()
            );
            testkit::answer_quietly(&mut sim);
        }
        assert_eq!(sim.ledger().echo, EchoState::NotQueued);
        assert!(!sim.ledger().prompts.contains(&Prompt::Echo));
    }

    // M14 Task 6: the dawn of day 46 and "Close the Month".

    /// A Science Say the Tidewardens carry (30 rings), run to the held tick of the Close.
    fn at_the_close() -> HomeSim {
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, Area::Science, testkit::carried(Tw));
        testkit::run_to_close(&mut sim);
        sim
    }

    /// `at_the_close` with the Month closed.
    fn closed() -> HomeSim {
        let mut sim = at_the_close();
        assert_accepted(&testkit::act(&mut sim, HomeAction::CloseMonth));
        sim
    }

    fn is_free_use_or_close(prompt: &Prompt) -> bool {
        matches!(prompt, Prompt::FreeUse | Prompt::Close)
    }

    #[test]
    fn the_dawn_of_day_46_puts_out_the_lamp_offers_the_buttons_and_stops_the_clock() {
        // V2 L1578, R96
        let mut sim = at_the_close();
        assert_eq!((sim.day(), sim.tick()), (46, 10_801));
        assert!(sim.ledger().covenant.as_ref().unwrap().out);
        let open = sim
            .ledger()
            .prompts
            .iter()
            .filter(|p| is_free_use_or_close(p));
        assert_eq!(open.count(), 2);
        assert_eq!(sim.buttons().len(), 2);
        assert!(sim.blocked());
        for _ in 0..240 {
            testkit::act_nothing(&mut sim);
        }
        assert_eq!(sim.tick(), 10_801);
    }

    #[test]
    fn close_at_dawn_puts_out_a_lamp_still_lit_then_opens_the_close() {
        let data = HomeData::builtin().unwrap();
        let mut state = lit(3, data.clock.month_days + 1);
        let mut ev = vec![];
        close_at_dawn(&mut state, &data, &mut ev);
        assert!(state.ledger.covenant.as_ref().unwrap().out);
        assert_eq!(ev.first(), Some(&HomeEvent::LampOut));
        assert_eq!(ev.last(), Some(&HomeEvent::PromptOpened(Prompt::Close)));
        assert!(state.ledger.prompts.contains(&Prompt::Close));
    }

    #[test]
    fn close_at_dawn_waits_for_the_day_after_the_month() {
        let data = HomeData::builtin().unwrap();
        let mut state = lit(3, data.clock.month_days);
        let before = state.clone();
        let mut ev = vec![];
        close_at_dawn(&mut state, &data, &mut ev);
        assert!(ev.is_empty());
        assert_eq!(state, before);
    }

    #[test]
    fn at_the_close_only_builds_and_close_are_accepted() {
        // Review Focus 4
        let mut sim = at_the_close();
        let refused = testkit::refusal(&testkit::act(&mut sim, mend(1)));
        assert_eq!(refused, Some(HomeRefusal::Blocked));
        assert_accepted(&testkit::act(&mut sim, testkit::build(PEOPLE)));
        let ev = testkit::act(&mut sim, HomeAction::CloseMonth);
        assert!(ev.contains(&HomeEvent::MonthClosed));
        assert!(sim.ledger().closed);
        assert!(!sim.ledger().prompts.iter().any(is_free_use_or_close));
        assert_eq!(sim.tick(), 10_801);
    }

    #[test]
    fn close_is_refused_before_day_46() {
        let mut sim = science_won_close_by_the_tidewardens();
        dawn_step_of(&mut sim, 20);
        assert_eq!(
            sim.check(&HomeAction::CloseMonth),
            Err(HomeRefusal::NotOffered)
        );
        let ev = testkit::act(&mut sim, HomeAction::CloseMonth);
        assert_eq!(testkit::refusal(&ev), Some(HomeRefusal::NotOffered));
        assert!(!sim.ledger().closed);
    }

    #[test]
    fn after_the_close_every_action_is_refused() {
        let mut sim = closed();
        assert_eq!(
            sim.check(&testkit::build(PLANET)),
            Err(HomeRefusal::MonthClosed)
        );
        assert_eq!(
            sim.check(&HomeAction::CloseMonth),
            Err(HomeRefusal::MonthClosed)
        );
        let (tick, hash) = (sim.tick(), sim.state_hash());
        testkit::act(&mut sim, testkit::build(PLANET));
        testkit::act_nothing(&mut sim);
        assert_eq!((sim.tick(), sim.state_hash()), (tick, hash));
        assert!(sim.events().is_empty());
    }

    #[test]
    fn a_month_without_a_covenant_still_closes_at_the_dawn_of_46() {
        // Long Count never assigned: no Tender, no Weighing, no covenant.
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        testkit::run_to_close(&mut sim);
        assert_eq!(sim.day(), 46);
        assert!(sim.ledger().covenant.is_none());
        assert!(sim.buttons().is_empty());
        let ev = testkit::act(&mut sim, HomeAction::CloseMonth);
        assert!(ev.contains(&HomeEvent::MonthClosed));
    }

    #[test]
    fn a_use_readied_at_the_dusk_of_day_45_is_free_at_the_dawn_of_46() {
        // Review Focus 3: a People Say (Ready needs 5); Bench 1 readies Fallow Trim from day 41,
        // credited at the dusks of 41 to 45, so it is readied at tick 10,740. Bench 2's older nets
        // round takes the 2 bench-days of day 42's Old script (V2 L1576).
        let mut sim = testkit::home();
        testkit::to_covenant(&mut sim, Area::People, testkit::carried(Tw));
        dawn_step_of(&mut sim, 41);
        assert_accepted(&testkit::act(&mut sim, mend(1)));
        assert_accepted(&testkit::act(&mut sim, ready(0, PLANET)));
        assert_eq!(needed_on(&sim, 0), 5);
        testkit::run_quietly_to_tick(&mut sim, crate::time::dusk_of(45));
        assert!(!sim.ledger().readied.contains(PLANET));
        testkit::act_nothing(&mut sim); // the dusk step of day 45
        assert!(sim.ledger().readied.contains(PLANET));
        testkit::run_to_close(&mut sim);
        let fallow_trim = sim.buttons().into_iter().find(|b| b.use_id == PLANET);
        let fallow_trim = fallow_trim.expect("Fallow Trim is a button at the Close");
        assert_eq!((fallow_trim.price, fallow_trim.readied), (aether(0), true));
    }

    #[test]
    fn a_save_at_the_close_prompt_reloads_with_the_same_buttons() {
        // Review Focus 5
        let sim = at_the_close();
        let again = HomeSim::from_save(HomeData::builtin().unwrap(), sim.save(), None).unwrap();
        assert_eq!(again.state_hash(), sim.state_hash());
        assert_eq!(again.buttons(), sim.buttons());
        assert!(again.blocked());
    }

    #[test]
    fn a_closed_save_reloads_to_the_same_summary() {
        // Review Focus 5
        let sim = closed();
        assert!(sim.summary().is_some());
        let again = HomeSim::from_save(HomeData::builtin().unwrap(), sim.save(), None).unwrap();
        assert_eq!(again.state_hash(), sim.state_hash());
        assert_eq!(again.summary(), sim.summary());
    }

    const SALT: &str = "PLA-2d";

    fn research(discovery: &str) -> HomeAction {
        HomeAction::Assign {
            bench: BenchId(0),
            job: crate::jobs::JobChoice::Research {
                discovery: discovery.into(),
            },
        }
    }

    fn name(area: Area) -> HomeAction {
        HomeAction::NameQuietArea { area }
    }

    fn card(discovery: &str) -> Prompt {
        Prompt::QuietSay {
            discovery: discovery.into(),
        }
    }

    /// Long Count weighed for the People and Storm Salt on Bench 1 from day 16: proved at the
    /// dusk of day 25, so its quiet Say is open at the dawn of day 26.
    fn at_the_quiet_say() -> HomeSim {
        let data = HomeData::builtin().unwrap();
        let setup = testkit::home().setup().clone();
        let pack = Some(af_cards::testkit::test_pack());
        let mut sim = testkit::home_with(data, setup, pack);
        testkit::to_covenant(&mut sim, Area::People, testkit::carried(Tw));
        testkit::act_accepted(&mut sim, research(SALT));
        testkit::run_quietly_to_tick(&mut sim, crate::time::dawn_of(26) + 1);
        sim
    }

    fn reloaded(sim: &HomeSim) -> HomeSim {
        let data = sim.data().clone();
        HomeSim::from_save(data, sim.save(), sim.pack().cloned()).unwrap()
    }

    #[test]
    fn the_second_finding_asks_for_its_area_and_pays_100_once() {
        let mut sim = at_the_quiet_say();
        assert_eq!(sim.ledger().prompts, [card(SALT)]);
        assert!(sim.blocked());
        let before = sim.ledger().aether;
        let events = testkit::act(&mut sim, name(Area::War));
        assert!(events.contains(&HomeEvent::QuietSayNamed {
            discovery: SALT.into(),
            area: Area::War
        }));
        assert!(events.contains(&HomeEvent::UseBuilt {
            use_id: "PLA-2d.War".into(),
            from: BuildFrom::Say
        }));
        assert_eq!(sim.ledger().aether, before + aether(100));
        assert_eq!(sim.ledger().discoveries[SALT], DiscoveryState::Covenanted);
        assert_eq!(
            sim.ledger().quiet_says,
            [QuietSay {
                discovery: SALT.into(),
                area: Area::War,
                use_id: "PLA-2d.War".into(),
                day: 26,
                bid: None,
            }]
        );
        assert!(!sim.blocked());
        let again = testkit::act(&mut sim, name(Area::War));
        assert_eq!(testkit::refusal(&again), Some(HomeRefusal::NotOffered));
        assert_eq!(sim.ledger().aether, before + aether(100));
    }

    #[test]
    fn a_reload_on_the_open_card_asks_again_and_pays_once() {
        let asked = at_the_quiet_say();
        let mut sim = reloaded(&asked);
        testkit::act_nothing(&mut sim);
        assert_eq!(sim.tick(), asked.tick());
        assert_eq!(sim.ledger().prompts, [card(SALT)]);
        let before = sim.ledger().aether;
        testkit::act_accepted(&mut sim, name(Area::War));
        let mut sim = reloaded(&sim);
        testkit::run_quietly_to_tick(&mut sim, crate::time::dawn_of(27) + 1);
        assert!(!sim.ledger().prompts.contains(&card(SALT)));
        assert_eq!(sim.ledger().quiet_says.len(), 1);
        // The dividend, the dusk of day 26 and nothing else.
        let banked = sim.ledger().aether - before - aether(100);
        assert_eq!(banked, sim.income_per_day());
    }

    #[test]
    fn a_first_finding_proved_after_day_15_is_settled_quietly() {
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        testkit::run_to_dawn(&mut sim, 6); // proved at the dusk of day 15
        testkit::act_accepted(&mut sim, research("PLA-2c"));
        testkit::run_quietly_to_tick(&mut sim, crate::time::dawn_of(16) + 1);
        assert_eq!(sim.ledger().prompts, [card("PLA-2c")]);
        assert!(sim.ledger().weighing.is_none() && sim.ledger().tenders.is_empty());
        let (before, trust) = (sim.ledger().aether, sim.ledger().trust);
        testkit::act_accepted(&mut sim, name(Area::People));
        let l = sim.ledger();
        assert_eq!(l.aether, before + aether(100));
        assert_eq!((l.measures.hearth, l.measures.guard), (58, 59));
        assert_eq!(l.trust, trust);
        assert!(l.covenant.is_none());
        assert!(l.marks.contains("Open Almanac"));
        assert_eq!(l.echo, EchoState::Queued { day: 35 });
    }

    #[test]
    fn a_quiet_say_moves_no_trust() {
        let mut sim = at_the_quiet_say();
        let trust = sim.ledger().trust;
        let events = testkit::act(&mut sim, name(Area::Planet));
        assert!(!moves_trust(&events));
        assert_eq!(sim.ledger().trust, trust);
        let weighed = sim.ledger().covenant.as_ref().expect("the Say's covenant");
        assert_eq!(weighed.discovery, "PLA-2c");
    }

    #[test]
    fn storm_salt_for_war_raises_guard_by_2() {
        let mut sim = at_the_quiet_say();
        let before = sim.ledger().measures;
        testkit::act_accepted(&mut sim, name(Area::War));
        let after = sim.ledger().measures;
        assert_eq!(
            (after.guard - before.guard, after.hearth - before.hearth),
            (2, 0)
        );
    }

    #[test]
    fn for_the_planet_costs_1_aether_a_day_and_1_hearth() {
        let mut sim = at_the_quiet_say();
        let (income, hearth) = (sim.income_per_day(), sim.ledger().measures.hearth);
        testkit::act_accepted(&mut sim, name(Area::Planet));
        assert_eq!(sim.income_per_day(), income - aether(1));
        assert_eq!(sim.ledger().measures.hearth, hearth - 1);
    }

    /// What the question is shown to cost with Storm Salt named for `area`, and what it takes
    /// from the purse.
    fn question_price_after(area: Area) -> (Aether60, Aether60) {
        let mut sim = at_the_quiet_say();
        testkit::act_accepted(&mut sim, name(area));
        let before = sim.ledger().aether;
        let question = crate::jobs::JobChoice::AskQuestion {
            tag: "weather".into(),
        };
        let shown = sim.price(&question);
        let assign = HomeAction::Assign {
            bench: BenchId(0),
            job: question,
        };
        testkit::act_accepted(&mut sim, assign);
        (shown, before - sim.ledger().aether)
    }

    #[test]
    fn for_science_the_question_is_shown_and_paid_at_180() {
        assert_eq!(
            question_price_after(Area::Science),
            (aether(180), aether(180))
        );
        assert_eq!(question_price_after(Area::War), (aether(200), aether(200)));
    }

    #[test]
    fn a_research_discount_covers_every_field_at_tiers_2_and_3() {
        let fu = &HomeData::builtin().unwrap().free_use;
        let salt = slice_effect(&row("PLA-2d.Science"), BuildFrom::Say, fu);
        let [discount] = salt.study_discounts.as_slice() else {
            panic!("expected one discount, got {:?}", salt.study_discounts);
        };
        assert!(discount.covers(Field::ENG, 3) && discount.covers(Field::PLA, 2));
        assert!(!discount.covers(Field::PLA, 1));
        assert_eq!(discount.taken_off(aether(200)), aether(180));
    }

    #[test]
    fn the_month_does_not_close_over_an_open_quiet_say() {
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        testkit::run_quietly_to_tick(&mut sim, crate::time::dawn_of(38) + 1);
        // Eight dusks and day 42's Old script: proved at the dusk of day 45.
        testkit::act_accepted(&mut sim, research("PLA-2c"));
        testkit::run_quietly_to_tick(&mut sim, crate::time::dawn_of(46) + 1);
        assert_eq!(sim.ledger().prompts, [card("PLA-2c"), Prompt::Close]);
        let early = testkit::act(&mut sim, HomeAction::CloseMonth);
        assert_eq!(testkit::refusal(&early), Some(HomeRefusal::Blocked));
        testkit::act_accepted(&mut sim, name(Area::People));
        assert!(sim.ledger().marks.contains("Open Almanac"));
        assert_eq!(sim.ledger().echo, EchoState::NotQueued); // day 35 is past
        testkit::act_accepted(&mut sim, HomeAction::CloseMonth);
    }

    const PROOF_HALL: &str = "proof-hall-failure";

    /// Long Count on Bench 1 from day 9: proved at the dusk of day 18, so its quiet Say and the
    /// Proof Hall's card open at the same dawn.
    fn at_two_cards_of_one_dawn() -> HomeSim {
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        testkit::run_to_dawn(&mut sim, 9);
        testkit::act_accepted(&mut sim, research("PLA-2c"));
        testkit::run_to_tick(&mut sim, crate::time::dawn_of(19) + 1);
        sim
    }

    #[test]
    fn a_quiet_say_and_an_events_card_of_one_dawn_are_answered_in_either_order() {
        let pay = HomeAction::AnswerEvent {
            id: PROOF_HALL.into(),
            choice: "pay".into(),
            bench: None,
            project: None,
        };
        let say = name(Area::People);
        for [first, second] in [[say.clone(), pay.clone()], [pay, say]] {
            let mut sim = at_two_cards_of_one_dawn();
            let event = Prompt::Event {
                id: PROOF_HALL.into(),
            };
            assert_eq!(sim.ledger().prompts, [event, card("PLA-2c")]);
            let held_at = sim.tick();
            testkit::act_accepted(&mut sim, first);
            assert_eq!((sim.blocked(), sim.tick()), (true, held_at));
            testkit::act_accepted(&mut sim, second);
            assert!(sim.ledger().prompts.is_empty());
            assert_eq!(sim.tick(), held_at + 1);
            assert_eq!(sim.ledger().quiet_says.len(), 1);
        }
    }

    /// Storm Salt researched from day 1 and `filed` in its Tender: held at the Weighing's gate.
    fn storm_salt_at_the_gate(filed: Area) -> HomeSim {
        let mut sim = testkit::home();
        testkit::dismiss_start_card(&mut sim);
        testkit::act_accepted(&mut sim, research(SALT));
        testkit::run_to_tick(&mut sim, crate::time::dusk_of(10) + 1);
        testkit::act_accepted(&mut sim, HomeAction::FileTender { area: filed });
        crate::trace::run_to_block(&mut sim, crate::time::TICKS_PER_DAY * 5);
        testkit::act_accepted(&mut sim, HomeAction::GoToWeighing);
        crate::trace::run_to_block(&mut sim, crate::time::TICKS_PER_DAY);
        sim
    }

    #[test]
    fn storm_salt_lost_in_each_area_builds_the_rivals_use_and_offers_the_other_two() {
        use Area::{Planet, Science, War};
        let cases = [
            (
                War,
                Science,
                "PLA-2d.Science",
                0,
                ["PLA-2d.War", "PLA-2d.Planet"],
            ),
            (
                Science,
                War,
                "PLA-2d.War",
                2,
                ["PLA-2d.Science", "PLA-2d.Planet"],
            ),
            (
                Planet,
                War,
                "PLA-2d.War",
                2,
                ["PLA-2d.Science", "PLA-2d.Planet"],
            ),
        ];
        for (filed, rivals, built, guard, left) in cases {
            let mut sim = storm_salt_at_the_gate(filed);
            let guard_before = sim.ledger().measures.guard;
            let lost = HomeAction::RecordWeighing(testkit::report_b());
            testkit::act_accepted(&mut sim, lost);
            let covenant = sim.ledger().covenant.clone().expect("the Say's covenant");
            assert_eq!(
                (
                    covenant.discovery.as_str(),
                    covenant.area,
                    covenant.use_id.as_str(),
                    covenant.say_holder
                ),
                (SALT, rivals, built, Ir),
                "{filed:?}"
            );
            assert_eq!(sim.ledger().measures.guard - guard_before, guard);
            testkit::act_accepted(&mut sim, HomeAction::Dismiss(Prompt::Say));
            testkit::run_to_close(&mut sim);
            let buttons = sim.buttons();
            let offered: Vec<_> = buttons.iter().map(|b| b.use_id.as_str()).collect();
            assert_eq!(offered, left, "{filed:?}");
            testkit::act_accepted(&mut sim, HomeAction::CloseMonth);
            assert!(sim.summary().is_some());
        }
    }
}

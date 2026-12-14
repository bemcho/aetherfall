//! Tender filing, the Keepers' Tender, the scripted rival and the Call.

use crate::{
    command::{HomeEvent, HomeRefusal, Prompt},
    covenant::{SliceEffect, slice_effect},
    data::{HomeData, TenderRules},
    ledger::{Arena, DiscoveryState, HomeState, Lane, Tender, Weighing, WeighingKind},
    measures::BuildFrom,
    time::Day,
};
use af_cards::use_row::Area;

/// The areas the Tender card offers, in column order (R62).
const TENDER_AREAS: [Area; 3] = [Area::People, Area::Planet, Area::Science];

/// One column of the Tender card: the use the finder would name and what it moves at the Say.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TenderOption {
    pub area: Area,
    pub use_id: String,
    pub effect: SliceEffect,
    pub mark: Option<String>,
}

/// The Tender card's three columns, offered only once Long Count is Proved.
pub fn options(state: &HomeState, data: &HomeData) -> Vec<TenderOption> {
    if long_count_state(state, data) != Some(DiscoveryState::Proved) {
        return Vec::new();
    }
    let discovery = &data.jobs.long_count.discovery;
    TENDER_AREAS
        .iter()
        .filter_map(|&area| option(data, discovery, area))
        .collect()
}

fn option(data: &HomeData, discovery: &str, area: Area) -> Option<TenderOption> {
    let use_id = format!("{discovery}.{area:?}");
    let row = data.use_row(&use_id)?;
    Some(TenderOption {
        area,
        effect: slice_effect(row, BuildFrom::Say, &data.free_use),
        mark: row
            .mark
            .clone()
            .filter(|mark| data.mark.slice_marks.contains(mark)),
        use_id,
    })
}

/// Opens the Tender card when Long Count is proved before the Weighing's day (R62, H-late).
pub(crate) fn open_at_proof(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    if state.ledger.day < data.tender.weighing_day {
        state.ledger.prompts.push(Prompt::Tender);
        events.push(HomeEvent::PromptOpened(Prompt::Tender));
    }
}

/// Why the finder cannot file a Tender now, if they cannot.
pub(crate) fn check_file(state: &HomeState, data: &HomeData) -> Result<(), HomeRefusal> {
    if finders_tender(state, data).is_some() {
        return Err(HomeRefusal::AlreadyFiled);
    }
    if long_count_state(state, data) != Some(DiscoveryState::Proved) {
        return Err(HomeRefusal::NotProved);
    }
    if !state.ledger.prompts.contains(&Prompt::Tender) {
        return Err(HomeRefusal::TenderClosed);
    }
    Ok(())
}

/// The player's Tender naming `area` (R62, R64).
pub(crate) fn file(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    area: Area,
) -> Result<(), HomeRefusal> {
    check_file(state, data)?;
    let tender = finder_names(state, data, area);
    seal(state, data, events, tender);
    Ok(())
}

/// The Keepers file their area for an idle finder, at the first dawn from `keepers_by_day`
/// at which Long Count is proved and nothing is filed (V2 L1540, R63, H-late).
pub(crate) fn keepers_at_dawn(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    let rules = &data.tender;
    let due = (rules.keepers_by_day..=rules.weighing_day).contains(&state.ledger.day);
    let proved = long_count_state(state, data) == Some(DiscoveryState::Proved);
    if due && proved && state.ledger.tenders.is_empty() {
        let tender = Tender {
            by_keepers: true,
            ..finder_names(state, data, rules.keepers_area)
        };
        seal(state, data, events, tender);
    }
}

/// The rival answers the one filed Tender and the Weighing is set for `weighing_day`,
/// whatever day the Tender was filed (V2 L1541, L1566, R65, Decision M12-1).
pub(crate) fn rival_at_dawn(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    let rules = &data.tender;
    if !(rules.rival_day..=rules.weighing_day).contains(&state.ledger.day) {
        return;
    }
    let [finders] = state.ledger.tenders.as_slice() else {
        return;
    };
    let finders = finders.clone();
    let rivals = rival_answers(&finders, rules, state.ledger.day);
    state.ledger.tenders.push(rivals.clone());
    state
        .ledger
        .discoveries
        .insert(finders.discovery.clone(), DiscoveryState::Docketed);
    events.push(filed_event(&rivals));
    state.ledger.weighing = Some(discovery_weighing(data, [finders, rivals]));
}

fn rival_answers(finders: &Tender, rules: &TenderRules, today: Day) -> Tender {
    Tender {
        discovery: finders.discovery.clone(),
        faction: rules.rival,
        area: rival_area(finders.area, rules),
        day_filed: today,
        by_keepers: false,
    }
}

/// The player's Weighing of the two Tenders, on bare ground on `weighing_day` (R65).
fn discovery_weighing(data: &HomeData, tenders: [Tender; 2]) -> Weighing {
    Weighing {
        kind: WeighingKind::Discovery,
        lane: Lane::Player,
        tenders,
        day: data.tender.weighing_day,
        ground: data.weighing.ground.clone(),
        arena: Arena::BareGround,
        report: None,
        result: None,
    }
}

/// The area the rival names: its usual one, or its other if the finder took it (V2 L1541).
pub fn rival_area(finder: Area, rules: &TenderRules) -> Area {
    if finder == rules.rival_names {
        rules.rival_if_people
    } else {
        rules.rival_names
    }
}

/// The finder's Tender, filed by the player or by the Keepers.
pub(crate) fn finders_tender<'a>(state: &'a HomeState, data: &HomeData) -> Option<&'a Tender> {
    state
        .ledger
        .tenders
        .iter()
        .find(|tender| tender.faction == data.tender.finder)
}

fn long_count_state(state: &HomeState, data: &HomeData) -> Option<DiscoveryState> {
    state
        .ledger
        .discoveries
        .get(&data.jobs.long_count.discovery)
        .copied()
}

/// The finder's Tender naming `area`, dated today.
fn finder_names(state: &HomeState, data: &HomeData, area: Area) -> Tender {
    Tender {
        discovery: data.jobs.long_count.discovery.clone(),
        faction: data.tender.finder,
        area,
        day_filed: state.ledger.day,
        by_keepers: false,
    }
}

/// Files the finder's Tender: Long Count is sealed and the Tender card closes (R64).
fn seal(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>, tender: Tender) {
    events.push(filed_event(&tender));
    state.ledger.tenders.push(tender);
    state.ledger.discoveries.insert(
        data.jobs.long_count.discovery.clone(),
        DiscoveryState::Sealed,
    );
    state
        .ledger
        .prompts
        .retain(|prompt| *prompt != Prompt::Tender);
}

fn filed_event(tender: &Tender) -> HomeEvent {
    HomeEvent::TenderFiled {
        faction: tender.faction,
        area: tender.area,
        by_keepers: tender.by_keepers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::HomeAction,
        docket::PegMark,
        ids::BenchId,
        jobs::JobChoice,
        sim::HomeSim,
        testkit::{
            act, dismiss_start_card, home, refusal, run_to_dawn, run_to_tick, start_day1, state_of,
        },
        time::{dawn_of, dusk_of},
    };
    use af_sim::ids::Faction;

    #[test]
    fn the_tender_offers_people_planet_and_science_with_only_open_almanac_as_a_mark() {
        let mut s = home();
        start_day1(&mut s);
        run_to_tick(&mut s, dusk_of(10) + 1); // Long Count Proved
        let o = options(&state_of(&s), s.data());
        assert_eq!(
            o.iter().map(|x| x.area).collect::<Vec<_>>(),
            [Area::People, Area::Planet, Area::Science]
        );
        assert_eq!(
            o.iter().map(|x| x.use_id.as_str()).collect::<Vec<_>>(),
            ["PLA-2c.People", "PLA-2c.Planet", "PLA-2c.Science"]
        );
        assert_eq!(
            o.iter().map(|x| x.mark.as_deref()).collect::<Vec<_>>(),
            [Some("Open Almanac"), None, None]
        );
    }

    #[test]
    fn nothing_is_offered_before_long_count_is_proved() {
        let s = home();
        assert!(options(&state_of(&s), s.data()).is_empty());
    }

    /// Long Count proved at the dusk of day ten; the next tick, 2,341, is the first at which
    /// the Tender can be filed.
    fn proved() -> HomeSim {
        let mut s = home();
        start_day1(&mut s);
        run_to_tick(&mut s, dusk_of(10) + 1);
        s
    }

    /// Long Count put on Bench 1 at the dawn of `day`: proved at the dusk of `day + 9`
    /// (HA 3.6).
    fn long_count_from_the_dawn_of(day: Day) -> HomeSim {
        let mut s = home();
        dismiss_start_card(&mut s);
        run_to_dawn(&mut s, day);
        let assign = HomeAction::Assign {
            bench: BenchId(0),
            job: JobChoice::Research {
                discovery: "PLA-2c".into(),
            },
        };
        assert_eq!(refusal(&act(&mut s, assign)), None);
        s
    }

    #[test]
    fn the_tender_card_opens_at_long_counts_proof() {
        let mut s = home();
        start_day1(&mut s);
        run_to_tick(&mut s, dusk_of(10) + 1);
        assert!(s.ledger().prompts.contains(&Prompt::Tender));
        assert_eq!(s.ledger().discoveries["PLA-2c"], DiscoveryState::Proved);
    }

    #[test]
    fn filing_planet_at_the_dusk_of_day_ten_seals_long_count_and_hangs_the_peg() {
        let mut s = proved();
        let ev = act(&mut s, HomeAction::FileTender { area: Area::Planet });
        assert!(ev.contains(&HomeEvent::TenderFiled {
            faction: Faction::Tidewardens,
            area: Area::Planet,
            by_keepers: false
        }));
        assert_eq!(s.ledger().discoveries["PLA-2c"], DiscoveryState::Sealed);
        assert_eq!(
            (s.ledger().tenders.len(), s.ledger().tenders[0].day_filed),
            (1, 10)
        );
        assert!(!s.ledger().prompts.contains(&Prompt::Tender));
        assert!(s.docket()[14].marks.contains(&PegMark::Weighing)); // day 15
    }

    #[test]
    fn the_tender_cannot_be_filed_before_the_proof_or_twice() {
        let mut s = home();
        start_day1(&mut s);
        assert_eq!(
            refusal(&act(&mut s, HomeAction::FileTender { area: Area::People })),
            Some(HomeRefusal::NotProved)
        );
        let mut s = proved();
        act(&mut s, HomeAction::FileTender { area: Area::People });
        assert_eq!(
            refusal(&act(
                &mut s,
                HomeAction::FileTender {
                    area: Area::Science
                }
            )),
            Some(HomeRefusal::AlreadyFiled)
        );
    }

    #[test]
    fn an_idle_player_gets_the_keepers_planet_at_the_dawn_of_day_eleven() {
        let mut s = proved();
        run_to_tick(&mut s, dawn_of(11) + 1);
        let t = &s.ledger().tenders;
        assert_eq!(
            (t[0].faction, t[0].area, t[0].by_keepers, t[0].day_filed),
            (Faction::Tidewardens, Area::Planet, true, 11)
        );
        assert_eq!(
            (t[1].faction, t[1].area),
            (Faction::Ironcrown, Area::People)
        );
        assert_eq!(s.ledger().discoveries["PLA-2c"], DiscoveryState::Docketed);
        assert!(!s.ledger().prompts.contains(&Prompt::Tender));
    }

    #[test]
    fn the_rival_names_people_or_science_if_the_finder_named_people() {
        let r = &HomeData::builtin().unwrap().tender;
        assert_eq!(
            [
                rival_area(Area::People, r),
                rival_area(Area::Planet, r),
                rival_area(Area::Science, r)
            ],
            [Area::Science, Area::People, Area::People]
        );
    }

    #[test]
    fn the_rival_creates_the_weighing_for_day_fifteen_on_cinder_strait() {
        let mut s = proved();
        act(&mut s, HomeAction::FileTender { area: Area::People });
        run_to_tick(&mut s, dawn_of(11) + 1);
        let w = s.ledger().weighing.as_ref().unwrap();
        assert_eq!(
            (
                w.day,
                w.ground.as_str(),
                w.arena,
                w.report.is_none(),
                w.result.is_none()
            ),
            (15, "Cinder Strait", Arena::BareGround, true, true)
        );
        assert_eq!(
            (w.tenders[0].area, w.tenders[1].area, w.tenders[1].faction),
            (Area::People, Area::Science, Faction::Ironcrown)
        );
    }

    #[test]
    fn filing_after_the_keepers_is_refused() {
        let mut s = proved();
        run_to_tick(&mut s, dawn_of(11) + 1);
        assert_eq!(
            refusal(&act(
                &mut s,
                HomeAction::FileTender {
                    area: Area::Science
                }
            )),
            Some(HomeRefusal::AlreadyFiled)
        );
    }

    #[test]
    fn long_count_started_on_day_three_is_tendered_and_still_weighed_on_day_fifteen() {
        let mut s = long_count_from_the_dawn_of(3); // proved at dusk_of(12)
        run_to_tick(&mut s, dawn_of(12) + 1);
        assert!(s.ledger().tenders.is_empty()); // nothing to file yet; the Keepers wait for a proof
        run_to_tick(&mut s, dusk_of(12) + 1);
        act(
            &mut s,
            HomeAction::FileTender {
                area: Area::Science,
            },
        );
        run_to_tick(&mut s, dawn_of(13) + 1);
        assert_eq!(
            (
                s.ledger().tenders[0].day_filed,
                s.ledger().tenders[1].day_filed
            ),
            (12, 13)
        );
        assert_eq!(s.ledger().weighing.as_ref().map(|w| w.day), Some(15)); // 2 days after the rival, not 5 (O-late)
    }

    #[test]
    #[ignore = "needs the Call (Task 5)"]
    fn a_tender_filed_at_the_dusk_of_day_fourteen_is_still_weighed_on_day_fifteen() {
        let mut s = long_count_from_the_dawn_of(5); // proved at dusk_of(14)
        run_to_tick(&mut s, dusk_of(14) + 1);
        act(&mut s, HomeAction::FileTender { area: Area::Planet });
        run_to_tick(&mut s, dawn_of(15) + 1);
        assert_eq!(s.ledger().tenders[1].day_filed, 15);
        assert!(s.ledger().prompts.contains(&Prompt::Call)); // Task 5's Call, after the rival in the same dawn
    }

    #[test]
    fn long_count_proved_on_day_fifteen_has_no_weighing_this_month() {
        let mut s = long_count_from_the_dawn_of(6); // proved at dusk_of(15)
        run_to_tick(&mut s, dawn_of(16) + 1);
        assert!(s.ledger().weighing.is_none() && s.ledger().tenders.is_empty());
        assert!(
            !s.ledger()
                .prompts
                .iter()
                .any(|p| matches!(p, Prompt::Tender | Prompt::Call | Prompt::AwaitResult))
        );
        assert_eq!(s.ledger().day, 16);
    }
}

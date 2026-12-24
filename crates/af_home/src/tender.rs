//! Tender filing, the Keepers' Tender and the scripted rival; the Call is in `weighing`. A proved
//! finding that the Weighing does not take is settled by the Quiet Say, in `covenant`.

use crate::{
    command::{HomeEvent, HomeRefusal, Prompt},
    covenant::{SliceEffect, slice_effect},
    data::{HomeData, TopicRules},
    ledger::{Arena, DiscoveryState, HomeState, Lane, Tender, Weighing, WeighingKind},
    measures::BuildFrom,
    time::Day,
};
use af_cards::use_row::{Area, Use};

/// One column of the Tender card or of the quiet Say's: a use of the finding and what it moves at
/// the Say.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TenderOption {
    pub area: Area,
    pub use_id: String,
    pub effect: SliceEffect,
    pub mark: Option<String>,
}

/// The research topics that are proved and wait for their use, in the data's order.
pub(crate) fn proved_topics<'a>(
    state: &'a HomeState,
    data: &'a HomeData,
) -> impl Iterator<Item = &'a str> {
    data.jobs
        .research
        .topics
        .iter()
        .map(|topic| topic.discovery.as_str())
        .filter(move |id| state.ledger.discoveries.get(*id) == Some(&DiscoveryState::Proved))
}

/// The finding the open Tender card is for. Loading makes sure that no second proof can fall
/// while the card is open.
fn card_topic<'a>(state: &'a HomeState, data: &'a HomeData) -> Option<&'a str> {
    if !state.ledger.prompts.contains(&Prompt::Tender) {
        return None;
    }
    proved_topics(state, data).next()
}

/// The Tender card's columns, one for each use of its finding in the tree row's order (R62);
/// empty with no card open.
pub fn options(state: &HomeState, data: &HomeData) -> Vec<TenderOption> {
    card_topic(state, data)
        .map(|discovery| options_of(data, discovery))
        .unwrap_or_default()
}

/// A column for each use of `discovery`, in the tree row's order.
pub(crate) fn options_of(data: &HomeData, discovery: &str) -> Vec<TenderOption> {
    data.entry(discovery)
        .map(|entry| entry.uses.iter().map(|row| option(data, row)).collect())
        .unwrap_or_default()
}

fn option(data: &HomeData, row: &Use) -> TenderOption {
    TenderOption {
        area: row.area,
        effect: slice_effect(row, BuildFrom::Say, &data.free_use),
        mark: row
            .mark
            .clone()
            .filter(|mark| data.mark.slice_marks.contains(mark)),
        use_id: row.id.clone(),
    }
}

/// Whether this Month's Weighing takes a finding proved at the dusk of `proof_day`: the first one
/// proved before the Weighing's day, and no other (owner 24/12/2026).
pub(crate) fn weighing_takes(state: &HomeState, data: &HomeData, proof_day: Day) -> bool {
    proof_day < data.tender.weighing_day
        && state.ledger.tenders.is_empty()
        && !state.ledger.prompts.contains(&Prompt::Tender)
}

/// Opens the Tender card at the proof of a finding the Weighing takes (R62, H-late).
pub(crate) fn open_at_proof(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    if weighing_takes(state, data, state.ledger.day) {
        state.ledger.prompts.push(Prompt::Tender);
        events.push(HomeEvent::PromptOpened(Prompt::Tender));
    }
}

/// The finding a Tender naming `area` would be for, or why the finder cannot file it now.
fn filable_topic<'a>(
    state: &'a HomeState,
    data: &'a HomeData,
    area: Area,
) -> Result<&'a str, HomeRefusal> {
    if finders_tender(state, data).is_some() {
        return Err(HomeRefusal::AlreadyFiled);
    }
    if proved_topics(state, data).next().is_none() {
        return Err(HomeRefusal::NotProved);
    }
    let discovery = card_topic(state, data).ok_or(HomeRefusal::TenderClosed)?;
    data.area_use(discovery, area)
        .ok_or(HomeRefusal::NotOffered)?;
    Ok(discovery)
}

/// Why the finder cannot file a Tender naming `area` now, if they cannot.
pub(crate) fn check_file(
    state: &HomeState,
    data: &HomeData,
    area: Area,
) -> Result<(), HomeRefusal> {
    filable_topic(state, data, area).map(drop)
}

/// The player's Tender naming `area` (R62, R64).
pub(crate) fn file(
    state: &mut HomeState,
    data: &HomeData,
    events: &mut Vec<HomeEvent>,
    area: Area,
) -> Result<(), HomeRefusal> {
    let discovery = filable_topic(state, data, area)?.to_owned();
    let tender = finder_names(state, data, discovery, area);
    seal(state, events, tender);
    Ok(())
}

/// The Keepers file their area for an idle finder, at the first dawn from `keepers_by_day`
/// at which the Tender card is still open (V2 L1540, R63, H-late).
pub(crate) fn keepers_at_dawn(state: &mut HomeState, data: &HomeData, events: &mut Vec<HomeEvent>) {
    let rules = &data.tender;
    let due = (rules.keepers_by_day..=rules.weighing_day).contains(&state.ledger.day);
    let Some(discovery) = card_topic(state, data).map(str::to_owned) else {
        return;
    };
    if due && state.ledger.tenders.is_empty() {
        let tender = Tender {
            by_keepers: true,
            ..finder_names(state, data, discovery, rules.keepers_area)
        };
        seal(state, events, tender);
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
    let rivals = rival_answers(&finders, data, state.ledger.day);
    state.ledger.tenders.push(rivals.clone());
    state
        .ledger
        .discoveries
        .insert(finders.discovery.clone(), DiscoveryState::Docketed);
    events.push(filed_event(&rivals));
    state.ledger.weighing = Some(discovery_weighing(data, [finders, rivals]));
}

/// Loading a save refuses a Tender for anything but a research topic.
fn rival_answers(finders: &Tender, data: &HomeData, today: Day) -> Tender {
    let topic = data
        .jobs
        .research
        .topic(&finders.discovery)
        .unwrap_or_else(|| panic!("{} is not a research topic", finders.discovery));
    Tender {
        discovery: finders.discovery.clone(),
        faction: data.tender.rival,
        area: rival_area(finders.area, topic),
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

/// The area the rival names for `topic`: its usual one, or its other if the finder took it
/// (V2 L1541).
pub fn rival_area(finder: Area, topic: &TopicRules) -> Area {
    if finder == topic.rival_names {
        topic.rival_if_named
    } else {
        topic.rival_names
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

/// The finder's Tender of `discovery` naming `area`, dated today.
fn finder_names(state: &HomeState, data: &HomeData, discovery: String, area: Area) -> Tender {
    Tender {
        discovery,
        faction: data.tender.finder,
        area,
        day_filed: state.ledger.day,
        by_keepers: false,
    }
}

/// Files the finder's Tender: its finding is sealed and the Tender card closes (R64).
fn seal(state: &mut HomeState, events: &mut Vec<HomeEvent>, tender: Tender) {
    events.push(filed_event(&tender));
    state
        .ledger
        .discoveries
        .insert(tender.discovery.clone(), DiscoveryState::Sealed);
    state.ledger.tenders.push(tender);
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
            act, act_accepted, carried, dismiss_start_card, home, refusal, run_to_dawn,
            run_to_tick, start_day1, state_of,
        },
        time::{TICKS_PER_DAY, dawn_of, dusk_of},
        trace::run_to_block,
    };
    use af_sim::fixed::aether;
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
    fn the_rival_names_an_area_the_topic_has() {
        use Area::{People, Planet, Science, War};
        let data = HomeData::builtin().unwrap();
        for (discovery, answers) in [
            (
                "PLA-2c",
                [(People, Science), (Planet, People), (Science, People)],
            ),
            ("PLA-2d", [(War, Science), (Science, War), (Planet, War)]),
        ] {
            let row = data.entry(discovery).unwrap();
            let the_player_can_name: Vec<_> = row.uses.iter().map(|row| row.area).collect();
            assert_eq!(
                answers.map(|(finder, _)| finder).to_vec(),
                the_player_can_name
            );
            let topic = data.jobs.research.topic(discovery).unwrap();
            for (finder, rival) in answers {
                assert_eq!(rival_area(finder, topic), rival, "{discovery} {finder:?}");
                assert!(data.area_use(discovery, rival).is_some());
            }
        }
    }

    #[test]
    fn storm_salt_proved_first_goes_to_the_weighing_with_its_own_areas() {
        let mut s = home();
        dismiss_start_card(&mut s);
        let assign = HomeAction::Assign {
            bench: BenchId(0),
            job: JobChoice::Research {
                discovery: "PLA-2d".into(),
            },
        };
        assert_eq!(refusal(&act(&mut s, assign)), None);
        run_to_tick(&mut s, dusk_of(10) + 1);
        let offered = options(&state_of(&s), s.data());
        assert_eq!(
            offered.iter().map(|x| x.area).collect::<Vec<_>>(),
            [Area::War, Area::Science, Area::Planet]
        );
        assert_eq!(
            refusal(&act(&mut s, HomeAction::FileTender { area: Area::People })),
            Some(HomeRefusal::NotOffered)
        );
        act(&mut s, HomeAction::FileTender { area: Area::War });
        run_to_tick(&mut s, dawn_of(11) + 1);
        let weighed = &s.ledger().weighing.as_ref().unwrap().tenders;
        assert_eq!(
            (weighed[0].discovery.as_str(), weighed[1].discovery.as_str()),
            ("PLA-2d", "PLA-2d")
        );
        assert_eq!(weighed[1].area, Area::Science);
    }

    #[test]
    fn the_keepers_file_storm_salt_for_the_planet_and_the_rival_answers_war() {
        let mut s = home();
        dismiss_start_card(&mut s);
        let assign = HomeAction::Assign {
            bench: BenchId(0),
            job: JobChoice::Research {
                discovery: "PLA-2d".into(),
            },
        };
        act_accepted(&mut s, assign);
        run_to_tick(&mut s, dawn_of(11) + 1);
        let filed: Vec<_> = s
            .ledger()
            .tenders
            .iter()
            .map(|t| (t.discovery.as_str(), t.area, t.by_keepers))
            .collect();
        assert_eq!(
            filed,
            [("PLA-2d", Area::Planet, true), ("PLA-2d", Area::War, false)]
        );
        assert_eq!(s.ledger().discoveries["PLA-2d"], DiscoveryState::Docketed);
        assert!(!s.ledger().prompts.contains(&Prompt::Tender));

        run_to_block(&mut s, TICKS_PER_DAY * 5);
        act_accepted(&mut s, HomeAction::GoToWeighing);
        run_to_block(&mut s, TICKS_PER_DAY);
        let won = carried(Faction::Tidewardens);
        act_accepted(&mut s, HomeAction::RecordWeighing(won));
        let covenant = s.ledger().covenant.as_ref().expect("the Say's covenant");
        assert_eq!(covenant.use_id, "PLA-2d.Planet");
        assert_eq!(s.income_per_day(), aether(14));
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
        let discovery = "PLA-2c".into();
        assert_eq!(s.ledger().prompts, [Prompt::QuietSay { discovery }]);
        assert_eq!(s.ledger().day, 16);
    }
}

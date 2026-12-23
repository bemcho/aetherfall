//! What Home learns from a battle that has ended.

use std::collections::BTreeMap;

use af_sim::{
    AnchorId, AnchorPart, LossCause, Seat, Sim, SimEvent, Tick,
    fixed::{AETHER60_PER_AETHER, Aether60},
};

use crate::{
    data::{WeighRules, loss_cause},
    ids::PerFaction,
    weighing::WeighingReport,
};

/// Counts what only the events of a step tell. Call `observe` directly beside `Sim::step`: the
/// next step clears the events, so a step not observed by then is lost to the tally.
#[derive(Clone, Default, Debug)]
pub struct BattleTally {
    observed_tick: Option<Tick>,
    squads_lost: BTreeMap<(Seat, LossCause), u16>,
    anchors_destroyed: BTreeMap<AnchorId, Seat>,
}

impl BattleTally {
    /// Counts a step once, however often it is called: after the last step the tick stands still
    /// and the events stay until `Sim::step` is called again.
    pub fn observe(&mut self, sim: &Sim) {
        if self.observed_tick == Some(sim.tick()) {
            return;
        }
        self.observed_tick = Some(sim.tick());
        for &event in sim.events() {
            match event {
                SimEvent::SquadLost { seat, cause, .. } => {
                    *self.squads_lost.entry((seat, cause)).or_default() += 1;
                }
                SimEvent::AnchorOffline { anchor, part } => self.credit_anchor(sim, anchor, part),
                _ => {}
            }
        }
    }

    /// An anchor counts once, for the seat whose hit brought its first part to 0 HP.
    fn credit_anchor(&mut self, sim: &Sim, id: AnchorId, part: AnchorPart) {
        let anchor = &sim.anchors()[usize::from(id.0)];
        let body = match part {
            AnchorPart::Pylon => &anchor.pylon,
            AnchorPart::Core => &anchor.core,
        };
        if !body.alive()
            && let Some(seat) = body.last_hit_by
        {
            self.anchors_destroyed.entry(id).or_insert(seat);
        }
    }

    fn anchors_destroyed_by(&self, seat: Seat) -> u16 {
        let count = self
            .anchors_destroyed
            .values()
            .filter(|&&destroyer| destroyer == seat)
            .count();
        u16::try_from(count).expect("a map has few anchors")
    }

    fn squads_lost_to(&self, seat: Seat, causes: &[LossCause]) -> u16 {
        self.squads_lost
            .iter()
            .filter(|((loser, cause), _)| *loser == seat && causes.contains(cause))
            .map(|(_, &count)| count)
            .sum()
    }
}

/// The match in Home's terms; `None` while it runs.
///
/// # Panics
/// Panics if the rules name a loss cause that `HomeData` would have refused, or if a purse in
/// whole Aether, with what the battle paid into it, exceeds `i32::MAX`.
pub fn report_from_battle(
    sim: &Sim,
    tally: &BattleTally,
    rules: &WeighRules,
) -> Option<WeighingReport> {
    let outcome = sim.outcome()?;
    let storm = hands_lost_causes(rules);
    Some(WeighingReport {
        winner: outcome.winner.map(|seat| sim.player(seat).faction),
        reason: outcome.reason,
        end_tick: outcome.tick,
        standing: by_faction(sim, |seat| outcome.standing[seat.index()]),
        anchors_destroyed: by_faction(sim, |seat| tally.anchors_destroyed_by(seat)),
        hands_lost: by_faction(sim, |seat| tally.squads_lost_to(seat, &storm)),
        aether_at_bell: by_faction(sim, |seat| whole_aether(sim.player(seat).aether)),
    })
}

fn hands_lost_causes(rules: &WeighRules) -> Vec<LossCause> {
    rules
        .hands_lost_causes
        .iter()
        .map(|name| loss_cause(name).expect("validated loss cause"))
        .collect()
}

fn by_faction<T: Copy + Default>(sim: &Sim, value: impl Fn(Seat) -> T) -> PerFaction<T> {
    let mut by_faction = PerFaction::default();
    for seat in Seat::BOTH {
        by_faction.set(sim.player(seat).faction, value(seat));
    }
    by_faction
}

fn whole_aether(purse: Aether60) -> i32 {
    i32::try_from(purse / AETHER60_PER_AETHER).expect("a purse in whole Aether fits i32")
}

#[cfg(test)]
mod tests {
    use af_sim::{
        Action, Command, Target,
        data::GameData,
        ids::Faction::{self, Ironcrown, Tidewardens},
        outcome::EndReason::{self, Surrender, Timeout},
        testkit::{BELLWETHER, THE_SINK, kill, sim, spawn},
        trace::{CommandLog, Ending, Scenario, SquadSpawn},
    };

    use super::*;
    use crate::{
        data::HomeData,
        weighing::{ResultName, aether_home, dissent_to, notes_earned, result_name},
    };

    const ANCHOR: AnchorId = AnchorId(4);
    /// 8:00, from which a surrender pays a Dissent.
    const EIGHT_MINUTES: Tick = 9_600;

    fn rules() -> WeighRules {
        HomeData::builtin().unwrap().weighing
    }

    /// West is Ironcrown and East Tidewardens; their squads are 120 m apart on Bellwether.
    fn west(unit: &str, row: u16) -> SquadSpawn {
        spawn(Seat::West, unit, BELLWETHER.0, 7, row)
    }

    fn east(unit: &str, row: u16) -> SquadSpawn {
        spawn(Seat::East, unit, BELLWETHER.0, 67, row)
    }

    fn one_a_side() -> Vec<SquadSpawn> {
        vec![west("Bulwark Squad", 37), east("Tideline Skirmishers", 37)]
    }

    fn timed(squads: Vec<SquadSpawn>, time_limit_s: u32) -> Scenario {
        Scenario {
            squads,
            ending: Some(Ending { time_limit_s }),
            ..Scenario::default()
        }
    }

    fn watched_step(sim: &mut Sim, tally: &mut BattleTally, commands: &[Command]) {
        sim.step(commands);
        tally.observe(sim);
    }

    fn watch_to(sim: &mut Sim, tally: &mut BattleTally, tick: Tick) {
        while sim.tick() < tick && sim.outcome().is_none() {
            watched_step(sim, tally, &[]);
        }
    }

    fn surrender(sim: &mut Sim, tally: &mut BattleTally, seat: Seat) {
        let command = Command {
            tick: sim.tick(),
            seat,
            action: Action::Surrender,
        };
        watched_step(sim, tally, &[command]);
    }

    fn reported(sim: &Sim, tally: &BattleTally) -> WeighingReport {
        report_from_battle(sim, tally, &rules()).expect("the battle has ended")
    }

    /// Runs a scenario to its own end.
    fn watched_battle(scenario: Scenario) -> (Sim, BattleTally) {
        let mut battle = sim(scenario);
        let mut tally = BattleTally::default();
        watch_to(&mut battle, &mut tally, EIGHT_MINUTES);
        (battle, tally)
    }

    fn fought_out(scenario: Scenario) -> WeighingReport {
        let (battle, tally) = watched_battle(scenario);
        reported(&battle, &tally)
    }

    /// West's only squad stands on Bellwether's north half, which detaches under it on tick
    /// 1,199, the last one of 60 seconds. East's stands on the south half.
    fn west_falls_on_the_last_tick() -> Scenario {
        let mut scenario = timed(
            vec![west("Bulwark Squad", 37), east("Tideline Skirmishers", 40)],
            60,
        );
        // The north half's Core is down on tick 900, and its countdown is 15 s.
        scenario.hits = kill(Target::Core(ANCHOR), 1600, 100, Seat::East);
        scenario
    }

    fn surrendered(scenario: Scenario, seat: Seat) -> WeighingReport {
        let mut battle = sim(scenario);
        let mut tally = BattleTally::default();
        surrender(&mut battle, &mut tally, seat);
        reported(&battle, &tally)
    }

    fn per_faction<T>(ironcrown: T, tidewardens: T) -> PerFaction<T> {
        PerFaction {
            tidewardens,
            ironcrown,
        }
    }

    #[test]
    fn there_is_no_report_before_the_end() {
        let mut battle = sim(timed(one_a_side(), 10));
        let mut tally = BattleTally::default();
        watch_to(&mut battle, &mut tally, 100);
        assert_eq!(report_from_battle(&battle, &tally, &rules()), None);
        surrender(&mut battle, &mut tally, Seat::West);
        assert!(report_from_battle(&battle, &tally, &rules()).is_some());
    }

    #[test]
    fn every_end_of_a_battle_has_its_result_for_home() {
        type Expected = (Option<Faction>, EndReason, ResultName, Option<Faction>, u16);
        let shieldline_against_skirmishers = vec![
            west("Shieldline Engineers", 37),
            east("Tideline Skirmishers", 37),
        ];
        let two_bulwarks_against_skirmishers = vec![
            west("Bulwark Squad", 37),
            west("Bulwark Squad", 40),
            east("Tideline Skirmishers", 37),
        ];
        let cases: [(WeighingReport, Expected); 6] = [
            // A surrender before 8:00.
            (
                surrendered(timed(one_a_side(), 900), Seat::West),
                (Some(Tidewardens), Surrender, ResultName::SetDown, None, 3),
            ),
            // East has no squad: wiped out on the first step.
            (
                fought_out(timed(vec![west("Bulwark Squad", 37)], 900)),
                (Some(Ironcrown), Surrender, ResultName::SetDown, None, 2),
            ),
            // Neither side has one.
            (
                fought_out(timed(Vec::new(), 900)),
                (None, Surrender, ResultName::Unweighed, None, 2),
            ),
            // Time, 130 against 110: the loser has at least half.
            (
                fought_out(timed(one_a_side(), 1)),
                (
                    Some(Ironcrown),
                    Timeout,
                    ResultName::WeighedClose,
                    Some(Tidewardens),
                    2,
                ),
            ),
            // Time, 260 against 110.
            (
                fought_out(timed(two_bulwarks_against_skirmishers, 1)),
                (
                    Some(Ironcrown),
                    Timeout,
                    ResultName::Weighed,
                    Some(Tidewardens),
                    2,
                ),
            ),
            // Time, 110 against 110.
            (
                fought_out(timed(shieldline_against_skirmishers, 1)),
                (None, Timeout, ResultName::Unweighed, None, 2),
            ),
        ];

        for (report, (winner, reason, result, dissent, notes)) in cases {
            let rules = rules();
            assert_eq!((report.winner, report.reason), (winner, reason));
            assert_eq!(result_name(&report, &rules), result, "{report:?}");
            assert_eq!(dissent_to(&report, &rules), dissent, "{report:?}");
            assert_eq!(notes_earned(&report, Tidewardens, &rules), notes);
        }
    }

    #[test]
    fn standing_end_tick_and_the_purse_at_the_bell_are_reported_by_faction() {
        let mut scenario = timed(one_a_side(), 1);
        scenario.aether = Some([410, 280]);
        let report = fought_out(scenario);
        assert_eq!(report.end_tick, 20);
        assert_eq!(report.standing, per_faction(130, 110));
        assert_eq!(report.aether_at_bell, per_faction(410, 280));
        assert_eq!(aether_home(&report, Tidewardens, &rules()), 280);
    }

    #[test]
    fn a_surrender_pays_a_dissent_from_8_minutes_on() {
        let surrender_at = |end_tick: Tick| {
            let report = surrendered(
                Scenario {
                    start_tick: end_tick - 1,
                    squads: one_a_side(),
                    ..Scenario::default()
                },
                Seat::West,
            );
            assert_eq!(report.end_tick, end_tick);
            dissent_to(&report, &rules())
        };
        assert_eq!(surrender_at(EIGHT_MINUTES - 1), None);
        assert_eq!(surrender_at(EIGHT_MINUTES), Some(Ironcrown));
    }

    /// Today's rule: a side wiped out has surrendered, so before 8:00 it pays no Dissent.
    #[test]
    fn a_side_wiped_out_before_8_minutes_pays_no_dissent() {
        let wiped_out_at = |end_tick: Tick| {
            let mut scenario = timed(vec![west("Bulwark Squad", 37)], 900);
            scenario.start_tick = end_tick - 1;
            let mut battle = sim(scenario);
            let mut tally = BattleTally::default();
            watched_step(&mut battle, &mut tally, &[]);
            let report = reported(&battle, &tally);
            assert_eq!((report.reason, report.end_tick), (Surrender, end_tick));
            dissent_to(&report, &rules())
        };
        assert_eq!(wiped_out_at(EIGHT_MINUTES - 1), None);
        assert_eq!(wiped_out_at(EIGHT_MINUTES), Some(Tidewardens));
    }

    #[test]
    fn a_squad_that_falls_with_its_section_on_the_last_tick_no_longer_stands() {
        let (battle, tally) = watched_battle(west_falls_on_the_last_tick());
        let report = reported(&battle, &tally);
        assert_eq!(
            (report.winner, report.reason, report.end_tick),
            (Some(Tidewardens), Surrender, 1_200)
        );
        assert_eq!(report.standing, per_faction(0, 110));
        assert_eq!(Seat::BOTH.map(|seat| battle.standing(seat)), [0, 110]);
        assert_eq!(report.hands_lost, per_faction(1, 0));
    }

    #[test]
    fn a_step_observed_again_is_not_counted_again() {
        let (battle, mut tally) = watched_battle(west_falls_on_the_last_tick());
        tally.observe(&battle);
        assert_eq!(reported(&battle, &tally).hands_lost, per_faction(1, 0));
    }

    #[test]
    fn a_squad_lost_to_the_storm_is_hands_lost() {
        let mut battle = sim(Scenario {
            squads: vec![
                // Flooded on The Sink, it is gone by tick 4,352.
                spawn(Seat::West, "Shieldline Engineers", THE_SINK.0, 20, 10),
                east("Tideline Skirmishers", 37),
            ],
            ..Scenario::default()
        });
        let mut tally = BattleTally::default();
        watch_to(&mut battle, &mut tally, 4_400);
        surrender(&mut battle, &mut tally, Seat::East);
        assert_eq!(reported(&battle, &tally).hands_lost, per_faction(1, 0));
    }

    #[test]
    fn a_squad_lost_in_combat_is_not_hands_lost_unless_the_rules_say_so() {
        let log = CommandLog::from_text(include_str!(
            "../../af_sim/tests/fixtures/plateau_firefight.log"
        ))
        .unwrap();
        let mut battle = Sim::new(GameData::builtin(), &log.setup).unwrap();
        let mut tally = BattleTally::default();
        while battle.tick() < 3_600 {
            let commands = log.for_tick(battle.tick());
            watched_step(&mut battle, &mut tally, commands);
        }
        surrender(&mut battle, &mut tally, Seat::West);
        assert_eq!(reported(&battle, &tally).hands_lost, per_faction(0, 0));

        // Only West's squad 4 is left of the four a side.
        let mut counting_combat = rules();
        counting_combat.hands_lost_causes = vec!["Combat".to_owned()];
        let report = report_from_battle(&battle, &tally, &counting_combat).unwrap();
        assert_eq!(report.hands_lost, per_faction(3, 4));
    }

    #[test]
    fn an_anchor_counts_once_for_the_seat_that_brought_its_first_part_down() {
        let mut battle = sim(Scenario {
            squads: one_a_side(),
            hits: [
                kill(Target::Pylon(ANCHOR), 1200, 100, Seat::West),
                kill(Target::Core(ANCHOR), 1600, 100, Seat::East),
            ]
            .concat(),
            ..Scenario::default()
        });
        let mut tally = BattleTally::default();
        watch_to(&mut battle, &mut tally, 1_000);
        let anchor = battle.anchors()[usize::from(ANCHOR.0)];
        assert!(!anchor.pylon.alive() && !anchor.core.alive());
        surrender(&mut battle, &mut tally, Seat::East);
        assert_eq!(
            reported(&battle, &tally).anchors_destroyed,
            per_faction(1, 0)
        );
    }

    #[test]
    fn an_anchor_destroyed_on_the_last_step_still_counts() {
        // The Pylon reaches 0 on tick 699, the last one of 35 seconds.
        let mut scenario = timed(one_a_side(), 35);
        scenario.hits = kill(Target::Pylon(ANCHOR), 1200, 100, Seat::West);
        let report = fought_out(scenario);
        assert_eq!(report.end_tick, 700);
        assert_eq!(report.anchors_destroyed, per_faction(1, 0));
    }
}

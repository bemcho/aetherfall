//! The match report and verdict in Home's terms.

use crate::{data::WeighRules, ids::PerFaction};
use af_sim::{fixed::Tick, ids::Faction, outcome::EndReason};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeighingReport {
    pub winner: Option<Faction>,
    pub reason: EndReason,
    pub end_tick: Tick,
    pub standing: PerFaction<i32>,
    pub anchors_destroyed: PerFaction<u16>,
    pub hands_lost: PerFaction<u16>,
    pub aether_at_bell: PerFaction<i32>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Serialize, Deserialize)]
pub enum ResultName {
    Carried,
    SetDown,
    WeighedClose,
    Weighed,
    Unweighed,
}

/// Interpret the match outcome using Home's verdict table.
pub fn result_name(report: &WeighingReport, rules: &WeighRules) -> ResultName {
    let Some(winner) = report.winner else {
        return ResultName::Unweighed;
    };

    match report.reason {
        EndReason::CommandCore => ResultName::Carried,
        EndReason::Surrender => ResultName::SetDown,
        EndReason::Timeout => {
            let loser = match winner {
                Faction::Tidewardens => Faction::Ironcrown,
                Faction::Ironcrown => Faction::Tidewardens,
            };
            let loser_standing = i64::from(report.standing.get(loser));
            let winner_standing = i64::from(report.standing.get(winner));
            if loser_standing * i64::from(rules.close_ratio_x) >= winner_standing {
                ResultName::WeighedClose
            } else {
                ResultName::Weighed
            }
        }
    }
}

/// Award participation Notes and the configured bonus to the winner.
///
/// # Panics
/// Panics if the winner's total Notes exceed `u16::MAX`.
pub fn notes_earned(report: &WeighingReport, player: Faction, rules: &WeighRules) -> u16 {
    if report.winner == Some(player) {
        rules
            .notes_taking_part
            .checked_add(rules.notes_win)
            .expect("participation and win Notes must fit in u16")
    } else {
        rules.notes_taking_part
    }
}

/// Display the player's storm losses and the Notes earned in their home field.
///
/// # Panics
/// Panics if the rules omit the player's home field or the earned Notes exceed `u16::MAX`.
pub fn result_lines(report: &WeighingReport, player: Faction, rules: &WeighRules) -> [String; 2] {
    let field = rules
        .home_fields
        .iter()
        .find_map(|&(faction, field)| (faction == player).then_some(field))
        .expect("validated weighing rules assign each faction a home field");
    let hands_lost = report.hands_lost.get(player);
    let notes = notes_earned(report, player, rules);
    [
        format!("Hands lost to the storm: {hands_lost}"),
        format!("Notes earned: {field:?} {notes}"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        data::HomeData,
        testkit::{weighing_report, weighing_report_with_storm_losses},
    };
    use af_cards::use_row::Field;
    use af_sim::{
        ids::Faction::{Ironcrown, Tidewardens},
        outcome::EndReason::{CommandCore, Surrender, Timeout},
    };

    fn rules() -> WeighRules {
        HomeData::builtin().unwrap().weighing
    }

    #[test]
    fn a_command_core_win_is_carried_and_a_surrender_is_set_down() {
        let rules = rules();
        let core_win = weighing_report(Some(Tidewardens), CommandCore, 600, 0);
        let surrender = weighing_report(Some(Ironcrown), Surrender, 600, 600);
        assert_eq!(result_name(&core_win, &rules), ResultName::Carried);
        assert_eq!(result_name(&surrender, &rules), ResultName::SetDown);
    }

    #[test]
    fn a_timeout_with_the_loser_under_half_is_weighed() {
        let rules = rules();
        for (winner_standing, loser_standing) in [(1050, 450), (900, 449)] {
            let report =
                weighing_report(Some(Tidewardens), Timeout, winner_standing, loser_standing);
            assert_eq!(result_name(&report, &rules), ResultName::Weighed);
        }
    }

    #[test]
    fn a_loser_at_exactly_half_is_weighed_close() {
        let mut rules = rules();
        let tidewardens_win = weighing_report(Some(Tidewardens), Timeout, 900, 450);
        let ironcrown_win = weighing_report(Some(Ironcrown), Timeout, 450, 900);
        assert_eq!(
            result_name(&tidewardens_win, &rules),
            ResultName::WeighedClose
        );
        assert_eq!(
            result_name(&ironcrown_win, &rules),
            ResultName::WeighedClose
        );

        let report = weighing_report(Some(Tidewardens), Timeout, i32::MAX, i32::MAX / 3 + 1);
        assert_eq!(result_name(&report, &rules), ResultName::Weighed);
        rules.close_ratio_x = 3;
        assert_eq!(result_name(&report, &rules), ResultName::WeighedClose);
    }

    #[test]
    fn a_draw_is_unweighed_whatever_its_reason() {
        let rules = rules();
        for reason in [Timeout, CommandCore, Surrender] {
            let report = weighing_report(None, reason, 600, 600);
            assert_eq!(result_name(&report, &rules), ResultName::Unweighed);
        }
    }

    #[test]
    fn notes_are_two_for_taking_part_and_one_more_for_a_win() {
        let mut rules = rules();
        let win = weighing_report(Some(Tidewardens), CommandCore, 600, 0);
        let loss = weighing_report(Some(Ironcrown), CommandCore, 0, 600);
        let draw = weighing_report(None, Timeout, 600, 600);
        assert_eq!(notes_earned(&win, Tidewardens, &rules), 3);
        assert_eq!(notes_earned(&loss, Tidewardens, &rules), 2);
        assert_eq!(notes_earned(&draw, Tidewardens, &rules), 2);

        rules.notes_taking_part = 4;
        rules.notes_win = 2;
        assert_eq!(notes_earned(&win, Tidewardens, &rules), 6);
        assert_eq!(notes_earned(&draw, Tidewardens, &rules), 4);
    }

    #[test]
    fn the_two_result_lines_read_as_v2_writes_them() {
        let mut rules = rules();
        let report = weighing_report_with_storm_losses();
        assert_eq!(
            result_lines(&report, Tidewardens, &rules),
            ["Hands lost to the storm: 2", "Notes earned: PLA 3"]
        );
        assert_eq!(
            result_lines(&report, Ironcrown, &rules),
            ["Hands lost to the storm: 3", "Notes earned: ENG 2"]
        );

        rules.home_fields = vec![(Ironcrown, Field::PLA), (Tidewardens, Field::ENG)];
        assert_eq!(
            result_lines(&report, Tidewardens, &rules),
            ["Hands lost to the storm: 2", "Notes earned: ENG 3"]
        );
    }
}

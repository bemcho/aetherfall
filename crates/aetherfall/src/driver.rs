//! Constructs the starting match from game data, a scenario or a replay.

use std::{fs, path::Path};

use af_sim::{
    Action, Seat, Sim,
    data::GameData,
    trace::{CommandLog, MatchSetup, Scenario},
};
use bevy::{log::warn, prelude::Resource};

use crate::args::Flags;

#[derive(Resource)]
pub struct Match {
    pub sim: Sim,
    pub human: Seat,
    pub log: CommandLog,
    pub outbox: Vec<Action>,
}

pub(crate) fn build_match(flags: &Flags) -> Result<Match, String> {
    let data = match &flags.data {
        Some(dir) => {
            GameData::from_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))?
        }
        None => GameData::builtin(),
    };
    let (source, log) = if let Some(path) = &flags.replay {
        let log = CommandLog::from_text(&read_file(path)?)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        if log.data_hash != data.hash() {
            warn!("the log was recorded with other data");
        }
        (path.display().to_string(), log)
    } else {
        let (source, scenario) = match &flags.scenario {
            Some(path) => {
                let scenario = ron::from_str::<Scenario>(&read_file(path)?)
                    .map_err(|error| format!("{}: {error}", path.display()))?;
                (path.display().to_string(), scenario)
            }
            None => ("--scenario".to_owned(), Scenario::default()),
        };
        let setup = MatchSetup {
            seed: flags.seed,
            scenario,
        };
        (source, CommandLog::new(data.hash(), setup))
    };
    let sim = Sim::new(data, &log.setup).map_err(|error| format!("{source}: {error}"))?;
    Ok(Match {
        sim,
        human: flags.seat,
        log,
        outbox: Vec::new(),
    })
}

fn read_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use bevy::log::{Level, tracing, tracing_subscriber};

    use super::*;
    use crate::{args, tests::Scratch};

    fn flags(args: &[&str]) -> Flags {
        let argv = std::iter::once(crate::GAME_ID)
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect::<Vec<_>>();
        args::parse(&argv).unwrap()
    }

    #[test]
    fn a_match_is_built_from_the_scenario_file() {
        let scenario = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data/scenarios/skeleton.ron"
        );
        let game = build_match(&flags(&["--scenario", scenario])).unwrap();
        assert_eq!(game.sim.squads().count(), 1);
        assert_eq!(game.human, Seat::West);
        assert_eq!(game.log.data_hash, GameData::builtin().hash());
        assert!(game.log.commands.is_empty());
        assert!(game.outbox.is_empty());
    }

    #[test]
    fn a_match_without_a_scenario_has_seven_decks_and_no_squads() {
        let game = build_match(&flags(&[])).unwrap();
        assert_eq!(game.sim.islands().len(), 7);
        assert_eq!(game.sim.squads().count(), 0);
    }

    #[test]
    fn a_replay_takes_its_setup_from_the_log() {
        let fixture = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../af_sim/tests/fixtures/skeleton_walk.log"
        );
        let game = build_match(&flags(&["--replay", fixture])).unwrap();
        assert_eq!(game.sim.squads().count(), 1);
        assert_eq!(game.log.commands.len(), 3);
    }

    #[test]
    fn a_replay_with_other_data_warns_and_still_builds_the_match() {
        let scratch = Scratch::new("replay-data-warning");
        let replay = scratch.0.join("replay.log");
        let warnings = scratch.0.join("warnings.log");
        let log = CommandLog::new(
            GameData::builtin().hash() ^ 1,
            MatchSetup {
                seed: 1,
                scenario: Scenario {
                    start_tick: 10,
                    ..Scenario::default()
                },
            },
        );
        fs::write(&replay, log.to_text()).unwrap();

        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(Level::WARN)
            .with_writer(fs::File::create(&warnings).unwrap())
            .finish();
        let game = tracing::subscriber::with_default(subscriber, || {
            build_match(&flags(&["--replay", replay.to_str().unwrap()])).unwrap()
        });
        assert_eq!(game.sim.tick(), 10);
        assert_eq!(game.log, log);
        let warning = fs::read_to_string(warnings).unwrap();
        assert!(
            warning.contains("the log was recorded with other data"),
            "{warning}"
        );
    }

    #[test]
    fn a_missing_or_broken_file_is_named() {
        let scratch = Scratch::new("match-files");
        let missing = scratch.0.join("nope.ron");
        let scenario_flags = flags(&["--scenario", missing.to_str().unwrap()]);
        let error = build_match(&scenario_flags).err().unwrap();
        assert!(error.contains("nope.ron"), "{error}");

        let error = build_match(&flags(&["--data", scratch.0.to_str().unwrap()]))
            .err()
            .unwrap();
        assert!(error.contains("balance.ron"), "{error}");

        std::fs::write(&missing, "(").unwrap();
        let error = build_match(&scenario_flags).err().unwrap();
        assert!(error.contains("nope.ron"), "{error}");
    }
}

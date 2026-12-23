//! Serializable match setup, command logs and replay hashes.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    AnchorId, Command, Seat, SetupError, Sim, Tick,
    data::GameData,
    hash::LAYOUT_VERSION,
    squad::{Dest, Target},
};

const LOG_PREFIX: &str = "aetherfall-log 1 data=";

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatchSetup {
    pub seed: u64,
    pub scenario: Scenario,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scenario {
    pub start_tick: Tick,
    pub aether: Option<[i32; 2]>,
    pub squads: Vec<SquadSpawn>,
    // Left out when empty, so a log recorded before these fields existed records the same bytes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hits: Vec<ScriptedHit>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub holders: Vec<(AnchorId, Seat)>,
    /// Without one only a surrender ends the match.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ending: Option<Ending>,
}

/// The further ways a match can end: a side wiped out, or time.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ending {
    pub time_limit_s: u32,
}

/// A hit applied on `tick` as if `by` had fired it (architecture 3.12).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptedHit {
    pub tick: Tick,
    pub target: Target,
    pub hp: i32,
    pub by: Seat,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SquadSpawn {
    pub seat: Seat,
    pub unit: String,
    pub at: Dest,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CommandLog {
    pub data_hash: u64,
    pub setup: MatchSetup,
    pub commands: Vec<Command>,
}

impl CommandLog {
    pub fn new(data_hash: u64, setup: MatchSetup) -> CommandLog {
        Self {
            data_hash,
            setup,
            commands: Vec::new(),
        }
    }

    pub fn push(&mut self, command: Command) {
        assert!(
            self.commands
                .last()
                .is_none_or(|last| last.tick <= command.tick),
            "commands must be stamped in non-decreasing tick order"
        );
        self.commands.push(command);
    }

    pub fn for_tick(&self, tick: Tick) -> &[Command] {
        let start = self.commands.partition_point(|command| command.tick < tick);
        let rest = &self.commands[start..];
        let len = rest.partition_point(|command| command.tick == tick);
        &rest[..len]
    }

    pub fn to_text(&self) -> String {
        let mut text = format!("{LOG_PREFIX}{:016x}\n", self.data_hash);
        writeln!(
            text,
            "{}",
            ron::to_string(&self.setup).expect("serializable match setup")
        )
        .unwrap();
        for command in &self.commands {
            writeln!(
                text,
                "{}",
                ron::to_string(command).expect("serializable command")
            )
            .unwrap();
        }
        text
    }

    pub fn from_text(text: &str) -> Result<CommandLog, String> {
        let mut lines = text.lines();
        let data_hash = lines
            .next()
            .and_then(|line| line.strip_prefix(LOG_PREFIX))
            .and_then(parse_hash)
            .ok_or("line 1: expected aetherfall-log 1 data=<16 hex digits>")?;
        let setup = parse_ron(2, lines.next().ok_or("line 2: missing match setup")?)?;
        let mut log = CommandLog::new(data_hash, setup);
        for (index, line) in lines.enumerate() {
            let number = index + 3;
            let command: Command = parse_ron(number, line)?;
            if log
                .commands
                .last()
                .is_some_and(|last| last.tick > command.tick)
            {
                return Err(format!(
                    "line {number}: command tick precedes the previous command"
                ));
            }
            log.push(command);
        }
        Ok(log)
    }
}

fn parse_ron<T: DeserializeOwned>(line: usize, text: &str) -> Result<T, String> {
    ron::from_str(text).map_err(|error| format!("line {line}: {error}"))
}

fn parse_hash(text: &str) -> Option<u64> {
    if text.len() != 16 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(text, 16).ok()
}

pub fn hash_line(tick: Tick, hash: u64) -> String {
    format!("{tick} {hash:016x}")
}

pub fn run_log(data: GameData, log: &CommandLog, until: Tick) -> Vec<String> {
    try_run_log(data, log, until).unwrap_or_else(|error| panic!("{error}"))
}

/// Replays a log up to `until` or the end of its match, and returns an invalid match setup to
/// the caller.
pub fn try_run_log(
    data: GameData,
    log: &CommandLog,
    until: Tick,
) -> Result<Vec<String>, SetupError> {
    let cadence = data.balance.match_rules.hash_every_ticks;
    let mut sim = Sim::new(data, &log.setup)?;
    let mut lines = Vec::new();
    while sim.tick() < until && sim.outcome().is_none() {
        sim.step(log.for_tick(sim.tick()));
        let tick = sim.tick();
        if tick == until || sim.outcome().is_some() || tick.is_multiple_of(cadence) {
            lines.push(hash_line(tick, sim.state_hash()));
        }
    }
    Ok(lines)
}

pub fn hashes_text(lines: &[String]) -> String {
    let mut text = format!("layout {LAYOUT_VERSION}\n");
    for line in lines {
        writeln!(text, "{line}").unwrap();
    }
    text
}

pub fn read_fixture(text: &str) -> Result<(u32, Vec<String>), String> {
    let mut lines = text.lines();
    let layout = lines
        .next()
        .and_then(|line| line.strip_prefix("layout "))
        .and_then(|layout| layout.parse().ok())
        .ok_or("line 1: expected layout <version>")?;
    let lines = lines
        .enumerate()
        .map(|(index, line)| {
            if let Some((tick, hash)) = line.split_once(' ')
                && tick.parse::<Tick>().is_ok()
                && parse_hash(hash).is_some()
            {
                Ok(line.to_owned())
            } else {
                Err(format!(
                    "line {}: expected <tick> <16 hex digits>",
                    index + 2
                ))
            }
        })
        .collect::<Result<_, _>>()?;
    Ok((layout, lines))
}

/// Compares validated hash lines and returns the first differing tick and its hashes.
pub fn first_difference<'a>(
    expected: &'a [String],
    actual: &'a [String],
) -> Option<(Tick, Option<&'a str>, Option<&'a str>)> {
    let index = expected
        .iter()
        .zip(actual)
        .take_while(|(a, b)| a == b)
        .count();
    let recorded = expected.get(index).map(|line| hash_line_parts(line));
    let replayed = actual.get(index).map(|line| hash_line_parts(line));
    let tick = recorded
        .into_iter()
        .chain(replayed)
        .map(|(tick, _)| tick)
        .min()?;
    let hash_at_tick = |(line_tick, hash)| (line_tick == tick).then_some(hash);
    Some((
        tick,
        recorded.and_then(hash_at_tick),
        replayed.and_then(hash_at_tick),
    ))
}

fn hash_line_parts(line: &str) -> (Tick, &str) {
    let (tick, hash) = line.split_once(' ').expect("validated hash line");
    (tick.parse().expect("validated hash tick"), hash)
}

pub fn assert_lines_match(expected: &[String], actual: &[String]) {
    if let Some((tick, recorded, replayed)) = first_difference(expected, actual) {
        match (recorded, replayed) {
            (Some(recorded), None) => panic!("missing hash line at tick {tick}: {recorded}"),
            (None, Some(replayed)) => panic!("extra hash line at tick {tick}: {replayed}"),
            (Some(recorded), Some(replayed)) => {
                panic!("hash mismatch at tick {tick}: recorded {recorded} replayed {replayed}")
            }
            (None, None) => unreachable!("a differing tick has at least one hash"),
        }
    }
}

pub fn print_recording(tag: &str, lines: &[String]) {
    println!();
    for line in lines {
        println!("TRACE {tag} {line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Action, SquadId,
        outcome::{EndReason, Outcome},
    };

    fn log(ticks: &[Tick]) -> CommandLog {
        let scenario = ron::from_str(include_str!("../../../data/scenarios/skeleton.ron")).unwrap();
        let data = GameData::builtin();
        let mut log = CommandLog::new(data.hash(), MatchSetup { seed: 1, scenario });
        for &tick in ticks {
            log.push(Command {
                tick,
                seat: Seat::West,
                action: Action::Stop {
                    squads: vec![SquadId(1)],
                },
            });
        }
        log
    }

    fn ticks_of(lines: &[String]) -> Vec<&str> {
        lines
            .iter()
            .map(|line| line.split_once(' ').unwrap().0)
            .collect()
    }

    fn replayed_end(log: &CommandLog, until: Tick) -> Option<Outcome> {
        let mut sim = Sim::new(GameData::builtin(), &log.setup).unwrap();
        while sim.tick() < until && sim.outcome().is_none() {
            sim.step(log.for_tick(sim.tick()));
        }
        sim.outcome().copied()
    }

    #[test]
    fn a_log_survives_its_text() {
        let log = log(&[1, 60, 200]);
        let text = log.to_text();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(
            lines[0],
            format!("aetherfall-log 1 data={:016x}", log.data_hash)
        );
        assert_eq!(lines.len(), 5);
        assert_eq!(CommandLog::from_text(&text), Ok(log));
    }

    #[test]
    fn a_log_with_a_bad_line_names_it() {
        assert!(
            CommandLog::from_text("bad header")
                .unwrap_err()
                .contains("line 1")
        );

        let text = log(&[1, 60, 200]).to_text();
        let mut lines: Vec<_> = text.lines().collect();
        lines[3] = "broken command";
        assert!(
            CommandLog::from_text(&lines.join("\n"))
                .unwrap_err()
                .contains("line 4")
        );

        let mut lines: Vec<_> = text.lines().collect();
        lines.swap(3, 4);
        assert!(
            CommandLog::from_text(&lines.join("\n"))
                .unwrap_err()
                .contains("line 5")
        );
    }

    #[test]
    fn a_scenario_may_omit_fields_but_not_misspell_them() {
        assert_eq!(ron::from_str::<Scenario>("()"), Ok(Scenario::default()));
        for (text, name) in [
            ("(holder: [])", "holder"),
            ("(hit: [])", "hit"),
            (
                "(squads: [(seat: West, unit: \"x\", at: (island: 0, layer: Deck, cell: (col: 0, row: 0)), extra: 1)])",
                "extra",
            ),
            (
                "(hits: [(tick: 1, target: Core(0), hp: 1, by: West, hp_extra: 2)])",
                "hp_extra",
            ),
        ] {
            let error = ron::from_str::<Scenario>(text).unwrap_err().to_string();
            assert!(error.contains(name), "{text}: {error}");
        }
    }

    #[test]
    fn a_log_whose_setup_misspells_a_scenario_field_names_line_2() {
        let text = log(&[1]).to_text();
        let mut lines: Vec<_> = text.lines().map(str::to_owned).collect();
        lines[1] = lines[1].replace("squads:", "squad:");
        assert_ne!(lines[1], text.lines().nth(1).unwrap());
        let error = CommandLog::from_text(&lines.join("\n")).unwrap_err();
        assert!(
            error.contains("line 2") && error.contains("squad"),
            "{error}"
        );
    }

    #[test]
    fn commands_are_found_by_their_tick() {
        let log = log(&[1, 60, 60, 200]);
        assert_eq!(log.for_tick(60), &log.commands[1..3]);
        assert!(log.for_tick(2).is_empty());
    }

    #[test]
    fn a_hash_line_is_the_tick_and_16_hex_digits() {
        assert_eq!(hash_line(40, 0xab), "40 00000000000000ab");
    }

    #[test]
    fn the_hash_lines_come_every_40_ticks_and_at_the_end() {
        let log = log(&[]);
        for (until, expected) in [(100, &["40", "80", "100"][..]), (80, &["40", "80"][..])] {
            let lines = run_log(GameData::builtin(), &log, until);
            assert_eq!(ticks_of(&lines), expected);
        }
    }

    #[test]
    fn a_log_recorded_without_an_ending_keeps_its_bytes() {
        for text in [
            include_str!("../tests/fixtures/skeleton_walk.log"),
            include_str!("../tests/fixtures/sink_flood_and_fall.log"),
            include_str!("../tests/fixtures/plateau_firefight.log"),
        ] {
            let log = CommandLog::from_text(text).unwrap();
            assert_eq!(log.setup.scenario.ending, None);
            assert_eq!(log.to_text(), text);
        }
    }

    #[test]
    fn a_log_stops_at_the_end_of_its_match_and_replays_to_the_same_hashes() {
        let mut ending = log(&[]);
        ending.setup.scenario.ending = Some(Ending { time_limit_s: 3 });
        ending.setup.scenario.squads.push(crate::testkit::spawn(
            Seat::East,
            "Tideline Skirmishers",
            0,
            20,
            20,
        ));
        let text = ending.to_text();
        let replayed = CommandLog::from_text(&text).unwrap();
        assert_eq!(replayed, ending);

        // The limit, tick 60, is between two cadence lines.
        let lines = run_log(GameData::builtin(), &ending, 400);
        assert_eq!(ticks_of(&lines), ["40", "60"]);
        assert_eq!(run_log(GameData::builtin(), &replayed, 400), lines);
    }

    #[test]
    fn a_surrender_read_back_from_a_log_replays_to_the_same_end_and_hashes() {
        let mut recorded = log(&[]);
        recorded.push(Command {
            tick: 50,
            seat: Seat::West,
            action: Action::Surrender,
        });
        let read_back = CommandLog::from_text(&recorded.to_text()).unwrap();
        assert_eq!(read_back, recorded);

        let end = replayed_end(&recorded, 400).expect("the surrender ends the match");
        assert_eq!(
            (end.winner, end.reason, end.tick),
            (Some(Seat::East), EndReason::Surrender, 51)
        );
        assert_eq!(replayed_end(&read_back, 400), Some(end));
        let lines = run_log(GameData::builtin(), &recorded, 400);
        assert_eq!(ticks_of(&lines), ["40", "51"]);
        assert_eq!(run_log(GameData::builtin(), &read_back, 400), lines);
    }

    #[test]
    fn a_hashes_text_starts_with_its_layout() {
        let lines = vec![hash_line(40, 0xab)];
        assert_eq!(
            read_fixture(&hashes_text(&lines)),
            Ok((LAYOUT_VERSION, lines.clone()))
        );
        assert!(read_fixture(&lines[0]).is_err());
    }

    #[test]
    #[should_panic(expected = "tick 120")]
    fn a_differing_line_is_named_by_its_tick() {
        assert_lines_match(&[hash_line(120, 0xab)], &[hash_line(120, 0xac)]);
    }

    #[test]
    #[should_panic(expected = "missing hash line at tick 80")]
    fn an_omitted_line_is_reported_at_the_first_missing_tick() {
        let expected = [
            hash_line(40, 0xab),
            hash_line(80, 0xbc),
            hash_line(120, 0xcd),
        ];
        let actual = [expected[0].clone(), expected[2].clone()];
        assert_lines_match(&expected, &actual);
    }
}

use crate::{
    command::HomeCommand,
    data::HomeData,
    sim::{HomeSetup, HomeSim},
    time::HomeTick,
};
use af_cards::pack::SlicePack;
use af_sim::trace::hash_line;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::fmt::Write as _;

pub const HOME_LAYOUT_VERSION: u32 = 10;
const PREFIX: &str = "aetherfall-home-log 1 data=";
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct HomeLog {
    pub data_hash: u64,
    pub pack_hash: Option<String>,
    pub setup: HomeSetup,
    pub commands: Vec<HomeCommand>,
}
impl HomeLog {
    pub fn new(data_hash: u64, pack_hash: Option<String>, setup: HomeSetup) -> Self {
        Self {
            data_hash,
            pack_hash,
            setup,
            commands: vec![],
        }
    }

    fn accepts_tick(&self, tick: HomeTick) -> bool {
        self.commands.last().is_none_or(|last| last.tick <= tick)
    }
    pub fn push(&mut self, c: HomeCommand) {
        assert!(
            self.accepts_tick(c.tick),
            "commands must be stamped in non-decreasing tick order"
        );
        self.commands.push(c);
    }
    pub fn for_tick(&self, t: HomeTick) -> &[HomeCommand] {
        let start = self.commands.partition_point(|c| c.tick < t);
        let rest = &self.commands[start..];
        &rest[..rest.partition_point(|c| c.tick == t)]
    }

    pub fn to_text(&self) -> String {
        let pack = self.pack_hash.as_deref().unwrap_or("none");
        let mut text = format!("{PREFIX}{:016x} pack={pack}\n", self.data_hash);
        writeln!(
            text,
            "{}",
            ron::to_string(&self.setup).expect("serializable home setup")
        )
        .unwrap();
        for command in &self.commands {
            writeln!(
                text,
                "{}",
                ron::to_string(command).expect("serializable home command")
            )
            .unwrap();
        }
        text
    }
    pub fn from_text(text: &str) -> Result<Self, String> {
        let mut lines = text.lines();
        let (hash, pack) = lines.next().and_then(parse_header).ok_or(
            "line 1: expected aetherfall-home-log 1 data=<16 hex digits> pack=<hash or none>",
        )?;
        let setup = parse_line(2, lines.next().ok_or("line 2: missing home setup")?)?;
        let mut log = Self::new(hash, pack, setup);
        for (index, line) in lines.enumerate() {
            let number = index + 3;
            let command: HomeCommand = parse_line(number, line)?;
            if !log.accepts_tick(command.tick) {
                return Err(format!(
                    "line {number}: command tick precedes the previous command"
                ));
            }
            log.push(command);
        }
        Ok(log)
    }
}
fn parse_header(line: &str) -> Option<(u64, Option<String>)> {
    let (data, pack) = line.strip_prefix(PREFIX)?.split_once(" pack=")?;
    if data.len() != 16
        || !data.bytes().all(|b| b.is_ascii_hexdigit())
        || pack.is_empty()
        || pack.contains(char::is_whitespace)
    {
        return None;
    }
    Some((
        u64::from_str_radix(data, 16).ok()?,
        (pack != "none").then(|| pack.to_owned()),
    ))
}
fn parse_line<T: DeserializeOwned>(number: usize, line: &str) -> Result<T, String> {
    ron::from_str(line).map_err(|e| format!("line {number}: {e}"))
}

/// The pack `log` runs on (HA 3.17): none for a `pack=none` log, whatever is installed, else the
/// installed pack. The ledger's pack stamp is hashed, so another pack would change every hash line.
///
/// # Errors
/// When the log names a pack other than the installed one; the message names both.
pub fn pack_for_log(
    log: &HomeLog,
    installed: Option<SlicePack>,
) -> Result<Option<SlicePack>, String> {
    let Some(recorded) = &log.pack_hash else {
        return Ok(None);
    };
    let installed_hash = installed
        .as_ref()
        .map(|pack| pack.pack.content_hash.as_str());
    if installed_hash == Some(recorded.as_str()) {
        return Ok(installed);
    }
    Err(format!(
        "the log was recorded on pack {recorded}, the installed pack is {}",
        installed_hash.unwrap_or("none")
    ))
}

/// Observe each attempted step once, including refusals at a held tick.
pub fn replay_steps(
    sim: &mut HomeSim,
    log: &HomeLog,
    until: HomeTick,
    mut observe: impl FnMut(HomeTick, &HomeSim),
) {
    // A closed Month's tick never moves again (M14).
    while sim.tick() < until && !sim.ledger().closed {
        let before = sim.tick();
        let commands = log.for_tick(before);
        if sim.blocked() && commands.is_empty() {
            break;
        }
        sim.step(commands);
        observe(before, sim);
        // All commands at this tick have been consumed. Later commands cannot unblock it.
        if sim.tick() == before {
            break;
        }
    }
}

pub fn run_log(
    data: HomeData,
    pack: Option<SlicePack>,
    log: &HomeLog,
    until: HomeTick,
) -> Vec<String> {
    let mut sim = HomeSim::new(data, &log.setup, pack).unwrap_or_else(|e| panic!("{e}"));
    let mut lines = vec![];
    replay_steps(&mut sim, log, until, |before, sim| {
        lines.extend(hash_line_after(before, sim));
    });
    lines
}

/// The hash line a step from `before` owes: one only when it moved the tick to a multiple of
/// `clock.hash_every_ticks`, so a held step (at a prompt or the gate) writes none (Addition A21).
pub fn hash_line_after(before: HomeTick, sim: &HomeSim) -> Option<String> {
    let tick = sim.tick();
    (tick > before && tick.is_multiple_of(sim.data().clock.hash_every_ticks))
        .then(|| hash_line(tick, sim.state_hash()))
}
/// Steps with no commands until a prompt blocks, the Month is closed or `limit` steps have run.
pub fn run_to_block(sim: &mut HomeSim, limit: HomeTick) {
    for _ in 0..limit {
        if sim.blocked() || sim.ledger().closed {
            break;
        }
        sim.step(&[]);
    }
}
pub fn home_hashes_text(lines: &[String]) -> String {
    let mut text = format!("layout {HOME_LAYOUT_VERSION}\n");
    for line in lines {
        writeln!(text, "{line}").unwrap();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        command::{HomeAction, Prompt},
        testkit,
        time::dusk_of,
    };
    use af_cards::{pack::Pack, testkit::test_pack, use_row::Area};
    use af_sim::ids::Faction;
    fn log() -> HomeLog {
        HomeLog::new(
            HomeData::builtin().unwrap().hash(),
            None,
            HomeSetup {
                age_seed: 1,
                fast_from_start: false,
            },
        )
    }
    fn dismiss(tick: HomeTick, p: Prompt) -> HomeCommand {
        HomeCommand {
            tick,
            action: HomeAction::Dismiss(p),
        }
    }
    #[test]
    fn a_home_log_survives_its_text() {
        let mut log = log();
        log.push(dismiss(1, Prompt::StartCard));
        log.push(dismiss(3, Prompt::Say));
        let text = log.to_text();
        assert_eq!(text.lines().count(), 4);
        assert_eq!(
            text.lines().next().unwrap(),
            format!(
                "aetherfall-home-log 1 data={:016x} pack=none",
                log.data_hash
            )
        );
        assert_eq!(HomeLog::from_text(&text).unwrap(), log);
    }
    #[test]
    fn a_home_log_carries_its_pack_hash() {
        let sim = testkit::home_with(HomeData::builtin().unwrap(), log().setup, Some(test_pack()));
        let pack_hash = sim.pack().map(|p| p.pack.content_hash.clone());
        let log = HomeLog::new(sim.data().hash(), pack_hash, sim.setup().clone());
        let text = log.to_text();
        let header = text.lines().next().unwrap();
        assert!(
            header.ends_with(&format!(" pack={}", test_pack().pack.content_hash)),
            "{header}"
        );
        assert_eq!(HomeLog::from_text(&text).unwrap(), log);
    }
    #[test]
    fn a_pack_none_log_runs_without_a_pack_whatever_is_installed() {
        assert!(pack_for_log(&log(), Some(test_pack())).unwrap().is_none());
        assert!(pack_for_log(&log(), None).unwrap().is_none());
    }
    #[test]
    fn a_log_on_a_pack_needs_that_pack_installed() {
        let recorded = test_pack().pack.content_hash;
        let mut log = log();
        log.pack_hash = Some(recorded.clone());
        let runs_on = pack_for_log(&log, Some(test_pack())).unwrap();
        assert_eq!(runs_on.map(|p| p.stamp()), Some(test_pack().stamp()));

        let other = SlicePack {
            pack: Pack {
                content_hash: "sha256:00".into(),
                ..test_pack().pack
            },
            ..test_pack()
        };
        let error = pack_for_log(&log, Some(other)).unwrap_err();
        assert!(
            error.contains(&recorded) && error.contains("sha256:00"),
            "{error}"
        );
        let error = pack_for_log(&log, None).unwrap_err();
        assert!(
            error.contains(&recorded) && error.ends_with("is none"),
            "{error}"
        );
    }
    #[test]
    fn a_home_log_with_a_bad_line_names_it() {
        assert!(HomeLog::from_text("bad").unwrap_err().contains("line 1"));
        assert!(
            HomeLog::from_text(&(log().to_text() + "bad"))
                .unwrap_err()
                .contains("line 3")
        );
        let mut log = log();
        log.push(dismiss(3, Prompt::Say));
        let text = log.to_text() + &ron::to_string(&dismiss(2, Prompt::Echo)).unwrap();
        assert!(HomeLog::from_text(&text).unwrap_err().contains("line 4"));
    }
    #[test]
    fn hash_lines_come_every_60_ticks_and_never_for_tick_0() {
        let mut log = log();
        log.push(dismiss(1, Prompt::StartCard));
        let lines = run_log(HomeData::builtin().unwrap(), None, &log, 150);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("60 "));
        assert!(lines[1].starts_with("120 "));
    }
    #[test]
    fn run_log_stops_at_the_start_card_when_the_log_does_not_dismiss_it() {
        assert!(run_log(HomeData::builtin().unwrap(), None, &log(), 720).is_empty());
    }
    #[test]
    fn a_refusal_and_an_unreachable_future_command_cannot_repeat_a_held_tick() {
        let mut data = HomeData::builtin().unwrap();
        data.clock.hash_every_ticks = 1;
        let mut log = log();
        log.push(dismiss(1, Prompt::Say));
        log.push(dismiss(2, Prompt::StartCard));
        let lines = run_log(data, None, &log, 720);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("1 "));
    }
    #[test]
    fn run_to_block_stops_at_a_block_or_after_the_limit() {
        let mut sim = HomeSim::new(HomeData::builtin().unwrap(), &log().setup, None).unwrap();
        run_to_block(&mut sim, 100);
        assert_eq!(sim.tick(), 1);
        sim.step(&[dismiss(1, Prompt::StartCard)]);
        run_to_block(&mut sim, 100);
        assert_eq!(sim.tick(), 102);
    }

    /// A logged Month that a carried Science Say lights and that is closed at the dawn of 46.
    fn closed_month() -> (HomeSim, HomeLog) {
        let mut sim = testkit::home();
        let mut log = HomeLog::new(sim.data().hash(), None, sim.setup().clone());
        testkit::to_gate_logged(&mut sim, Area::Science, &mut log);
        let report = testkit::carried(Faction::Tidewardens);
        testkit::act_logged(&mut sim, &mut log, HomeAction::RecordWeighing(report));
        testkit::act_logged(&mut sim, &mut log, HomeAction::Dismiss(Prompt::Say));
        testkit::run_to_close_logged(&mut sim, &mut log);
        testkit::act_logged(&mut sim, &mut log, HomeAction::CloseMonth);
        assert!(sim.ledger().closed);
        (sim, log)
    }
    #[test]
    fn run_to_block_and_run_log_stop_at_a_closed_month() {
        // Review Focus 4
        let (mut sim, log) = closed_month();
        let tick = sim.tick();
        run_to_block(&mut sim, 1_000);
        assert_eq!(sim.tick(), tick);
        let lines = run_log(HomeData::builtin().unwrap(), None, &log, dusk_of(46));
        let last = lines.last().expect("a month of hash lines");
        assert_eq!(*last, hash_line(10_800, hash_at_10_800(&log)));
    }
    /// The state hash a replay of `log` reaches at tick 10,800, the dawn of day 46.
    fn hash_at_10_800(log: &HomeLog) -> u64 {
        let mut sim = HomeSim::new(HomeData::builtin().unwrap(), &log.setup, None).unwrap();
        replay_steps(&mut sim, log, 10_800, |_, _| {});
        assert_eq!(sim.tick(), 10_800);
        sim.state_hash()
    }
}

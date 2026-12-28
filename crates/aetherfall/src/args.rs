//! Game flags. Template plugins receive the original arguments separately.

use std::path::PathBuf;

use af_cards::hash::{HashValue, h};
use af_sim::Seat;

use crate::{
    home::script as home_script,
    script::{self, ScriptAct, ScriptEvent},
};

const MOCK_BOARDS: std::ops::RangeInclusive<u8> = 1..=11;
/// The frame rates `--slow-spots-below` takes.
const SLOW_BELOW_FPS: std::ops::RangeInclusive<u32> = 5..=240;
const DEFAULT_SLOW_BELOW_FPS: u32 = 25;
/// The flags that ask for live Home, and so cannot stand beside `--rock-city`.
const HOME_FLAGS: [&str; 9] = [
    "--home",
    "--new-city",
    "--new",
    "--continue",
    "--home-save",
    "--home-debug",
    "--home-record",
    "--home-replay",
    "--home-script",
];
const FILMABLE: &str = "--capture films --rock-city, a battle --replay, or live Home with \
     --home-save FILE or --home-replay FILE";

/// `--capture SHOT.ron --capture-out FOLDER`: film one shot and quit.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureRequest {
    pub shot: PathBuf,
    /// The folder of the frames, as an absolute path.
    pub out: PathBuf,
}

/// `--slow-spots DIR`: record where the City is slow into a new folder under `dir`.
#[derive(Clone, Debug, PartialEq)]
pub struct SlowSpotsRequest {
    /// An absolute path.
    pub dir: PathBuf,
    /// `--slow-spots-below FPS`: a second with a lower mean is a slow spot.
    pub below_fps: u32,
}

#[derive(Debug, PartialEq)]
pub struct Flags {
    pub seat: Seat,
    /// `--bot`: the seat that `--seat` does not play gives its own orders.
    pub bot: bool,
    pub seed: u64,
    pub scenario: Option<PathBuf>,
    pub data: Option<PathBuf>,
    pub script: Vec<ScriptEvent>,
    pub record: Option<PathBuf>,
    pub replay: Option<PathBuf>,
    pub speed: u32,
    pub skip_menu: bool,
    pub no_sound: bool,
    pub no_sky: bool,
    pub no_sky_flashes: bool,
    pub no_frame_rate: bool,
    pub reduce_motion: bool,
    pub no_edge_pan: bool,
    pub short_splash: bool,
    /// `--still-people`: everybody of the city stands where their walk begins, for still pictures.
    pub still_people: bool,
    pub agent_playtest: bool,
    /// `--paused-start`: a battle waits for its player even where it would run at once.
    pub paused_start: bool,
    pub fade_rock: bool,
    pub mock_board: Option<u8>,
    /// `--rock-city`, temporary: opens the Rock City preview, which a plain launch opened until
    /// 2026-12-17. The owner's playtests and the walks and tests about the preview still need it.
    pub rock_city: bool,
    /// `--walk-trial`: walking is always offered now, so it changes nothing. The commands that
    /// carry it still start.
    pub walk_trial: bool,
    /// A battle flag stood in the launch, also one that `--home` overruled.
    pub(crate) battle_flags_given: bool,
    pub home_new: bool,
    pub home_save: Option<PathBuf>,
    pub home_debug: bool,
    pub home_record: Option<PathBuf>,
    pub home_replay: Option<PathBuf>,
    /// `--home-script EVENTS`, read by `home::script` (M12 Task 11).
    pub home_script: Option<String>,
    /// `--age-seed N`: the Age seed of a new Home save.
    pub age_seed: Option<u64>,
    /// `--pack DIR`: the slice pack read in place of the embedded one.
    pub pack: Option<PathBuf>,
    /// The film this launch makes. It writes nothing of the player's and plays no sound.
    pub capture: Option<CaptureRequest>,
    pub slow_spots: Option<SlowSpotsRequest>,
    pub(crate) battle_requested: bool,
}

/// The scene a launch opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchScene {
    /// The player's own Month: a plain launch, and every launch with Home flags alone.
    LiveHome,
    RockCity,
    Battle,
    MockBoard,
}

impl Flags {
    /// The one place that decides which scene the flags open.
    pub fn scene(&self) -> LaunchScene {
        if self.mock_board.is_some() {
            LaunchScene::MockBoard
        } else if self.battle_requested {
            LaunchScene::Battle
        } else if self.rock_city {
            LaunchScene::RockCity
        } else {
            LaunchScene::LiveHome
        }
    }

    /// Whether this start offers walking on foot: live Home as the player plays it. A bot, a
    /// paused start, a replay and battle flags are for other runs.
    pub fn offers_walk(&self) -> bool {
        self.scene() == LaunchScene::LiveHome
            && !self.bot
            && !self.paused_start
            && self.home_replay.is_none()
            && !self.battle_flags_given
    }
}

enum HomeReplayConflict {
    Continue,
    Record,
    Script,
}

impl From<HomeReplayConflict> for String {
    fn from(conflict: HomeReplayConflict) -> Self {
        let flag = match conflict {
            HomeReplayConflict::Continue => "--continue",
            HomeReplayConflict::Record => "--home-record",
            HomeReplayConflict::Script => "--home-script",
        };
        format!("--home-replay cannot be used with {flag}")
    }
}

/// Reads a 64-bit seed: decimal digits, or `0x` and hex digits of either case.
pub fn parse_seed(text: &str) -> Result<u64, String> {
    let (digits, radix) = match text.strip_prefix("0x") {
        Some(hex) => (hex, 16),
        None => (text, 10),
    };
    // `from_str_radix` would also take a sign.
    let only_digits = digits.chars().all(|digit| digit.is_digit(radix));
    u64::from_str_radix(digits, radix)
        .ok()
        .filter(|_| only_digits)
        .ok_or_else(|| format!("expected a 64-bit seed in decimal or 0x hex, got {text:?}"))
}

/// The Age seed of a new save (H-seed): the flag's, else 64 bits from the clock and the process.
pub fn age_seed_for(flag: Option<u64>, unix_nanos: u64, pid: u32) -> u64 {
    flag.unwrap_or_else(|| h(&[HashValue::Int(unix_nanos), HashValue::Int(u64::from(pid))]))
}

pub(crate) fn check_sky_flashes_env(value: Option<&std::ffi::OsStr>) -> Result<(), String> {
    if value.is_some() {
        return Err("Unset AETHERFALL_SKY_FLASHES. Lightning is on by default. \
             Use --no-sky-flashes to disable it."
            .into());
    }
    Ok(())
}

pub fn parse(args: &[String]) -> Result<Flags, String> {
    // Older walks pass this bare spelling. It selects no alternate layout.
    let mut city_alias = false;
    let mut flags = Flags {
        seat: Seat::West,
        bot: false,
        seed: 1,
        scenario: None,
        data: None,
        script: Vec::new(),
        record: None,
        replay: None,
        speed: 1,
        skip_menu: false,
        no_sound: false,
        no_sky: false,
        no_sky_flashes: false,
        no_frame_rate: false,
        reduce_motion: false,
        no_edge_pan: false,
        short_splash: false,
        still_people: false,
        agent_playtest: false,
        paused_start: false,
        fade_rock: false,
        mock_board: None,
        rock_city: false,
        walk_trial: false,
        battle_flags_given: false,
        home_new: false,
        home_save: None,
        home_debug: false,
        home_record: None,
        home_replay: None,
        home_script: None,
        age_seed: None,
        pack: None,
        capture: None,
        slow_spots: None,
        battle_requested: false,
    };
    let mut shot = None;
    let mut capture_out = None;
    let mut slow_spots_dir = None;
    let mut slow_spots_below = None;
    let mut seed_given = false;
    let mut script_has_commands = false;
    let mut home = false;
    let mut continue_given = false;
    let mut home_conflict = None;
    let mut rock_city_conflict = None;
    let mut args = args.iter().map(String::as_str);
    while let Some(flag) = args.next() {
        let mut value = || match args.next() {
            Some(value) if !value.starts_with("--") => Ok(value),
            Some(value) => Err(format!("{flag}: expected a value, got {value:?}")),
            None => Err(format!("{flag}: missing value")),
        };
        if HOME_FLAGS.contains(&flag) || flag == "--mock-board" {
            rock_city_conflict.get_or_insert(flag);
        }
        match flag {
            "--home" => {
                home = true;
                continue;
            }
            "--new-city" => {
                city_alias = true;
                continue;
            }
            flag if flag.starts_with("--new-city=") => {
                return Err("--new-city takes no value".into());
            }
            "--walk-trial" => {
                flags.walk_trial = true;
                continue;
            }
            flag if flag.starts_with("--walk-trial=") => {
                return Err("--walk-trial takes no value".into());
            }
            "--rock-city" => {
                flags.rock_city = true;
                continue;
            }
            "--bot" => {
                flags.bot = true;
                continue;
            }
            flag if flag.starts_with("--bot=") => {
                return Err("--bot takes no value".into());
            }
            "--new" => {
                flags.home_new = true;
                continue;
            }
            "--continue" => {
                continue_given = true;
                continue;
            }
            "--home-save" => {
                flags.home_save = Some(value()?.into());
                continue;
            }
            "--home-debug" => {
                flags.home_debug = true;
                continue;
            }
            "--home-record" => {
                flags.home_record = Some(value()?.into());
                continue;
            }
            "--home-replay" => {
                flags.home_replay = Some(value()?.into());
                continue;
            }
            "--home-script" => {
                let text = value()?;
                home_script::parse(text).map_err(|error| format!("{flag}: {error}"))?;
                flags.home_script = Some(text.to_owned());
                continue;
            }
            "--age-seed" => {
                let seed = parse_seed(value()?).map_err(|error| format!("{flag}: {error}"))?;
                flags.age_seed = Some(seed);
                continue;
            }
            "--pack" => {
                flags.pack = Some(value()?.into());
                continue;
            }
            "--capture" => {
                shot = Some(PathBuf::from(value()?));
                continue;
            }
            "--capture-out" => {
                capture_out = Some(PathBuf::from(value()?));
                continue;
            }
            "--slow-spots" => {
                slow_spots_dir = Some(PathBuf::from(value()?));
                continue;
            }
            "--slow-spots-below" => {
                slow_spots_below = Some(parse_slow_below(value()?)?);
                continue;
            }
            "--mock-board" => {
                if flags.mock_board.is_some() {
                    return Err("--mock-board: specify one board only".into());
                }
                let board = value()?;
                flags.mock_board = Some(
                    board
                        .parse()
                        .ok()
                        .filter(|number| MOCK_BOARDS.contains(number))
                        .ok_or_else(|| {
                            format!("{flag}: expected an integer from 1 to 11, got {board:?}")
                        })?,
                );
                continue;
            }
            _ if flag.starts_with("--mock-board=") => {
                return Err("--mock-board: use --mock-board N with a separate value".into());
            }
            "--seat" => {
                flags.seat =
                    script::parse_seat(value()?).map_err(|error| format!("{flag}: {error}"))?;
            }
            "--seed" => {
                let seed = value()?;
                flags.seed = seed
                    .parse()
                    .map_err(|error| format!("{flag}: {seed:?}: {error}"))?;
                seed_given = true;
            }
            "--scenario" => flags.scenario = Some(value()?.into()),
            "--data" => flags.data = Some(value()?.into()),
            "--script" => {
                flags.script =
                    script::parse(value()?).map_err(|error| format!("{flag}: {error}"))?;
                script_has_commands |= flags
                    .script
                    .iter()
                    .any(|event| matches!(event.act, ScriptAct::Cmd { .. }));
            }
            "--record" => flags.record = Some(value()?.into()),
            "--replay" => flags.replay = Some(value()?.into()),
            "--speed" => {
                let speed = value()?;
                flags.speed = speed
                    .parse()
                    .ok()
                    .filter(|speed| (1..=64).contains(speed))
                    .ok_or_else(|| {
                        format!("{flag}: expected an integer from 1 to 64, got {speed:?}")
                    })?;
            }
            "--skip-menu" => flags.skip_menu = true,
            "--agent-playtest" => {
                flags.agent_playtest = true;
                continue;
            }
            "--paused-start" => {
                flags.paused_start = true;
                continue;
            }
            "--show-frame-rate" => {
                return Err(
                    "--show-frame-rate was removed. The frame rate counter is on by default. \
                     Use --no-frame-rate to hide it."
                        .into(),
                );
            }
            "--fade-rock" => flags.fade_rock = true,
            "--trace-frames" => {} // The template reads the path, see `frame_trace`.
            "--no-sound" => {
                flags.no_sound = true;
                continue;
            }
            "--no-sky" => {
                flags.no_sky = true;
                continue;
            }
            "--no-sky-flashes" => {
                flags.no_sky_flashes = true;
                continue;
            }
            "--no-frame-rate" => {
                flags.no_frame_rate = true;
                continue;
            }
            "--reduce-motion" => {
                flags.reduce_motion = true;
                continue;
            }
            "--no-edge-pan" => {
                flags.no_edge_pan = true;
                continue;
            }
            "--short-splash" => {
                flags.short_splash = true;
                continue;
            }
            "--still-people" => {
                flags.still_people = true;
                continue;
            }
            _ => continue,
        }
        if matches!(
            flag,
            "--scenario" | "--script" | "--replay" | "--record" | "--skip-menu"
        ) {
            home_conflict.get_or_insert(flag);
        }
        rock_city_conflict.get_or_insert(flag);
        flags.battle_flags_given |= !matches!(flag, "--data" | "--trace-frames");
        flags.battle_requested = true;
    }
    if flags.rock_city
        && let Some(flag) = rock_city_conflict
    {
        return Err(format!("--rock-city cannot be combined with {flag}"));
    }
    if flags.home_replay.is_some() {
        if continue_given {
            return Err(HomeReplayConflict::Continue.into());
        }
        if flags.home_record.is_some() {
            return Err(HomeReplayConflict::Record.into());
        }
        if flags.home_script.is_some() {
            return Err(HomeReplayConflict::Script.into());
        }
        home = true;
        flags.home_new = true;
    }
    if home && let Some(flag) = home_conflict {
        return Err(format!("--home cannot be combined with {flag}"));
    }
    if flags.mock_board.is_some() && flags.battle_requested {
        return Err("--mock-board: cannot be combined with battle flags".into());
    }
    if flags.bot && flags.mock_board.is_some() {
        return Err("--bot cannot be used with --mock-board: a mock board has no battle".into());
    }
    if flags.replay.is_some() && (seed_given || flags.scenario.is_some() || script_has_commands) {
        return Err("--replay: a replay carries its own setup and commands".into());
    }
    if flags.bot && flags.replay.is_some() {
        return Err("--bot cannot be used with --replay: the log holds the orders already".into());
    }
    flags.battle_requested &= !home;
    if city_alias && flags.scene() != LaunchScene::LiveHome {
        return Err("--new-city requires live Home".into());
    }
    flags.capture = capture_request(shot, capture_out)?;
    if flags.capture.is_some() {
        refuse_unfilmable(&flags)?;
        flags.no_sound = true;
    }
    flags.slow_spots = slow_spots_request(slow_spots_dir, slow_spots_below)?;
    refuse_unrecordable(&flags)?;
    Ok(flags)
}

fn parse_slow_below(text: &str) -> Result<u32, String> {
    text.parse()
        .ok()
        .filter(|fps| SLOW_BELOW_FPS.contains(fps))
        .ok_or_else(|| {
            format!(
                "--slow-spots-below: expected an integer from {} to {}, got {text:?}",
                SLOW_BELOW_FPS.start(),
                SLOW_BELOW_FPS.end()
            )
        })
}

fn slow_spots_request(
    dir: Option<PathBuf>,
    below_fps: Option<u32>,
) -> Result<Option<SlowSpotsRequest>, String> {
    match dir {
        Some(dir) if dir.is_absolute() => Ok(Some(SlowSpotsRequest {
            dir,
            below_fps: below_fps.unwrap_or(DEFAULT_SLOW_BELOW_FPS),
        })),
        Some(dir) => Err(format!(
            "--slow-spots: expected an absolute path, got {}",
            dir.display()
        )),
        None if below_fps.is_some() => Err("--slow-spots-below needs --slow-spots DIR".into()),
        None => Ok(None),
    }
}

/// Neither a film's frames nor a mock board's are those of the game in play.
fn refuse_unrecordable(flags: &Flags) -> Result<(), String> {
    if flags.slow_spots.is_some() && (flags.capture.is_some() || flags.mock_board.is_some()) {
        return Err("--slow-spots cannot be used with --capture or --mock-board".into());
    }
    Ok(())
}

fn capture_request(
    shot: Option<PathBuf>,
    out: Option<PathBuf>,
) -> Result<Option<CaptureRequest>, String> {
    match (shot, out) {
        (None, None) => Ok(None),
        (Some(shot), Some(out)) if out.is_absolute() => Ok(Some(CaptureRequest { shot, out })),
        (Some(_), Some(out)) => Err(format!(
            "--capture-out: expected an absolute path, got {}",
            out.display()
        )),
        (Some(_), None) => Err("--capture needs --capture-out FOLDER".into()),
        (None, Some(_)) => Err("--capture-out needs --capture SHOT.ron".into()),
    }
}

/// A film must show the same thing on every run and leave the player's things alone.
fn refuse_unfilmable(flags: &Flags) -> Result<(), String> {
    let filmable = match flags.scene() {
        LaunchScene::RockCity => true,
        LaunchScene::Battle => flags.replay.is_some(),
        LaunchScene::LiveHome => flags.home_save.is_some() || flags.home_replay.is_some(),
        LaunchScene::MockBoard => false,
    };
    if !filmable {
        return Err(FILMABLE.into());
    }
    if flags.record.is_some() || flags.home_record.is_some() {
        return Err("--capture writes no recording: drop --record and --home-record".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::ScriptAct;

    fn argv<const N: usize>(args: [&str; N]) -> [String; N] {
        args.map(str::to_owned)
    }

    const CAPTURE: [&str; 4] = ["--capture", "shot.ron", "--capture-out", "/films/one"];

    fn filming(scene: &[&str]) -> Result<Flags, String> {
        let argv: Vec<String> = scene
            .iter()
            .chain(CAPTURE.iter())
            .map(|arg| (*arg).to_owned())
            .collect();
        parse(&argv)
    }

    #[test]
    fn a_film_is_made_of_rock_city_a_replay_or_a_named_home() {
        for scene in [
            &["--rock-city"][..],
            &["--replay", "match.log"],
            &["--home-save", "month.ron"],
            &["--home", "--home-save", "month.ron"],
            &["--home-replay", "month.log"],
        ] {
            let flags = filming(scene).unwrap_or_else(|error| panic!("{scene:?}: {error}"));
            assert_eq!(
                flags.capture,
                Some(CaptureRequest {
                    shot: "shot.ron".into(),
                    out: "/films/one".into()
                })
            );
            assert!(flags.no_sound, "{scene:?}");
        }
    }

    #[test]
    fn every_other_scene_and_any_recording_is_refused_with_one_line() {
        for scene in [
            &[][..],
            &["--home"],
            &["--new"],
            &["--skip-menu"],
            &["--scenario", "skirmish.ron"],
            &["--mock-board", "1"],
            &["--replay", "match.log", "--record", "again.log"],
            &["--home-save", "month.ron", "--home-record", "month.log"],
        ] {
            let error = filming(scene).unwrap_err();
            assert!(error.contains("--capture"), "{scene:?}: {error}");
            assert_eq!(error.lines().count(), 1, "{error}");
        }
    }

    #[test]
    fn one_capture_flag_without_the_other_is_refused() {
        let error = parse(&argv(["--rock-city", "--capture", "shot.ron"])).unwrap_err();
        assert_eq!(error, "--capture needs --capture-out FOLDER");
        let error = parse(&argv(["--rock-city", "--capture-out", "/films/one"])).unwrap_err();
        assert_eq!(error, "--capture-out needs --capture SHOT.ron");
        let relative = argv(["--rock-city", "--capture", "s.ron", "--capture-out", "one"]);
        assert!(parse(&relative).unwrap_err().contains("absolute"));
    }

    #[test]
    fn without_capture_flags_there_is_no_film_and_sound_stays() {
        let flags = parse(&argv(["--rock-city"])).unwrap();
        assert_eq!(flags.capture, None);
        assert!(!flags.no_sound);
    }

    #[test]
    fn slow_spots_are_off_without_their_flag() {
        assert_eq!(parse(&argv(["aetherfall"])).unwrap().slow_spots, None);
    }

    #[test]
    fn slow_spots_are_recorded_under_25_fps_unless_told_otherwise() {
        let asked = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            parse(&args).unwrap().slow_spots.unwrap()
        };
        let request = asked(&["--slow-spots", "/spots"]);
        assert_eq!(request.dir, PathBuf::from("/spots"));
        assert_eq!(request.below_fps, 25);
        let request = asked(&["--slow-spots-below", "40", "--slow-spots", "/spots"]);
        assert_eq!(request.below_fps, 40);
        for limit in ["5", "240"] {
            asked(&["--slow-spots", "/spots", "--slow-spots-below", limit]);
        }
        // Rock City is the City too, and the flag asks for no battle.
        let request = asked(&["--rock-city", "--slow-spots", "/spots"]);
        assert_eq!(request.below_fps, 25);
        let flags = parse(&argv(["--slow-spots", "/spots"])).unwrap();
        assert_eq!(flags.scene(), LaunchScene::LiveHome);
    }

    #[test]
    fn slow_spot_flags_that_cannot_work_are_refused_with_their_name() {
        for (args, named) in [
            (&["--slow-spots"][..], "--slow-spots: missing value"),
            (&["--slow-spots", "spots"], "absolute path"),
            (&["--slow-spots-below", "30"], "needs --slow-spots"),
            (
                &["--slow-spots", "/s", "--slow-spots-below", "4"],
                "from 5 to 240",
            ),
            (
                &["--slow-spots", "/s", "--slow-spots-below", "241"],
                "from 5 to 240",
            ),
            (
                &["--slow-spots", "/s", "--slow-spots-below", "fast"],
                "from 5 to 240",
            ),
            (&["--slow-spots", "/s", "--mock-board", "1"], "--mock-board"),
            (
                &[
                    "--slow-spots",
                    "/s",
                    "--rock-city",
                    "--capture",
                    "s.ron",
                    "--capture-out",
                    "/films/one",
                ],
                "--capture",
            ),
        ] {
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            let error = parse(&args).unwrap_err();
            assert!(error.contains(named), "{args:?}: {error}");
        }
    }

    #[test]
    fn the_defaults_are_west_seed_1_speed_1() {
        let flags = parse(&argv(["aetherfall"])).unwrap();
        assert_eq!(flags.seat, Seat::West);
        assert_eq!(flags.seed, 1);
        assert_eq!(flags.speed, 1);
        assert_eq!(flags.scenario, None);
        assert_eq!(flags.data, None);
        assert_eq!(flags.record, None);
        assert_eq!(flags.replay, None);
        assert!(flags.script.is_empty());
        assert!(!flags.skip_menu);
        assert!(!flags.agent_playtest);
        assert!(!flags.fade_rock);
        assert_eq!(flags.mock_board, None);
    }

    #[test]
    fn new_city_is_a_no_op_live_home_alias() {
        let bare = parse(&argv(["--new-city"])).unwrap();
        assert_eq!(bare, parse(&[]).unwrap());
        assert_eq!(bare.scene(), LaunchScene::LiveHome);
        let flags = parse(&argv([
            "--home",
            "--continue",
            "--home-save",
            "copy",
            "--new-city",
        ]))
        .unwrap();
        assert_eq!(
            flags,
            parse(&argv(["--home", "--continue", "--home-save", "copy"])).unwrap()
        );
        assert!(parse(&argv(["--new-city=1"])).is_err());
        assert!(parse(&argv(["--new-city", "--rock-city"])).is_err());
        assert!(parse(&argv(["--mock-board", "1", "--new-city"])).is_err());
        assert!(parse(&argv(["--new-city", "--skip-menu"])).is_err());
    }

    #[test]
    fn every_flag_is_read() {
        let flags = parse(&argv([
            "aetherfall",
            "--seat",
            "east",
            "--seed",
            "7",
            "--scenario",
            "a.ron",
            "--data",
            "d",
            "--record",
            "r.log",
            "--speed",
            "8",
            "--skip-menu",
            "--agent-playtest",
            "--fade-rock",
            "--script",
            "0 look 0 0 300",
        ]))
        .unwrap();
        assert_eq!(flags.seat, Seat::East);
        assert_eq!(flags.seed, 7);
        assert_eq!(flags.scenario, Some(PathBuf::from("a.ron")));
        assert_eq!(flags.data, Some(PathBuf::from("d")));
        assert_eq!(flags.record, Some(PathBuf::from("r.log")));
        assert_eq!(flags.speed, 8);
        assert!(flags.skip_menu);
        assert!(flags.agent_playtest);
        assert!(flags.fade_rock);
        assert_eq!(
            flags.script,
            vec![ScriptEvent {
                tick: 0,
                act: ScriptAct::Look {
                    x_m: 0.0,
                    y_m: 0.0,
                    distance_m: 300.0
                },
            }]
        );

        let replay = parse(&argv([
            "aetherfall",
            "--replay",
            "r.log",
            "--script",
            "0 look 0 0 300",
        ]))
        .unwrap();
        assert_eq!(replay.replay, Some(PathBuf::from("r.log")));
        assert_eq!(replay.script, flags.script);
    }

    #[test]
    fn home_flags_are_parsed() {
        let flags = parse(&argv([
            "--home",
            "--new",
            "--home-debug",
            "--home-save",
            "/x/s.ron",
            "--home-record",
            "/x/r.log",
        ]))
        .unwrap();
        assert!(flags.home_new && flags.home_debug);
        assert_eq!(flags.home_save, Some(PathBuf::from("/x/s.ron")));
        assert_eq!(flags.home_record, Some(PathBuf::from("/x/r.log")));
    }

    /// The scene `line`'s space-separated flags open.
    fn scene_of(line: &str) -> LaunchScene {
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        parse(&args)
            .unwrap_or_else(|error| panic!("{line:?}: {error}"))
            .scene()
    }

    #[test]
    fn each_launch_opens_one_scene() {
        for (scene, launches) in [
            (
                LaunchScene::LiveHome,
                &[
                    "",
                    "--agent-playtest --no-sound",
                    "--home",
                    "--new",
                    "--continue",
                    "--home --new",
                    "--home --continue",
                    "--home-save s.ron",
                    "--home-replay r.log",
                    "--age-seed 7 --pack p",
                    "--home --seed 7",
                ][..],
            ),
            (
                LaunchScene::RockCity,
                &["--rock-city", "--agent-playtest --rock-city --age-seed 7"],
            ),
            (
                LaunchScene::Battle,
                &[
                    "--scenario a.ron",
                    "--skip-menu",
                    "--replay r.log",
                    "--trace-frames f.csv",
                    // The walker adds --continue to battle launches too.
                    "--scenario a.ron --continue",
                    "--skip-menu --new",
                ],
            ),
            (
                LaunchScene::MockBoard,
                &["--mock-board 1", "--continue --mock-board 11"],
            ),
        ] {
            for launch in launches {
                assert_eq!(scene_of(launch), scene, "{launch:?}");
            }
        }
    }

    #[test]
    fn home_and_continue_mean_a_plain_launch() {
        let plain = parse(&[]).unwrap();
        for args in [&["--home"][..], &["--continue"], &["--home", "--continue"]] {
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            assert_eq!(parse(&args).unwrap(), plain, "{args:?}");
        }
    }

    #[test]
    fn rock_city_with_a_home_or_battle_flag_is_an_error() {
        for conflict in [
            &["--home"][..],
            &["--new"],
            &["--continue"],
            &["--home-save", "s.ron"],
            &["--home-debug"],
            &["--home-record", "r.log"],
            &["--home-replay", "r.log"],
            &["--home-script", "1 GoToWeighing"],
            &["--mock-board", "1"],
            &["--scenario", "a.ron"],
            &["--script", "0 look 0 0 300"],
            &["--skip-menu"],
            &["--replay", "r.log"],
            &["--record", "r.log"],
            &["--trace-frames", "f.csv"],
            &["--data", "d"],
            &["--seat", "east"],
            &["--seed", "7"],
            &["--speed", "2"],
            &["--fade-rock"],
        ] {
            let mut args = vec!["--rock-city".to_owned()];
            args.extend(conflict.iter().map(|arg| (*arg).to_owned()));
            let mut rock_city_last = args.clone();
            rock_city_last.rotate_left(1);
            for args in [args, rock_city_last] {
                assert_eq!(
                    parse(&args).unwrap_err(),
                    format!("--rock-city cannot be combined with {}", conflict[0])
                );
            }
        }
    }

    #[test]
    fn an_age_seed_is_decimal_or_hex() {
        assert_eq!(parse_seed("42"), Ok(42));
        assert_eq!(parse_seed("0x0A37F0E5D00D2026"), Ok(0x0A37_F0E5_D00D_2026));
        assert_eq!(parse_seed("0x0a37f0e5d00d2026"), Ok(0x0A37_F0E5_D00D_2026));
        for bad in ["", "0x", "-1", "+1", "0x+1", "12ab", "18446744073709551616"] {
            assert!(parse_seed(bad).is_err(), "{bad:?}");
        }
        let flags = parse(&argv(["--home", "--new", "--age-seed", "7"])).unwrap();
        assert_eq!(flags.age_seed, Some(7));
        assert!(!flags.battle_requested);
        let error = parse(&argv(["--age-seed", "seven"])).unwrap_err();
        assert!(
            error.starts_with("--age-seed: ") && error.contains("seven"),
            "{error}"
        );
    }

    #[test]
    fn the_pack_flag_names_a_folder() {
        let flags = parse(&argv(["--home", "--pack", "packs/slice"])).unwrap();
        assert_eq!(flags.pack, Some(PathBuf::from("packs/slice")));
        assert!(!flags.battle_requested);
        assert_eq!(parse(&argv(["--home"])).unwrap().pack, None);
        assert_eq!(
            parse(&argv(["--pack"])).unwrap_err(),
            "--pack: missing value"
        );
    }

    #[test]
    fn the_default_seed_comes_from_the_clock_and_the_process() {
        assert_eq!(age_seed_for(Some(5), 123, 9), 5);
        assert_eq!(
            age_seed_for(None, 0, 0),
            h(&[HashValue::Int(0), HashValue::Int(0)])
        );
        assert_ne!(age_seed_for(None, 1, 0), age_seed_for(None, 2, 0));
        assert_ne!(age_seed_for(None, 1, 0), age_seed_for(None, 1, 1));
    }

    #[test]
    fn home_replay_implies_new() {
        let flags = parse(&argv(["--home-replay", "x.log"])).unwrap();
        assert!(flags.home_new && !flags.battle_requested);
        assert_eq!(flags.home_replay, Some(PathBuf::from("x.log")));
    }

    #[test]
    fn home_replay_with_continue_is_an_error() {
        for args in [
            ["--home-replay", "x.log", "--continue", "--new"],
            ["--new", "--continue", "--home-replay", "x.log"],
        ] {
            assert_eq!(
                parse(&argv(args)).unwrap_err(),
                "--home-replay cannot be used with --continue"
            );
        }
    }

    #[test]
    fn home_replay_with_home_record_is_an_error() {
        for args in [
            ["--home-replay", "x.log", "--home-record", "y.log"],
            ["--home-record", "y.log", "--home-replay", "x.log"],
        ] {
            assert_eq!(
                parse(&argv(args)).unwrap_err(),
                "--home-replay cannot be used with --home-record"
            );
        }
    }

    #[test]
    fn home_script_is_read_at_parse_and_refused_with_home_replay() {
        let flags = parse(&argv(["--home", "--home-script", "1 Dismiss(StartCard)"])).unwrap();
        assert_eq!(flags.home_script.as_deref(), Some("1 Dismiss(StartCard)"));
        assert!(!flags.battle_requested);
        let error = parse(&argv([
            "--home-script",
            "1 Dismiss(StartCard);x GoToWeighing",
        ]))
        .unwrap_err();
        assert!(error.starts_with("--home-script: entry 1 "), "{error}");
        for args in [
            ["--home-replay", "x.log", "--home-script", "1 GoToWeighing"],
            ["--home-script", "1 GoToWeighing", "--home-replay", "x.log"],
        ] {
            assert_eq!(
                parse(&argv(args)).unwrap_err(),
                "--home-replay cannot be used with --home-script"
            );
        }
    }

    #[test]
    fn home_trace_flags_require_a_file() {
        for flag in ["--home-record", "--home-replay"] {
            assert_eq!(
                parse(&argv([flag])).unwrap_err(),
                format!("{flag}: missing value")
            );
        }
    }

    #[test]
    fn home_with_a_match_flag_is_an_error() {
        for conflict in [
            &["--scenario", "a.ron"][..],
            &["--script", "0 look 0 0 300"],
            &["--script", ""],
            &["--replay", "r.log"],
            &["--record", "r.log"],
            &["--skip-menu"],
        ] {
            let args = ["--home"]
                .into_iter()
                .chain(conflict.iter().copied())
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let mut home_last = args.clone();
            home_last.rotate_left(1);
            for args in [args, home_last] {
                assert_eq!(
                    parse(&args).unwrap_err(),
                    format!("--home cannot be combined with {}", conflict[0])
                );
            }
        }
    }

    #[test]
    fn new_wins_over_continue() {
        for args in [
            ["--home", "--new", "--continue"],
            ["--home", "--continue", "--new"],
        ] {
            assert!(parse(&argv(args)).unwrap().home_new);
        }
    }

    #[test]
    fn the_stock_flags_are_left_alone() {
        let args = argv(["aetherfall", "--settings", "s.txt", "--gpu-quality", "2"]);
        assert_eq!(parse(&args).unwrap(), parse(&args[..1]).unwrap());
    }

    #[test]
    fn bot_alone_opens_no_battle_and_stands_beside_home_and_rock_city() {
        for (launch, scene) in [
            ("--bot", LaunchScene::LiveHome),
            ("--home --bot", LaunchScene::LiveHome),
            ("--rock-city --bot", LaunchScene::RockCity),
            ("--bot --rock-city", LaunchScene::RockCity),
            ("--scenario a.ron --bot --seat east", LaunchScene::Battle),
        ] {
            let args: Vec<String> = launch.split_whitespace().map(str::to_owned).collect();
            let flags = parse(&args).unwrap_or_else(|error| panic!("{launch:?}: {error}"));
            assert!(flags.bot, "{launch:?}");
            assert_eq!(flags.scene(), scene, "{launch:?}");
        }
        assert!(!parse(&[]).unwrap().bot);
    }

    #[test]
    fn bot_takes_no_value() {
        assert_eq!(
            parse(&argv(["--bot=east"])).unwrap_err(),
            "--bot takes no value"
        );
    }

    #[test]
    fn bot_with_replay_is_refused_for_the_log_holds_the_orders() {
        for args in [
            ["--replay", "a.log", "--bot"],
            ["--bot", "--replay", "a.log"],
        ] {
            assert_eq!(
                parse(&argv(args)).unwrap_err(),
                "--bot cannot be used with --replay: the log holds the orders already"
            );
        }
    }

    #[test]
    fn bot_with_a_mock_board_is_refused_for_it_has_no_battle() {
        for args in [
            ["--mock-board", "1", "--bot"],
            ["--bot", "--mock-board", "1"],
        ] {
            assert_eq!(
                parse(&argv(args)).unwrap_err(),
                "--bot cannot be used with --mock-board: a mock board has no battle"
            );
        }
    }

    #[test]
    fn agent_playtest_does_not_request_battle() {
        let flags = parse(&argv(["aetherfall", "--agent-playtest"])).unwrap();
        assert!(flags.agent_playtest);
        assert!(!flags.battle_requested);
    }

    #[test]
    fn paused_start_is_off_by_default_and_keeps_the_launch_scene() {
        assert!(!parse(&argv(["aetherfall"])).unwrap().paused_start);
        let flags = parse(&argv(["aetherfall", "--paused-start"])).unwrap();
        assert!(flags.paused_start);
        assert_eq!(flags.scene(), LaunchScene::LiveHome);
    }

    #[test]
    fn any_sky_flashes_environment_value_is_rejected() {
        assert!(check_sky_flashes_env(None).is_ok());
        for value in ["", "0", "1", "true"] {
            let error = check_sky_flashes_env(Some(value.as_ref())).unwrap_err();
            assert!(error.contains("on by default") && error.contains("--no-sky-flashes"));
        }
    }

    #[test]
    fn retired_frame_rate_flag_explains_the_default() {
        let error = parse(&argv(["aetherfall", "--show-frame-rate"])).unwrap_err();
        assert!(error.contains("on by default") && error.contains("--no-frame-rate"));
    }

    #[test]
    fn presentation_flags_preserve_the_launch_scene() {
        for args in [&[][..], &argv(["aetherfall", "--agent-playtest"])] {
            let flags = parse(args).unwrap();
            assert!(!flags.no_sky);
            assert!(!flags.no_sky_flashes);
            assert!(!flags.no_frame_rate);
            assert!(!flags.reduce_motion);
            assert!(!flags.no_edge_pan);
            assert!(!flags.short_splash);
            assert!(!flags.still_people);
        }
        let flags = parse(&argv(["aetherfall", "--no-sky"])).unwrap();
        assert!(flags.no_sky && !flags.battle_requested);
        let flags = parse(&argv(["aetherfall", "--no-sky-flashes"])).unwrap();
        assert!(flags.no_sky_flashes && !flags.battle_requested);
        let flags = parse(&argv(["aetherfall", "--no-frame-rate"])).unwrap();
        assert!(flags.no_frame_rate && !flags.battle_requested);
        let flags = parse(&argv(["aetherfall", "--reduce-motion"])).unwrap();
        assert!(flags.reduce_motion && !flags.battle_requested);
        let flags = parse(&argv(["aetherfall", "--no-edge-pan"])).unwrap();
        assert!(flags.no_edge_pan && !flags.battle_requested);
        let flags = parse(&argv(["aetherfall", "--short-splash"])).unwrap();
        assert!(flags.short_splash && !flags.battle_requested);
        let flags = parse(&argv(["aetherfall", "--still-people"])).unwrap();
        assert!(flags.still_people && !flags.battle_requested);
    }

    #[test]
    fn mock_board_accepts_the_walkers_flags() {
        for (number, expected) in [("1", 1), ("11", 11)] {
            let flags = parse(&argv([
                "aetherfall",
                "--continue",
                "--agent-playtest",
                "--mock-board",
                number,
            ]))
            .unwrap();
            assert_eq!(flags.mock_board, Some(expected));
            assert!(flags.agent_playtest);
            assert!(!flags.battle_requested);
        }
    }

    #[test]
    fn reject_bad_board() {
        for tail in [
            &["--mock-board"][..],
            &["--mock-board", "--continue"],
            &["--mock-board", "0"],
            &["--mock-board", "12"],
            &["--mock-board", "-1"],
            &["--mock-board", "Main"],
            &["--mock-board=1"],
            &["--mock-board", "1", "--mock-board", "2"],
        ] {
            let args = tail.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
            assert!(parse(&args).unwrap_err().contains("--mock-board"));
        }

        for (flag, value) in [
            ("--scenario", "unused.ron"),
            ("--replay", "unused.log"),
            ("--record", "unused.log"),
            ("--trace-frames", "unused.csv"),
        ] {
            for args in [
                argv([flag, value, "--mock-board", "1"]),
                argv(["--mock-board", "1", flag, value]),
            ] {
                assert!(parse(&args).unwrap_err().contains("battle flags"));
            }
        }
    }

    #[test]
    fn a_bad_flag_or_script_is_reported_with_its_text() {
        for (flag, value) in [
            ("--seat", "north"),
            ("--speed", "0"),
            ("--speed", "65"),
            ("--speed", "fast"),
            ("--seed", "seven"),
        ] {
            let error = parse(&argv(["aetherfall", flag, value])).unwrap_err();
            assert!(error.contains(flag) && error.contains(value), "{error}");
        }
        let error = parse(&argv(["aetherfall", "--seed"])).unwrap_err();
        assert!(error.contains("--seed"), "{error}");
        let error = parse(&argv(["aetherfall", "--scenario", "--skip-menu"])).unwrap_err();
        assert!(
            error.contains("--scenario") && error.contains("--skip-menu"),
            "{error}"
        );
        for (flag, value) in [
            ("--seed", "2"),
            ("--scenario", "a.ron"),
            ("--script", "5 cmd west Stop(squads: [1])"),
        ] {
            let error = parse(&argv(["aetherfall", "--replay", "a.log", flag, value])).unwrap_err();
            assert!(
                error.contains("replay carries its own setup and commands"),
                "{error}"
            );
        }
        let error = parse(&argv(["aetherfall", "--script", "5 jump 1 2"])).unwrap_err();
        assert!(
            error.contains("event 1") && error.contains("5 jump 1 2"),
            "{error}"
        );
    }

    #[test]
    fn a_later_camera_script_does_not_hide_replay_commands() {
        let error = parse(&argv([
            "aetherfall",
            "--replay",
            "a.log",
            "--script",
            "5 cmd west Stop(squads: [1])",
            "--script",
            "0 look 0 0 300",
        ]))
        .unwrap_err();
        assert_eq!(
            error,
            "--replay: a replay carries its own setup and commands"
        );
    }
}

//! `--home-script EVENTS`: staged Home actions fed at given home ticks, with player input left on,
//! as the battle's `--script` feeds commands (Decision M12-6, HA 3.26 "Script"). The walks use it
//! to reach the Call without a staged save.

use std::{error::Error, fmt};

use af_home::{command::HomeAction, time::HomeTick};
use bevy::prelude::*;

use crate::args::Flags;

use super::{HomeSystems, driver::HomeGame};

/// One staged action: pushed on the outbox when the Home clock stands at `tick`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeScriptEntry {
    pub tick: HomeTick,
    pub action: HomeAction,
}

/// A script entry that does not read as `<tick> <HomeAction RON>`; `index` counts the entries
/// from 0 in the order written.
#[derive(Debug, PartialEq, Eq)]
pub struct HomeScriptError {
    pub index: usize,
    pub entry: String,
    pub reason: String,
}

impl fmt::Display for HomeScriptError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "entry {} {:?}: {}",
            self.index, self.entry, self.reason
        )
    }
}

impl Error for HomeScriptError {}

/// Reads `;`-separated `<tick> <HomeAction RON>` entries, sorted by tick; entries at one tick keep
/// their written order. Empty entries are skipped.
pub fn parse(text: &str) -> Result<Vec<HomeScriptEntry>, HomeScriptError> {
    let mut entries = text
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .enumerate()
        .map(|(index, entry)| {
            parse_entry(entry).map_err(|reason| HomeScriptError {
                index,
                entry: entry.to_owned(),
                reason,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.tick);
    Ok(entries)
}

fn parse_entry(entry: &str) -> Result<HomeScriptEntry, String> {
    let (tick, action) = entry
        .split_once(char::is_whitespace)
        .ok_or("expected <tick> <HomeAction>")?;
    let tick = tick
        .parse()
        .map_err(|error| format!("bad tick {tick:?}: {error}"))?;
    let action = ron::from_str(action.trim()).map_err(|error| format!("bad action: {error}"))?;
    Ok(HomeScriptEntry { tick, action })
}

/// The script still to feed, in tick order.
#[derive(Resource)]
struct HomeScript {
    entries: Vec<HomeScriptEntry>,
    next: usize,
}

/// Registers the feed when `--home-script` was given; `args::parse` has already read the script.
pub(crate) fn add_home_script(app: &mut App, flags: &Flags) {
    let Some(text) = &flags.home_script else {
        return;
    };
    let entries = parse(text).unwrap_or_else(|error| {
        panic!("aetherfall cannot start: --home-script: {error}");
    });
    app.insert_resource(HomeScript { entries, next: 0 })
        .add_systems(Update, feed_the_home_script.in_set(HomeSystems::Input));
}

impl HomeScript {
    /// Takes the entries due at `tick`, in order. An entry whose tick has passed is logged and
    /// dropped.
    fn take_due(&mut self, tick: HomeTick) -> Vec<HomeAction> {
        let mut due = Vec::new();
        while let Some(entry) = self.entries.get(self.next) {
            if entry.tick > tick {
                break;
            }
            if entry.tick == tick {
                due.push(entry.action.clone());
            } else {
                warn!(
                    "Home script: entry {} at tick {} is late",
                    self.next, entry.tick
                );
            }
            self.next += 1;
        }
        due
    }
}

/// Pushes the entries due at the clock's tick on the outbox, which the driver stamps with that
/// tick. The script runs on over a Month loaded meanwhile, because it belongs to the run of the
/// game and not to a Month, so a walk can load a save and go on.
fn feed_the_home_script(mut script: ResMut<HomeScript>, mut game: ResMut<HomeGame>) {
    let due = script.take_due(game.sim.tick());
    if !due.is_empty() {
        game.outbox.extend(due);
    }
}

#[cfg(test)]
mod tests {
    use af_cards::use_row::Area;
    use af_home::command::{HomeCommand, Prompt};

    use super::*;
    use crate::{
        home::reach_tick,
        tests::{Scratch, launch_app_with},
    };

    #[test]
    fn a_home_script_reads_ticks_and_actions() {
        let e = parse(concat!(
            "1 Dismiss(StartCard);",
            "1 Assign(bench: 0, job: Research(discovery: \"PLA-2c\"));",
            "2341 FileTender(area: Planet)"
        ))
        .unwrap();
        assert_eq!(
            (e.len(), e[2].tick, e[2].action.clone()),
            (3, 2_341, HomeAction::FileTender { area: Area::Planet })
        );
        let error = parse("1 Dismiss(StartCard);x FileTender(area: Planet)").unwrap_err();
        assert_eq!(error.index, 1);
        assert!(error.to_string().starts_with("entry 1 "), "{error}");
        assert_eq!(parse("1 Jump").unwrap_err().index, 0);
    }

    #[test]
    fn a_home_script_is_sorted_by_tick_and_keeps_the_order_within_a_tick() {
        let e = parse("5 GoToWeighing; 1 Dismiss(StartCard) ;; 1 CloseMonth").unwrap();
        let order: Vec<_> = e.iter().map(|entry| entry.tick).collect();
        assert_eq!(order, [1, 1, 5]);
        assert_eq!(e[0].action, HomeAction::Dismiss(Prompt::StartCard));
        assert_eq!(e[1].action, HomeAction::CloseMonth);
    }

    #[test]
    fn an_entry_whose_tick_has_passed_is_dropped() {
        let mut script = HomeScript {
            entries: parse("1 GoToWeighing; 3 CloseMonth; 5 StartWeighing").unwrap(),
            next: 0,
        };
        assert_eq!(script.take_due(3), [HomeAction::CloseMonth]);
        assert_eq!(script.next, 2);
        assert!(script.take_due(4).is_empty());
        assert_eq!(script.take_due(5), [HomeAction::StartWeighing]);
        assert!(script.take_due(6).is_empty());
    }

    #[test]
    fn the_home_script_feeds_its_actions_at_their_ticks() {
        let scratch = Scratch::new("home-script-feed");
        let save = scratch.0.join("home-save.ron");
        let flags = [
            "--home",
            "--new",
            "--home-save",
            save.to_str().unwrap(),
            "--home-script",
            "1 Dismiss(StartCard)",
        ];
        let mut app = launch_app_with(&scratch, &flags, |_| {});
        app.update();
        reach_tick(&mut app, 1);
        reach_tick(&mut app, 3);
        assert_eq!(
            app.world().resource::<HomeGame>().log.commands,
            [HomeCommand {
                tick: 1,
                action: HomeAction::Dismiss(Prompt::StartCard),
            }]
        );
    }
}

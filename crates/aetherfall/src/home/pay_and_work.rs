//! What a payment and people at work sound like: `data/home/pay_and_work.ron` names the files.
mod paying;
mod working;

use bevy::prelude::*;
use serde::Deserialize;

pub(super) use paying::CostsHeard;

use crate::args::Flags;

#[derive(Resource, Deserialize)]
#[serde(deny_unknown_fields)]
struct PayAndWork {
    pay: Cue,
    work: WorkSounds,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cue {
    clip: String,
    volume_db: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkSounds {
    clips: Vec<String>,
    volume_db: f32,
    at_once: usize,
    pause_s: (f32, f32),
    hours: (f32, f32),
    reach_m: f32,
}

impl PayAndWork {
    /// What the game is built with. Its test reads it, so a fault never ships.
    fn shipped() -> Self {
        ron::from_str(include_str!("../../../../data/home/pay_and_work.ron"))
            .unwrap_or_else(|error| panic!("pay_and_work.ron: {error}"))
    }
}

fn path_of(clip: &str) -> String {
    format!("audio/{clip}")
}

fn volume_of(decibels: f32) -> f32 {
    10_f32.powf(decibels / 20.)
}

pub(super) fn add(app: &mut App, flags: &Flags) {
    if flags.no_sound || !app.world().contains_resource::<Assets<AudioSource>>() {
        return;
    }
    app.insert_resource(PayAndWork::shipped());
    paying::add(app);
    working::add(app);
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn the_shipped_file_names_recordings_that_exist_and_times_that_can_be() {
        let sounds = PayAndWork::shipped();
        let audio = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        for clip in sounds.work.clips.iter().chain([&sounds.pay.clip]) {
            let file = audio.join(path_of(clip));
            assert!(file.is_file(), "{}", file.display());
        }
        let work = sounds.work;
        // One sound more than are heard at once, so that the next is another one.
        assert!(work.at_once >= 1 && work.clips.len() > work.at_once);
        assert!(work.pause_s.0 >= 0. && work.pause_s.0 <= work.pause_s.1);
        assert!(work.hours.0 < work.hours.1);
        assert!(work.reach_m > 0.);
    }
}

//! What a payment and people at work sound like: `data/home/pay_and_work.ron` names the files.
mod paying;
mod working;

use bevy::prelude::*;
use gt_synth::XorShift64;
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
    clips: Vec<String>,
    volume_db: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkSounds {
    clips: Vec<String>,
    volume_db: f32,
    at_once: usize,
    pause_s: (f32, f32),
    voices: Voices,
    hours: (f32, f32),
    reach_m: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Voices {
    clips: Vec<String>,
    pause_s: (f32, f32),
}

impl PayAndWork {
    /// What the game is built with. Its test reads it, so a fault never ships.
    fn shipped() -> Self {
        ron::from_str(include_str!("../../../../data/home/pay_and_work.ron"))
            .unwrap_or_else(|error| panic!("pay_and_work.ron: {error}"))
    }
}

/// One of `clips` by chance, but none that is `barred`.
fn another<'a>(
    clips: &'a [String],
    barred: &[String],
    random: &mut XorShift64,
) -> Option<&'a String> {
    let free: Vec<_> = clips.iter().filter(|clip| !barred.contains(clip)).collect();
    let drawn = (random.next_f32() * free.len() as f32) as usize;
    free.get(drawn).copied()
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

    use af_home::data::HomeData;

    use super::*;

    #[test]
    fn the_shipped_file_names_recordings_that_exist_and_times_that_can_be() {
        let sounds = PayAndWork::shipped();
        let audio = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let PayAndWork { pay, work } = sounds;
        for clip in [&pay.clips, &work.clips, &work.voices.clips]
            .into_iter()
            .flatten()
        {
            let file = audio.join(path_of(clip));
            assert!(file.is_file(), "{}", file.display());
        }
        // More than can be barred, so that there always is another one.
        assert!(pay.clips.len() > 1 && work.voices.clips.len() > 1);
        let places = usize::from(HomeData::builtin().unwrap().shelf.plots);
        assert!(work.at_once >= 1 && work.clips.len() > work.at_once * places);
        for (least, most) in [work.pause_s, work.voices.pause_s] {
            assert!(least >= 0. && least <= most);
        }
        assert!(work.hours.0 < work.hours.1);
        assert!(work.reach_m > 0.);
    }
}

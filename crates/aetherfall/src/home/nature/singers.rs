use serde::Deserialize;

use super::{
    climate::{Air, SolarHour},
    perches::Point,
};

pub type Kind = usize;

#[derive(Deserialize)]
pub enum Perch {
    Plants(Vec<String>, f32),
    Overhead(f32),
    Water(Vec<Point>),
}

#[derive(Deserialize)]
pub enum Activity {
    Flow,
    Calls(Rules),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub hours: Vec<(f32, f32)>,
    pub celsius: (f32, f32, f32, f32),
    pub clouds: f32,
    pub stops_in: (f32, f32),
    pub share: f32,
    #[serde(default)]
    pub answers: bool,
    #[serde(default)]
    daylight_only: bool,
    solo_group: Option<String>,
    cool_clips: Option<(f32, usize)>,
}

impl Rules {
    pub fn excludes(&self, other: &Self) -> bool {
        self.solo_group.is_some() && self.solo_group == other.solo_group
    }

    pub fn weight(&self, hour: SolarHour, air: Air, continuing: bool) -> f32 {
        let (start, low, thin, high) = self.celsius;
        let (rain, storm) = self.stops_in;
        let in_hours = self
            .hours
            .iter()
            .any(|&(from, to)| (from..to).contains(&hour.0));
        if !in_hours
            || air.celsius < if continuing { low } else { start }
            || air.celsius >= high
            || air.rain() > rain
            || air.storm >= storm
            || (self.daylight_only && !air.daylight)
        {
            return 0.;
        }
        let heat = ((high - air.celsius) / (high - thin)).min(1.);
        let sky = 1. - (1. - self.clouds) * air.clouds;
        self.share * heat * sky
    }
}

pub struct Cut {
    pub name: String,
    pub fade_s: f32,
}

pub struct Singer {
    pub name: String,
    pub clips: Vec<Cut>,
    pub reach_m: f32,
    pub volume: f32,
    pub perch: Perch,
    pub activity: Activity,
}

impl Singer {
    pub fn calls(&self) -> Option<&Rules> {
        match &self.activity {
            Activity::Flow => None,
            Activity::Calls(rules) => Some(rules),
        }
    }

    pub fn water(&self) -> bool {
        matches!(self.activity, Activity::Flow)
    }

    pub fn needs_garden(&self) -> bool {
        !self.water() && !matches!(self.perch, Perch::Overhead(_))
    }

    pub fn clip_range(&self, air: Air) -> std::ops::Range<usize> {
        let Some((threshold, first)) = self.calls().and_then(|rules| rules.cool_clips) else {
            return 0..self.clips.len();
        };
        if air.celsius > threshold {
            0..first - 1
        } else {
            first - 1..self.clips.len()
        }
    }
}

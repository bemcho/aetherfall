use super::{
    climate::{Air, SolarHour},
    perches::Point,
};

pub type Kind = usize;

pub enum Perch {
    Plants(Vec<String>, f32),
    Overhead(f32),
    Water(Vec<Point>),
}

pub struct Singer {
    pub name: String,
    pub clips: Vec<String>,
    pub hours: Vec<(f32, f32)>,
    pub celsius: (f32, f32, f32, f32),
    pub clouds: f32,
    pub stops_in: (f32, f32),
    pub reach_m: f32,
    pub volume: f32,
    pub perch: Perch,
    pub share: f32,
}

impl Singer {
    pub fn water(&self) -> bool {
        matches!(self.name.as_str(), "brook" | "waterfall")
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
            || (self.name == "cicada" && !air.daylight)
        {
            return 0.;
        }
        let heat = ((high - air.celsius) / (high - thin)).min(1.);
        let sky = 1. - (1. - self.clouds) * air.clouds;
        self.share * heat * sky
    }

    pub fn clip_range(&self, air: Air) -> std::ops::Range<usize> {
        if self.name == "tree-cricket" {
            let clear = self.clips.len() / 2;
            if air.celsius > 22. {
                0..clear
            } else {
                clear..self.clips.len()
            }
        } else {
            0..self.clips.len()
        }
    }
}

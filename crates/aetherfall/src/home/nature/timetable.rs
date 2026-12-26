use super::{
    climate::{Air, SolarHour},
    perches::{Perches, Point},
    singers::{Kind, Singer},
};

#[derive(Clone, Copy)]
pub struct Moment {
    pub real_s: f64,
    pub air: Air,
    pub hour: SolarHour,
    pub clock_runs: bool,
    pub listener: Point,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Singing {
    pub kind: Kind,
    pub at: Point,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Call {
    pub kind: Kind,
    pub clip: usize,
    pub at: Point,
    pub volume: f32,
}

impl Call {
    pub fn site(self) -> Singing {
        Singing {
            kind: self.kind,
            at: self.at,
        }
    }
}

struct Dice(u64);

impl Dice {
    fn unit(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 32) as f64 / 4294967296.
    }

    fn delay(&mut self, low: f64, high: f64) -> f64 {
        low + self.unit() * (high - low)
    }
}

#[derive(Default, Clone)]
struct History {
    ready: Option<f64>,
    last_site: Option<Point>,
    recent: [Option<usize>; 2],
}

impl History {
    fn clip(&mut self, dice: &mut Dice, range: std::ops::Range<usize>) -> usize {
        let avoid = range.len().saturating_sub(1).min(2);
        let mut options = range.filter(|clip| !self.recent[..avoid].contains(&Some(*clip)));
        let index = (dice.unit() * options.clone().count() as f64) as usize;
        let clip = options.nth(index).expect("a singer has clips");
        self.recent = [Some(clip), self.recent[0]];
        clip
    }
}

pub struct Timetable {
    pub singers: Vec<Singer>,
    pub perches: Perches,
    dice: Dice,
    history: Vec<History>,
    running: Option<bool>,
    next_s: f64,
    last_s: f64,
    reply: Option<(f64, Singing)>,
    before_rest: u8,
}

impl Timetable {
    pub fn new(seed: u64) -> Self {
        Self {
            singers: Vec::new(),
            perches: Perches::default(),
            dice: Dice(seed),
            history: Vec::new(),
            running: None,
            next_s: 0.,
            last_s: f64::NEG_INFINITY,
            reply: None,
            before_rest: 0,
        }
    }

    pub fn with_singers(mut self, singers: Vec<Singer>) -> Self {
        self.history.resize(singers.len(), History::default());
        self.perches = Perches::of([], &singers);
        self.singers = singers;
        self
    }

    pub fn next(&mut self, now: Moment, singing: &[Singing]) -> Option<Call> {
        if self.running != Some(now.clock_runs) {
            self.running = Some(now.clock_runs);
            self.reply = None;
            self.next_s = now.real_s
                + if now.clock_runs {
                    0.
                } else {
                    self.dice.delay(12., 40.)
                };
            self.before_rest = self.dice.delay(3., 6.) as u8;
        }
        let (site, replying) = self.choose(now, singing)?;
        self.schedule(now, site, replying);
        Some(self.call(site, now.air))
    }

    fn choose(&mut self, now: Moment, singing: &[Singing]) -> Option<(Singing, bool)> {
        let answer = self
            .reply
            .filter(|(due, _)| now.real_s >= *due && now.real_s - self.last_s <= 5.);
        let mut selected = None;
        let mut total = 0.;
        let full = singing.len() >= 2 || now.real_s - self.last_s < 1.;
        for (kind, singer) in self.singers.iter().enumerate() {
            let Some(rules) = singer.calls() else {
                continue;
            };
            let history = &mut self.history[kind];
            let continuing = history
                .last_site
                .is_some_and(|p| p.distance_squared(now.listener) < singer.reach_m.powi(2));
            let weight = rules.weight(now.hour, now.air, continuing);
            let mut sites = self
                .perches
                .near(kind, now.listener, singer.reach_m)
                .peekable();
            if weight == 0. || sites.peek().is_none() {
                history.ready = None;
                history.last_site = None;
                continue;
            }
            let ready = history
                .ready
                .get_or_insert_with(|| now.real_s + self.dice.delay(1., 4.));
            if full || now.real_s < *ready {
                continue;
            }
            let replying = answer.is_some_and(|(_, from)| from.kind == kind);
            if !replying
                && (now.real_s < self.next_s || self.reply.is_some_and(|(due, _)| due > now.real_s))
            {
                continue;
            }
            let blocked = singing.iter().any(|other| {
                (other.kind == kind && !replying)
                    || self.singers[other.kind]
                        .calls()
                        .is_some_and(|other| rules.excludes(other))
            });
            if blocked {
                continue;
            }
            // Choose one nearby site per kind. Dense gardens must not drown out a lone tree.
            let mut best = None;
            let mut best_score = f64::INFINITY;
            for at in sites {
                if replying && answer.is_some_and(|(_, from)| from.at == at) {
                    continue;
                }
                let distance = at.distance_squared(now.listener);
                let score = (1. + f64::from(distance)) * self.dice.delay(0.25, 1.);
                if score < best_score {
                    best_score = score;
                    best = Some(at);
                }
            }
            let Some(at) = best else { continue };
            let site = Singing { kind, at };
            if replying {
                selected = Some((site, true));
                break;
            }
            total += f64::from(weight);
            if self.dice.unit() * total < f64::from(weight) {
                selected = Some((site, false));
            }
        }
        if answer.is_some() {
            self.reply = None;
        }
        // The weighted draw picks *which* animal. Below a total share of one,
        // the unused share buys silence for a full interval, even for one animal.
        if matches!(selected, Some((_, false))) && total < 1. && self.dice.unit() >= total {
            self.next_attempt(now);
            return None;
        }
        selected
    }

    fn next_attempt(&mut self, now: Moment) {
        self.next_s = now.real_s
            + if now.clock_runs {
                self.dice.delay(4., 12.)
            } else {
                self.dice.delay(12., 40.)
            };
    }

    fn schedule(&mut self, now: Moment, site: Singing, replying: bool) {
        self.history[site.kind].last_site = Some(site.at);
        self.last_s = now.real_s;
        self.reply = None;
        let rest = !now.clock_runs && self.before_rest == 1;
        let may_answer =
            !rest && !replying && self.singers[site.kind].calls().is_some_and(|r| r.answers);
        if !now.clock_runs {
            self.before_rest -= 1;
        }
        if rest {
            self.before_rest = self.dice.delay(3., 6.) as u8;
            // Leave room for the longest phrase before the silent interval.
            self.next_s = now.real_s + 6. + self.dice.delay(20., 54.);
        } else {
            self.next_attempt(now);
        }
        if may_answer && self.dice.unit() < 0.22 {
            self.reply = Some((now.real_s + self.dice.delay(2., 5.), site));
        }
    }

    pub fn nearest_water(&self, listener: Point) -> Option<Singing> {
        self.singers
            .iter()
            .enumerate()
            .filter(|(_, s)| s.water())
            .flat_map(|(kind, s)| {
                self.perches
                    .near(kind, listener, s.reach_m)
                    .map(move |at| Singing { kind, at })
            })
            .min_by(|a, b| {
                a.at.distance_squared(listener)
                    .total_cmp(&b.at.distance_squared(listener))
            })
    }

    pub fn call(&mut self, site: Singing, air: Air) -> Call {
        let singer = &self.singers[site.kind];
        let clip = self.history[site.kind].clip(&mut self.dice, singer.clip_range(air));
        Call {
            kind: site.kind,
            at: site.at,
            clip,
            volume: singer.volume,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        climate::{air, solar_hour},
        load_singers,
        perches::Plant,
    };
    use super::*;

    fn city(seed: u64) -> Timetable {
        let mut table = Timetable::new(seed).with_singers(load_singers().unwrap());
        let plants = [
            "cypress",
            "olive",
            "dogrose",
            "drygrass",
            "shrub",
            "pillar-vine",
            "pond-iris",
        ]
        .map(|species| Plant {
            species,
            foot: Point::default(),
            height: 1.,
        });
        table.perches = Perches::of(plants, &table.singers);
        table
    }

    fn moment(step: u32, tick: u32, running: bool) -> Moment {
        let hour = solar_hour(tick);
        Moment {
            real_s: f64::from(step) / 4.,
            hour,
            air: air(hour, 0., 0.),
            clock_runs: running,
            listener: Point::default(),
        }
    }

    #[test]
    fn cicada_starts_in_heat_and_continues_down_to_22() {
        let mut table = city(31);
        let mut now = moment(0, 120, true);
        let cicada = table
            .singers
            .iter()
            .find(|s| s.name == "cicada")
            .unwrap()
            .calls()
            .unwrap();
        for (h, t, continuing, allowed) in [
            (8.9, 27., false, false),
            (19., 27., true, false),
            (13., 24.9, false, false),
            (9., 25., false, true),
            (13., 22., true, true),
            (13., 21.9, true, false),
        ] {
            now.air.celsius = t;
            assert_eq!(
                cicada.weight(SolarHour(h), now.air, continuing) > 0.,
                allowed
            );
        }
        table.perches = Perches::of(
            [Plant {
                species: "olive",
                foot: Point::default(),
                height: 2.,
            }],
            &table.singers,
        );
        let mut live = Vec::new();
        for step in 0..200 {
            let time = moment(step, 120, true);
            if let Some(call) = table.next(time, &live) {
                live.push(call.site());
            }
        }
        assert_eq!(live.len(), 1);
        assert_eq!(table.singers[live[0].kind].name, "cicada");
    }

    #[test]
    fn even_light_rain_stops_every_insect() {
        let table = city(47);
        for singer in &table.singers {
            if singer.name.ends_with("cricket") || matches!(singer.name.as_str(), "bee" | "cicada")
            {
                let rules = singer.calls().unwrap();
                let hour = SolarHour(rules.hours[0].0);
                let mut sample = air(hour, 0., 0.46);
                sample.celsius = 26.;
                assert_eq!(rules.weight(hour, sample, false), 0.);
                sample.storm = 0.;
                assert!(rules.weight(hour, sample, false) > 0.);
            }
        }
    }

    #[test]
    fn a_lone_singer_can_skip_a_whole_interval() {
        for (name, species, tick, clouds, expected) in [
            ("nightingale", "elder", 220, 0., 0.1),
            ("cicada", "olive", 120, 1., 0.15),
            ("cicada", "olive", 120, 0., 1.),
        ] {
            let mut singers = load_singers().unwrap();
            singers.retain(|s| s.name == name);
            assert_eq!(singers.len(), 1);
            singers[0].name = "renamed".into();
            let mut table = Timetable::new(17).with_singers(singers);
            table.perches = Perches::of(
                [Plant {
                    species,
                    foot: Point::default(),
                    height: 1.,
                }],
                &table.singers,
            );
            let mut now = moment(0, tick, true);
            now.air = air(now.hour, clouds, 0.);
            assert!(table.next(now, &[]).is_none());
            now.real_s = 4.;
            let mut heard = 0;
            for _ in 0..2000 {
                if table.next(now, &[]).is_some() {
                    heard += 1;
                }
                assert!((4.0..=12.0).contains(&(table.next_s - now.real_s)));
                now.real_s = table.next_s;
            }
            let rate = f64::from(heard) / 2000.;
            assert!(
                (rate - expected).abs() < 0.03,
                "{name} at cloud {clouds}: {rate}"
            );
        }
    }

    #[test]
    fn a_due_answer_is_not_thinned_a_second_time() {
        let mut table = city(11);
        let kind = table.singers.iter().position(|s| s.name == "owl").unwrap();
        table.singers[kind].name = "renamed".into();
        let mut now = moment(0, 220, true);
        assert!(table.next(now, &[]).is_none());
        let from = Singing {
            kind,
            at: Point([1., 1., 1.]),
        };
        table.reply = Some((4., from));
        table.last_s = 0.;
        table.next_s = 10.;
        now.real_s = 4.;
        let answer = table.next(now, &[from]).unwrap();
        assert_eq!(answer.kind, kind);
        assert_ne!(answer.at, from.at);
        assert!(table.reply.is_none());
    }

    #[test]
    fn a_fifteen_second_july_night_is_rarely_empty() {
        let nights = (0..100)
            .filter(|&seed| {
                let mut table = city(seed);
                (0..60).any(|step| table.next(moment(step, 180 + step, true), &[]).is_some())
            })
            .count();
        assert!(nights >= 95, "{nights} nights");
    }

    fn held(seed: u64) -> Vec<(u32, Call)> {
        let mut table = city(seed);
        let mut calls = Vec::new();
        let mut playing: Vec<(u32, Singing)> = Vec::new();
        for step in 0..2400 {
            playing.retain(|&(end, _)| end > step);
            let live: Vec<_> = playing.iter().map(|&(_, site)| site).collect();
            if let Some(call) = table.next(moment(step, 200, false), &live) {
                playing.push((step + 24, call.site()));
                calls.push((step, call));
            }
            assert!(playing.len() <= 2);
        }
        calls
    }

    #[test]
    fn ten_minutes_held_have_long_silences_and_repeat_with_the_seed() {
        let calls = held(173);
        assert_eq!(calls, held(173));
        assert!(
            calls
                .windows(2)
                .filter(|pair| pair[1].0 - pair[0].0 >= 4 * (20 + 6))
                .count()
                >= 2
        );
    }

    #[test]
    fn no_catch_up_after_a_jump() {
        let mut table = city(82);
        let mut last: Option<u32> = None;
        for step in 0..320 {
            let tick = if step < 160 { step } else { step + 240 };
            if table.next(moment(step, tick % 240, true), &[]).is_some() {
                if let Some(previous) = last {
                    assert!(step - previous >= 4);
                }
                last = Some(step);
            }
        }
        assert!(last.is_some());
    }

    #[test]
    fn warm_and_cool_tree_crickets_keep_their_own_phrases() {
        let mut table = city(93);
        let kind = table
            .singers
            .iter()
            .position(|s| s.name == "tree-cricket")
            .unwrap();
        let site = Singing {
            kind,
            at: Point::default(),
        };
        for (tick, prefix) in [(200, "tree-cricket-isolated"), (236, "tree-cricket-slow")] {
            let mut recent = [None; 2];
            for _ in 0..32 {
                let clip = table.call(site, moment(0, tick, false).air).clip;
                assert!(!recent.contains(&Some(clip)));
                assert!(table.singers[kind].clips[clip].name.starts_with(prefix));
                recent = [Some(clip), recent[0]];
            }
        }
    }

    #[test]
    fn bare_city_has_only_water_and_swifts() {
        let table = Timetable::new(9).with_singers(load_singers().unwrap());
        for (kind, singer) in table.singers.iter().enumerate() {
            assert_eq!(
                table
                    .perches
                    .near(kind, Point::default(), 1000.)
                    .next()
                    .is_some(),
                singer.water() || singer.name == "swifts"
            );
        }
    }
    #[test]
    fn every_kind_is_heard_across_five_r12_views_in_45_days() {
        let mut table = Timetable::new(37).with_singers(load_singers().unwrap());
        let Some(perches) = super::super::installed_perches(&table.singers) else {
            eprintln!("Skipping the r12 listening tour without installed gardens");
            return;
        };
        table.perches = perches;
        let mut heard = vec![false; table.singers.len()];
        let stops = [
            [-36., 2., 224.],
            [145., 15., 293.],
            [-466.81, 15., 42.94],
            [-108., 7., 303.],
            [185., 3., 165.],
        ];
        let mut playing: Vec<(u32, Singing)> = Vec::new();
        for step in 0..45 * 240 {
            let mut now = moment(step, step % 240, true);
            now.listener = Point(stops[step as usize / 240 % stops.len()]);
            playing.retain(|&(end, _)| end > step);
            let live: Vec<_> = playing.iter().map(|&(_, site)| site).collect();
            if let Some(call) = table.next(now, &live) {
                heard[call.kind] = true;
                playing.push((step + 24, call.site()));
            }
            if let Some(water) = table.nearest_water(now.listener) {
                heard[water.kind] = true;
            }
        }
        for (singer, heard) in table.singers.iter().zip(heard) {
            assert!(heard, "missing {}", singer.name);
        }
    }
}

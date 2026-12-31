//! Who the residents are drawn as, how many there are, how large they are and how fast they walk,
//! from `data/home/residents.ron`. It is the one source of these numbers: the city's table has
//! walker numbers of its own for its sealed layout, and no resident is drawn or walked by them.
//! The file is written in real metres; `ResidentRules::in_city` takes every length and speed of it
//! into the city's units.

use std::{collections::BTreeSet, fmt};

use bevy::prelude::Resource;
use serde::Deserialize;

use super::{
    gives_way::GiveWayRules,
    life::{BenchRules, MAX_GROUP},
};
use crate::home::{
    city_scale::CityScale,
    crowd::{BerthRoom, Crowding, PhaseCounts},
};

const RESIDENTS_RON: &str = include_str!("../../../../../data/home/residents.ron");
const WHOLE_PM: u16 = 1_000;
/// What two f32 heights may lose of the room between them.
const ROUNDING_M: f32 = 1e-4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Kind {
    Woman,
    Man,
    Child,
    Dog,
}

impl Kind {
    const ALL: [Self; 4] = [Self::Woman, Self::Man, Self::Child, Self::Dog];

    /// How many figures of this kind the largest party needs, so that no two of it look alike. A
    /// party has at most one child, and no more dogs than there are dog figures.
    fn needed(self) -> usize {
        match self {
            Self::Woman | Self::Man => MAX_GROUP,
            Self::Child | Self::Dog => 1,
        }
    }
}

/// One model the residents are drawn as, in its own clothes and at its own size.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Figure {
    /// The model's name in `assets/models/residents`, without `.glb`.
    pub file: String,
    pub kind: Kind,
    /// Soles to the top of the model.
    pub height_m: f32,
    /// How far one cycle of its walk carries it.
    pub cycle_m: f32,
    /// How far to a side of its middle line its skin reaches while it walks.
    pub reach_m: f32,
    /// Whether it has no clips to sit on a bench with.
    #[serde(default)]
    pub never_sits: bool,
}

impl Figure {
    /// Whether somebody in it may sit on a bench. Children have clips of their own, which nothing
    /// plays yet.
    pub fn sits_on_benches(&self) -> bool {
        matches!(self.kind, Kind::Woman | Kind::Man) && !self.never_sits
    }
}

/// A part of the grown people and how tall they are.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeightBand {
    /// Thousandths of the grown people.
    pub share_pm: u16,
    pub from_m: f32,
    pub to_m: f32,
}

/// How tall the grown people are.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Heights {
    pub bands: Vec<HeightBand>,
    /// The least by which the heights of two grown companions differ.
    pub apart_m: f32,
}

impl Heights {
    pub fn shortest_m(&self) -> f32 {
        let from_m = self.bands.iter().map(|band| band.from_m);
        from_m.fold(f32::INFINITY, f32::min)
    }

    pub fn tallest_m(&self) -> f32 {
        let to_m = self.bands.iter().map(|band| band.to_m);
        to_m.fold(0.0, f32::max)
    }

    /// The height nearest to `drawn_m`, in steps of `apart_m` to either side of it, that differs
    /// by `apart_m` from every one in `beside_m`: the heights of at most a party's other people.
    pub fn clear_of(&self, drawn_m: f32, beside_m: &[f32]) -> f32 {
        let within = self.shortest_m()..=self.tallest_m();
        let is_free = |height_m: &f32| {
            let is_apart = |&other_m: &f32| (height_m - other_m).abs() >= self.apart_m - ROUNDING_M;
            within.contains(height_m) && beside_m.iter().all(is_apart)
        };
        let steps = ((self.tallest_m() - self.shortest_m()) / self.apart_m).ceil() as u16;
        (0..=steps)
            .flat_map(|step| {
                let off_m = f32::from(step) * self.apart_m;
                [drawn_m + off_m, drawn_m - off_m]
            })
            .find(is_free)
            .expect("residents.ron's spread is checked to hold a party's heights")
    }
}

/// The room bodies keep beside each other.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyRoom {
    /// Between two that stand or walk side by side.
    pub shoulders_m: f32,
    /// How much farther apart than the lag asks for the rows that a party keeps walk: at a corner
    /// the file on the inside is shorter than the middle line, so rows close up there.
    pub turn_m: f32,
    /// The least that those who walk plan to keep to everybody of another party. It is more than
    /// what a look ahead in straight pieces can cut off the corners of two ways.
    pub strangers_m: f32,
}

/// How long a party stays in a place of the city, from the least to the most.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stays {
    pub stand_s: [u16; 2],
    pub greet_s: [u16; 2],
}

/// How near the eye a walker is drawn as its figure.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FigureRange {
    /// Somebody not yet drawn so.
    pub new_m: f32,
    /// Somebody who is.
    pub kept_m: f32,
}

#[derive(Resource, Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResidentRules {
    pub people: u16,
    /// The pace of a person `pace_height_m` tall.
    pub pace_m_s: f32,
    pub pace_height_m: f32,
    /// The thousandths of the people who show in each phase.
    pub visible: PhaseCounts,
    pub heights: Heights,
    pub body_room: BodyRoom,
    pub berth: BerthRoom,
    pub city_stays: Stays,
    pub gives_way: GiveWayRules,
    pub benches: BenchRules,
    pub figure_range: FigureRange,
    pub figures: Vec<Figure>,
    /// None as the file is written, in real metres.
    #[serde(skip)]
    pub(super) scale: Option<CityScale>,
}

#[derive(Debug)]
pub enum ResidentRulesError {
    Syntax(ron::error::SpannedError),
    Nobody,
    Pace(f32),
    Heights,
    Room,
    Stays,
    GivesWay,
    Benches,
    Share(u16),
    Size { file: String },
    TwiceListed { file: String },
    TooFew { kind: Kind, needed: usize },
}

impl fmt::Display for ResidentRulesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => write!(f, "{error}"),
            Self::Nobody => write!(f, "people must be more than 0"),
            Self::Pace(pace_m_s) => write!(
                f,
                "pace_m_s and pace_height_m must be more than 0, with pace_m_s {pace_m_s}"
            ),
            Self::Heights => write!(
                f,
                "the heights bands must add up to {WHOLE_PM} thousandths, each from a length up to \
                 a longer one, and span {} times apart_m",
                2 * MAX_GROUP
            ),
            Self::Room => write!(f, "body_room, berth and figure_range must be lengths"),
            Self::Stays => write!(
                f,
                "city_stays must be ranges of seconds, each from more than 0 to no less"
            ),
            Self::GivesWay => write!(
                f,
                "gives_way must be numbers over 0, and neighbour_m no more than most_m"
            ),
            Self::Benches => write!(
                f,
                "benches must have lengths and stands_waiting_s over 0, arrives_m no less than \
                 stands_m, shares in thousandths, and pieces from more than 0 to no less"
            ),
            Self::Share(share_pm) => write!(f, "a visible share of {share_pm} is over {WHOLE_PM}"),
            Self::Size { file } => {
                write!(
                    f,
                    "{file}: height_m, cycle_m and reach_m must be more than 0"
                )
            }
            Self::TwiceListed { file } => write!(f, "{file} is listed twice"),
            Self::TooFew { kind, needed } => {
                write!(f, "at least {needed} figures of kind {kind:?} are needed")
            }
        }
    }
}

impl std::error::Error for ResidentRulesError {}

impl ResidentRules {
    pub fn parse(text: &str) -> Result<Self, ResidentRulesError> {
        let rules: Self = ron::from_str(text).map_err(ResidentRulesError::Syntax)?;
        rules.check_the_crowd()?;
        rules.check_the_heights()?;
        rules.check_the_room()?;
        rules.check_the_stays()?;
        rules.check_the_giving_way()?;
        if !rules.benches.are_sound() {
            return Err(ResidentRulesError::Benches);
        }
        rules.check_the_figures()?;
        Ok(rules)
    }

    /// The rules the game is built with, as written: in real metres, which are the old Table's own.
    /// Their test reads them, so a fault never ships.
    pub fn as_written() -> Self {
        Self::parse(RESIDENTS_RON).unwrap_or_else(|error| panic!("residents.ron: {error}"))
    }

    /// The rules the city's residents live by.
    #[cfg(test)]
    pub fn shipped() -> Self {
        Self::as_written().in_city(CityScale::shipped())
    }

    /// These rules as written, with every length and speed taken into the units of a city of
    /// `scale`. From then on every `_m` of them is in the map's metres.
    pub fn in_city(mut self, scale: CityScale) -> Self {
        debug_assert!(self.scale.is_none(), "rules are taken into a city once");
        let bands = self.heights.bands.iter_mut();
        let figures = self.figures.iter_mut();
        let lengths = [
            &mut self.pace_m_s,
            &mut self.pace_height_m,
            &mut self.heights.apart_m,
            &mut self.body_room.shoulders_m,
            &mut self.body_room.turn_m,
            &mut self.body_room.strangers_m,
            &mut self.berth.reach_m,
            &mut self.berth.alone_reach_m,
            &mut self.berth.between_parties_m,
            &mut self.berth.row_m,
            &mut self.berth.level_m,
            &mut self.gives_way.most_m,
            &mut self.gives_way.neighbour_m,
            &mut self.gives_way.player_m,
            &mut self.gives_way.level_m,
            &mut self.gives_way.storey_m,
            &mut self.benches.seat_m,
            &mut self.benches.arrives_m,
            &mut self.benches.stands_m,
            &mut self.benches.upright_to_m,
            &mut self.figure_range.new_m,
            &mut self.figure_range.kept_m,
        ];
        lengths
            .into_iter()
            .chain(bands.flat_map(|band| [&mut band.from_m, &mut band.to_m]))
            .chain(figures.flat_map(|figure| {
                [
                    &mut figure.height_m,
                    &mut figure.cycle_m,
                    &mut figure.reach_m,
                ]
            }))
            .for_each(|length_m| *length_m = scale.metres(*length_m));
        self.scale = Some(scale);
        self
    }

    /// `real_m` real metres in the map's metres of these rules.
    pub fn metres(&self, real_m: f32) -> f32 {
        self.scale.map_or(real_m, |scale| scale.metres(real_m))
    }

    /// The pace of a person `height_m` tall.
    pub fn pace_of_m_s(&self, height_m: f32) -> f32 {
        self.pace_m_s * height_m / self.pace_height_m
    }

    /// No resident walks faster.
    pub fn fastest_pace_m_s(&self) -> f32 {
        self.pace_of_m_s(self.heights.tallest_m())
    }

    fn check_the_crowd(&self) -> Result<(), ResidentRulesError> {
        if self.people == 0 {
            return Err(ResidentRulesError::Nobody);
        }
        if !is_a_length(self.pace_m_s) || !is_a_length(self.pace_height_m) {
            return Err(ResidentRulesError::Pace(self.pace_m_s));
        }
        let PhaseCounts {
            dawn_pm,
            work_pm,
            commons_pm,
            night_pm,
        } = self.visible;
        match [dawn_pm, work_pm, commons_pm, night_pm]
            .into_iter()
            .find(|&share_pm| share_pm > WHOLE_PM)
        {
            Some(share_pm) => Err(ResidentRulesError::Share(share_pm)),
            None => Ok(()),
        }
    }

    fn check_the_heights(&self) -> Result<(), ResidentRulesError> {
        let Heights { bands, apart_m } = &self.heights;
        let shares: u32 = bands.iter().map(|band| u32::from(band.share_pm)).sum();
        let are_spans = bands
            .iter()
            .all(|band| is_a_length(band.from_m) && is_a_length(band.to_m - band.from_m));
        // Room for a party: each companion can rule out two steps of the search for a free height.
        let spread_m = self.heights.tallest_m() - self.heights.shortest_m();
        let holds_a_party = is_a_length(*apart_m) && spread_m >= *apart_m * (2 * MAX_GROUP) as f32;
        if shares == u32::from(WHOLE_PM) && are_spans && holds_a_party {
            Ok(())
        } else {
            Err(ResidentRulesError::Heights)
        }
    }

    fn check_the_room(&self) -> Result<(), ResidentRulesError> {
        let BodyRoom {
            shoulders_m,
            turn_m,
            strangers_m,
        } = self.body_room;
        let BerthRoom {
            reach_m,
            alone_reach_m,
            between_parties_m,
            row_m,
            level_m,
        } = self.berth;
        let FigureRange { new_m, kept_m } = self.figure_range;
        let lengths_m = [
            shoulders_m,
            turn_m,
            strangers_m,
            reach_m,
            alone_reach_m,
            between_parties_m,
            row_m,
            level_m,
            new_m,
            kept_m,
        ];
        if lengths_m.into_iter().all(is_a_length) {
            Ok(())
        } else {
            Err(ResidentRulesError::Room)
        }
    }

    fn check_the_stays(&self) -> Result<(), ResidentRulesError> {
        let Stays { stand_s, greet_s } = self.city_stays;
        let is_a_range = |[low, high]: [u16; 2]| 0 < low && low <= high;
        if is_a_range(stand_s) && is_a_range(greet_s) {
            Ok(())
        } else {
            Err(ResidentRulesError::Stays)
        }
    }

    fn check_the_giving_way(&self) -> Result<(), ResidentRulesError> {
        let GiveWayRules {
            most_m,
            neighbour_m,
            player_m,
            level_m,
            storey_m,
            looks_ahead_s,
            slant,
        } = self.gives_way;
        let values = [
            most_m,
            neighbour_m,
            player_m,
            level_m,
            storey_m,
            looks_ahead_s,
            slant,
        ];
        if values.into_iter().all(is_a_length) && neighbour_m <= most_m {
            Ok(())
        } else {
            Err(ResidentRulesError::GivesWay)
        }
    }

    fn check_the_figures(&self) -> Result<(), ResidentRulesError> {
        let mut files = BTreeSet::new();
        for figure in &self.figures {
            let file = || figure.file.clone();
            let sizes_m = [figure.height_m, figure.cycle_m, figure.reach_m];
            if !sizes_m.into_iter().all(is_a_length) {
                return Err(ResidentRulesError::Size { file: file() });
            }
            if !files.insert(&figure.file) {
                return Err(ResidentRulesError::TwiceListed { file: file() });
            }
        }
        match Kind::ALL
            .into_iter()
            .find(|&kind| self.of_kind(kind).count() < kind.needed())
        {
            Some(kind) => Err(ResidentRulesError::TooFew {
                kind,
                needed: kind.needed(),
            }),
            None => Ok(()),
        }
    }

    /// The indices in `figures` of one kind.
    fn of_kind(&self, kind: Kind) -> impl Iterator<Item = usize> {
        let figures = self.figures.iter().enumerate();
        figures.filter_map(move |(index, figure)| (figure.kind == kind).then_some(index))
    }

    /// The most dogs that can walk together, each a figure of its own.
    pub fn most_dogs_together(&self) -> usize {
        self.of_kind(Kind::Dog).count()
    }

    /// The figure of `kind` that `draw` picks, or the next one of its kind that nobody in `worn`
    /// wears. None once all of the kind are worn.
    pub fn figure_for(&self, kind: Kind, draw: u64, worn: &[usize]) -> Option<usize> {
        let of_kind: Vec<usize> = self.of_kind(kind).collect();
        let first = draw.checked_rem(of_kind.len() as u64)? as usize;
        of_kind
            .iter()
            .cycle()
            .skip(first)
            .take(of_kind.len())
            .copied()
            .find(|figure| !worn.contains(figure))
    }

    /// How many may show and how one phase's share takes over from the last one's.
    pub fn crowding(&self, ramp_ticks: u32) -> Crowding<'_> {
        Crowding {
            count: self.people,
            shares: &self.visible,
            ramp_ticks,
        }
    }
}

fn is_a_length(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

#[cfg(test)]
pub(in crate::home) mod walk_reach;

#[cfg(test)]
mod tests {
    use bevy::prelude::Vec3;
    use serde_json::Value;

    use super::{
        walk_reach::{Skeleton, walking_reach_m},
        *,
    };

    const PERSON_CLIPS: [(&str, f64); 15] = [
        ("Idle", 3.0),
        ("Walk", 1.0),
        ("Play", 2.5),
        ("WalkTalkL", 4.0),
        ("WalkListenL", 4.0),
        ("WalkTalkR", 4.0),
        ("WalkListenR", 4.0),
        ("GoL", 0.85),
        ("GoR", 0.85),
        ("StopL", 0.8),
        ("StopR", 0.8),
        ("TurnL90", 0.9),
        ("TurnR90", 0.9),
        ("TurnL180", 1.5),
        ("TurnR180", 1.5),
    ];

    /// A clip and a second of it.
    type Instant = (&'static str, f32);

    /// Where one clip gives over to another, so that both must stand alike.
    const SEAMS: [(Instant, Instant); 16] = [
        (("StopL", 0.0), ("Walk", 0.0)),
        (("StopR", 0.0), ("Walk", 0.5)),
        (("GoL", 0.85), ("Walk", 0.25)),
        (("GoR", 0.85), ("Walk", 0.75)),
        (("StopL", 0.8), ("Idle", 0.0)),
        (("StopR", 0.8), ("Idle", 0.0)),
        (("GoL", 0.0), ("Idle", 0.0)),
        (("GoR", 0.0), ("Idle", 0.0)),
        (("TurnL90", 0.0), ("Idle", 0.0)),
        (("TurnL90", 0.9), ("Idle", 0.0)),
        (("TurnR90", 0.0), ("Idle", 0.0)),
        (("TurnR90", 0.9), ("Idle", 0.0)),
        (("TurnL180", 0.0), ("Idle", 0.0)),
        (("TurnL180", 1.5), ("Idle", 0.0)),
        (("TurnR180", 0.0), ("Idle", 0.0)),
        (("TurnR180", 1.5), ("Idle", 0.0)),
    ];

    const TURN_ROUND: (&str, f64) = ("TurnRound", 1.5);
    /// The clips on a bench, each in every one of `FITS`.
    const BENCH_CLIPS: [(&str, f64); 7] = [
        ("SitDown", 2.2),
        ("Sit", 6.0),
        ("SitListenL", 6.0),
        ("SitListenR", 6.0),
        ("SitTalkL", 6.0),
        ("SitTalkR", 6.0),
        ("StandUp", 1.9),
    ];
    const FITS: [&str; 3] = ["160", "189", "230"];

    /// The JSON part of a shipped model.
    fn model(file: &str) -> Value {
        let path = format!(
            "{}/../../assets/models/residents/{file}.glb",
            env!("CARGO_MANIFEST_DIR")
        );
        let glb = std::fs::read(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
        let length = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        serde_json::from_slice(&glb[20..20 + length]).unwrap()
    }

    fn entries(value: &Value) -> &[Value] {
        value.as_array().unwrap()
    }

    fn accessor<'a>(model: &'a Value, index: &Value) -> &'a Value {
        &model["accessors"][usize::try_from(index.as_u64().unwrap()).unwrap()]
    }

    /// The range of a model's vertex positions, soles to top.
    fn model_height_m(model: &Value) -> f64 {
        let ends = entries(&model["meshes"])
            .iter()
            .flat_map(|mesh| entries(&mesh["primitives"]))
            .map(|primitive| accessor(model, &primitive["attributes"]["POSITION"]))
            .map(|positions| {
                [&positions["min"][1], &positions["max"][1]].map(|end| end.as_f64().unwrap())
            });
        let [low, high] = ends
            .reduce(|[low, high], [next_low, next_high]| [low.min(next_low), high.max(next_high)])
            .unwrap();
        high - low
    }

    fn clip_length_s(model: &Value, name: &str) -> Option<f64> {
        let clip = entries(&model["animations"])
            .iter()
            .find(|clip| clip["name"] == name)?;
        entries(&clip["samplers"])
            .iter()
            .map(|sampler| accessor(model, &sampler["input"])["max"][0].as_f64())
            .try_fold(0.0_f64, |longest, end| Some(longest.max(end?)))
    }

    #[test]
    fn sixty_people_walk_at_a_real_pace_as_twenty_adults_six_children_and_two_dogs() {
        let rules = ResidentRules::as_written();
        assert_eq!(rules.people, 60);
        assert!((rules.pace_m_s - 1.4).abs() < 1e-6);
        let files = |kind| -> Vec<&str> {
            rules
                .of_kind(kind)
                .map(|index| rules.figures[index].file.as_str())
                .collect()
        };
        assert_eq!(
            files(Kind::Woman),
            [
                "f01", "f02", "f03", "f04", "f05", "f06", "f07", "f08", "f09", "f10", "f11"
            ]
        );
        assert_eq!(
            files(Kind::Man),
            [
                "m01", "m02", "m03", "m04", "m05", "m06", "m07", "m08", "m09"
            ]
        );
        assert_eq!(
            files(Kind::Child),
            [
                "child01", "child02", "child03", "child04", "child05", "child06"
            ]
        );
        assert_eq!(files(Kind::Dog), ["dog01", "dog02"]);
    }

    #[test]
    fn every_figure_has_the_height_of_its_own_model() {
        for figure in ResidentRules::as_written().figures {
            let height_m = model_height_m(&model(&figure.file));
            assert!(
                (height_m - f64::from(figure.height_m)).abs() < 1e-3,
                "{}: listed {} m, the model has {height_m} m",
                figure.file,
                figure.height_m
            );
        }
    }

    /// How far to a side each dog's own model reaches at any key of its walk.
    const DOGS_WALK_WIDTH_M: [(&str, f32); 2] = [("dog01", 0.1858), ("dog02", 0.1808)];

    #[test]
    fn every_person_reaches_as_far_to_a_side_as_the_model_does_while_it_walks() {
        let figures = ResidentRules::as_written().figures;
        for figure in figures.iter().filter(|figure| figure.kind != Kind::Dog) {
            let reach_m = walking_reach_m(&figure.file);
            assert!(
                (reach_m - figure.reach_m).abs() < 1e-3,
                "{}: listed {} m, the model reaches {reach_m} m",
                figure.file,
                figure.reach_m
            );
        }
    }

    /// A dog's listed reach also gives the length of what stops the player, so it is wider than the
    /// dog. The model's own width is held to a number of its own.
    #[test]
    fn every_dog_walks_as_wide_as_measured_and_within_its_listed_reach() {
        let rules = ResidentRules::as_written();
        let listed: Vec<_> = rules
            .of_kind(Kind::Dog)
            .map(|index| &rules.figures[index])
            .collect();
        assert_eq!(listed.len(), DOGS_WALK_WIDTH_M.len());
        for (figure, (file, measured_m)) in listed.into_iter().zip(DOGS_WALK_WIDTH_M) {
            assert_eq!(figure.file, file);
            let width_m = walking_reach_m(file);
            assert!(
                (width_m - measured_m).abs() < 1e-3,
                "{file}: measured {measured_m} m, the model reaches {width_m} m"
            );
            assert!(
                width_m <= figure.reach_m,
                "{file}: the model reaches {width_m} m, past the listed {} m",
                figure.reach_m
            );
        }
    }

    /// Fails if a dog's paws slide: while one is down, the body goes on over it by as much as the walk
    /// is told to carry the dog.
    #[test]
    fn a_dogs_planted_paws_go_back_as_fast_as_its_walk_carries_it() {
        const DOWN_WITHIN_M: f32 = 0.0001;
        const SLIDES_M_A_CYCLE: f32 = 0.005;
        const FEWEST_STEPS_DOWN: usize = 4;
        let figures = ResidentRules::as_written().figures;
        for figure in figures.iter().filter(|figure| figure.kind == Kind::Dog) {
            let model = Skeleton::open(&figure.file);
            let keys_s = model.key_times_s("Walk");
            let lasts_s = keys_s[keys_s.len() - 1];
            let joints_m: Vec<Vec<Vec3>> = keys_s
                .iter()
                .map(|&at_s| model.joints_m(&model.locals("Walk", at_s)))
                .collect();
            for paw in ["Hind.LPaw", "Hind.RPaw", "Fore.LPaw", "Fore.RPaw"] {
                let joint = model.joint(paw);
                let way_m: Vec<Vec3> = joints_m.iter().map(|joints| joints[joint]).collect();
                let lowest_m = way_m.iter().map(|at| at.y).fold(f32::INFINITY, f32::min);
                let is_down = |at: Vec3| at.y - lowest_m < DOWN_WITHIN_M;
                let mut steps_down = 0;
                for (at, during_s) in way_m.windows(2).zip(keys_s.windows(2)) {
                    if !at.iter().copied().all(is_down) {
                        continue;
                    }
                    steps_down += 1;
                    let a_cycle_m = (at[0].z - at[1].z) / (during_s[1] - during_s[0]) * lasts_s;
                    assert!(
                        (a_cycle_m - figure.cycle_m).abs() < SLIDES_M_A_CYCLE,
                        "{} {paw} at {} s: {a_cycle_m} m a cycle, not {}",
                        figure.file,
                        during_s[0],
                        figure.cycle_m
                    );
                }
                assert!(steps_down >= FEWEST_STEPS_DOWN, "{} {paw}", figure.file);
            }
        }
    }

    #[test]
    fn every_model_holds_the_clips_it_plays_at_the_lengths_they_are_played_at() {
        for figure in ResidentRules::as_written().figures {
            let model = model(&figure.file);
            assert!(!entries(&model["skins"]).is_empty(), "{}", figure.file);
            let count = if figure.kind == Kind::Dog {
                3
            } else {
                PERSON_CLIPS.len()
            };
            for (name, length_s) in &PERSON_CLIPS[..count] {
                let found_s = clip_length_s(&model, name);
                assert!(
                    found_s.is_some_and(|found_s| (found_s - length_s).abs() < 1e-3),
                    "{} {name}: {found_s:?} s, not {length_s} s",
                    figure.file
                );
            }
        }
    }

    #[test]
    fn exactly_the_grown_figures_that_sit_hold_the_clips_for_a_bench() {
        let grown = |figure: &Figure| matches!(figure.kind, Kind::Woman | Kind::Man);
        let figures = ResidentRules::as_written().figures;
        for figure in figures.iter().filter(|figure| grown(figure)) {
            let model = model(&figure.file);
            let on_a_bench = FITS.iter().flat_map(|fit| {
                BENCH_CLIPS.map(|(name, length_s)| (format!("{name}.{fit}"), length_s))
            });
            let round = (TURN_ROUND.0.to_owned(), TURN_ROUND.1);
            for (name, length_s) in on_a_bench.chain([round]) {
                let found_s = clip_length_s(&model, &name);
                let is_as_played = if figure.sits_on_benches() {
                    found_s.is_some_and(|found_s| (found_s - length_s).abs() < 1e-3)
                } else {
                    found_s.is_none()
                };
                assert!(is_as_played, "{} {name}: {found_s:?} s", figure.file);
            }
        }
    }

    /// Fails if any joint of the figure in `file` is a millimetre apart between two instants.
    fn check_a_seam(file: &str, skeleton: &Skeleton, one: (&str, f32), other: (&str, f32)) {
        let [at_one, at_other] =
            [one, other].map(|(clip, at_s)| skeleton.joints_m(&skeleton.locals(clip, at_s)));
        for (joint, (here, there)) in at_one.iter().zip(&at_other).enumerate() {
            let apart_m = here.distance(*there);
            assert!(
                apart_m <= 1e-3,
                "{file}: joint {joint} is {apart_m} m apart between {one:?} and {other:?}"
            );
        }
    }

    #[test]
    fn at_every_seam_between_two_clips_no_joint_of_a_person_is_a_millimetre_apart() {
        let figures = ResidentRules::as_written().figures;
        for figure in figures.iter().filter(|figure| figure.kind != Kind::Dog) {
            let skeleton = Skeleton::open(&figure.file);
            for (one, other) in SEAMS {
                check_a_seam(&figure.file, &skeleton, one, other);
            }
        }
    }

    /// Whoever sits begins every clip in the pose the one before it ended in, so any may follow.
    #[test]
    fn on_a_bench_no_joint_is_a_millimetre_apart_from_one_clip_to_the_next() {
        let figures = ResidentRules::as_written().figures;
        for figure in figures.iter().filter(|figure| figure.sits_on_benches()) {
            let skeleton = Skeleton::open(&figure.file);
            let check = |one: (&str, f32), other: (&str, f32)| {
                check_a_seam(&figure.file, &skeleton, one, other);
            };
            let stands = ("Idle", 0.0);
            check((TURN_ROUND.0, 0.0), stands);
            check((TURN_ROUND.0, TURN_ROUND.1 as f32), stands);
            for fit in FITS {
                let seated = format!("Sit.{fit}");
                let seated = (seated.as_str(), 0.0);
                for (name, length_s) in BENCH_CLIPS {
                    let clip = format!("{name}.{fit}");
                    let begins = if name == "SitDown" { stands } else { seated };
                    let ends = if name == "StandUp" { stands } else { seated };
                    check((clip.as_str(), 0.0), begins);
                    check((clip.as_str(), length_s as f32), ends);
                }
            }
        }
    }

    #[test]
    fn a_figure_is_of_the_kind_asked_for_and_one_nobody_beside_wears() {
        let rules = ResidentRules::as_written();
        for kind in Kind::ALL {
            let mut worn = Vec::new();
            for draw in 0..rules.of_kind(kind).count() {
                let figure = rules.figure_for(kind, draw as u64 * 6, &worn).unwrap();
                assert_eq!(rules.figures[figure].kind, kind);
                assert!(!worn.contains(&figure));
                worn.push(figure);
            }
            assert_eq!(rules.figure_for(kind, 1, &worn), None, "{kind:?}");
        }
    }

    #[test]
    fn in_a_city_every_length_and_speed_follows_the_declared_number_and_shares_and_counts_do_not() {
        let scale = CityScale::shipped();
        let written = ResidentRules::as_written();
        let city = written.clone().in_city(scale);
        let follows = |of_city: f32, of_file: f32| (of_city - scale.metres(of_file)).abs() < 1e-4;
        assert!(follows(city.pace_m_s, written.pace_m_s));
        assert!(follows(
            city.heights.tallest_m(),
            written.heights.tallest_m()
        ));
        assert!(follows(city.berth.reach_m, written.berth.reach_m));
        assert!(follows(
            city.berth.alone_reach_m,
            written.berth.alone_reach_m
        ));
        assert!(follows(city.berth.level_m, written.berth.level_m));
        assert_eq!(city.city_stays.stand_s, written.city_stays.stand_s);
        assert!(follows(
            city.body_room.shoulders_m,
            written.body_room.shoulders_m
        ));
        assert!(follows(
            city.body_room.strangers_m,
            written.body_room.strangers_m
        ));
        assert!(follows(city.figure_range.new_m, written.figure_range.new_m));
        for (of_city, of_file) in city.figures.iter().zip(&written.figures) {
            assert!(follows(of_city.height_m, of_file.height_m));
            assert!(follows(of_city.cycle_m, of_file.cycle_m));
            assert!(follows(of_city.reach_m, of_file.reach_m));
        }
        assert_eq!(city.people, written.people);
        assert_eq!(city.metres(1.0), scale.metres(1.0));
        assert_eq!(written.metres(1.0), 1.0);
    }

    #[test]
    fn the_largest_person_alone_fits_a_small_place() {
        let rules = ResidentRules::as_written();
        for figure in &rules.figures {
            let height_m = match figure.kind {
                Kind::Woman | Kind::Man => rules.heights.tallest_m(),
                Kind::Child => figure.height_m,
                // A dog never walks alone.
                Kind::Dog => continue,
            };
            let reach_m = figure.reach_m * height_m / figure.height_m;
            assert!(
                reach_m <= rules.berth.alone_reach_m,
                "{} at {height_m} m reaches {reach_m} m",
                figure.file
            );
        }
    }

    #[test]
    fn a_taken_height_is_passed_over_to_the_nearest_free_step_within_the_spread() {
        let heights = ResidentRules::as_written().heights;
        let apart_m = heights.apart_m;
        let near = |found_m: f32, meant_m: f32| (found_m - meant_m).abs() < 1e-4;
        assert!(near(heights.clear_of(1.80, &[]), 1.80));
        assert!(near(heights.clear_of(1.80, &[1.81]), 1.80 - apart_m));
        let tallest_m = heights.tallest_m();
        let below_m = heights.clear_of(tallest_m, &[tallest_m]);
        assert!(near(below_m, tallest_m - apart_m), "{below_m}");
    }

    #[test]
    fn faulty_rules_are_refused_with_their_fault() {
        let refused = |from: &str, to: &str| {
            assert!(RESIDENTS_RON.contains(from), "{from}");
            ResidentRules::parse(&RESIDENTS_RON.replacen(from, to, 1))
                .expect_err(to)
                .to_string()
        };
        assert!(refused("people: 60", "people: 0").contains("people"));
        assert!(refused("pace_m_s: 1.4", "pace_m_s: 0.0").contains("pace_m_s"));
        assert!(refused("pace_height_m: 1.75", "pace_height_m: 0.0").contains("pace_height_m"));
        assert!(refused("work_pm: 900", "work_pm: 1001").contains("1001"));
        assert!(refused("share_pm: 760", "share_pm: 700").contains("heights"));
        assert!(refused("to_m: 2.30", "to_m: 1.90").contains("heights"));
        assert!(refused("apart_m: 0.03", "apart_m: 0.3").contains("heights"));
        assert!(refused("shoulders_m: 0.05", "shoulders_m: 0.0").contains("body_room"));
        assert!(refused("strangers_m: 0.1", "strangers_m: 0.0").contains("body_room"));
        assert!(refused("reach_m: 1.5", "reach_m: -1.0").contains("berth"));
        assert!(refused("level_m: 0.2", "level_m: 0.0").contains("berth"));
        assert!(refused("stand_s: (5, 20)", "stand_s: (20, 5)").contains("city_stays"));
        assert!(refused("slant: 0.35", "slant: 0.0").contains("gives_way"));
        assert!(refused("neighbour_m: 0.5", "neighbour_m: 1.0").contains("gives_way"));
        assert!(refused("visits_pm: 100", "visits_pm: 1000").contains("benches"));
        assert!(refused("seat_m: 0.60", "seat_m: 0.0").contains("benches"));
        assert!(refused("stands_m: 0.10", "stands_m: 0.30").contains("benches"));
        assert!(refused("pieces: (10, 30)", "pieces: (30, 10)").contains("benches"));
        assert!(refused("stands_waiting_s: 15.0", "stands_waiting_s: 0.0").contains("benches"));
        assert!(refused("cycle_m: 1.305", "cycle_m: 0.0").contains("f01"));
        assert!(refused("height_m: 1.6785", "height_m: -1.0").contains("f01"));
        assert!(refused("reach_m: 0.3002", "reach_m: 0.0").contains("f01"));
        assert!(refused("\"f02\"", "\"f01\"").contains("twice"));
        assert!(refused("people: 60,", "people: 60, scale: 4,").contains("scale"));
        let no_child = RESIDENTS_RON.replace("kind: Child", "kind: Man");
        let fault = ResidentRules::parse(&no_child).expect_err("no child");
        assert!(fault.to_string().contains("Child"), "{fault}");
        // As many women as the largest party has people dress it. One fewer do not.
        let spare = RESIDENTS_RON.matches("kind: Woman").count() - MAX_GROUP;
        let just_enough = RESIDENTS_RON.replacen("kind: Woman", "kind: Man", spare);
        assert!(ResidentRules::parse(&just_enough).is_ok());
        let too_few = RESIDENTS_RON.replacen("kind: Woman", "kind: Man", spare + 1);
        let fault = ResidentRules::parse(&too_few).expect_err("four women");
        assert!(fault.to_string().contains("Woman"), "{fault}");
    }
}

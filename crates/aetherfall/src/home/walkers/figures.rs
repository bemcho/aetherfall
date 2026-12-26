//! Who the residents are drawn as, how many there are and how fast they walk, from
//! `data/home/residents.ron`. It is the one source of these numbers: the city's table has walker
//! numbers of its own for its sealed layout, and no resident is drawn or walked by them.

use std::{collections::BTreeSet, fmt};

use bevy::prelude::Resource;
use serde::Deserialize;

use super::life::MAX_GROUP;
use crate::home::crowd::{Crowding, PhaseCounts};

const RESIDENTS_RON: &str = include_str!("../../../../../data/home/residents.ron");
const WHOLE_PM: u16 = 1_000;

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
}

#[derive(Resource, Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResidentRules {
    pub people: u16,
    pub pace_m_s: f32,
    /// The thousandths of the people who show in each phase.
    pub visible: PhaseCounts,
    pub figures: Vec<Figure>,
}

#[derive(Debug)]
pub enum ResidentRulesError {
    Syntax(ron::error::SpannedError),
    Nobody,
    Pace(f32),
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
            Self::Pace(pace_m_s) => write!(f, "pace_m_s must be more than 0, not {pace_m_s}"),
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
        rules.check_the_figures()?;
        Ok(rules)
    }

    /// The rules the game is built with. Their test reads them, so a fault never ships.
    pub fn shipped() -> Self {
        Self::parse(RESIDENTS_RON).unwrap_or_else(|error| panic!("residents.ron: {error}"))
    }

    fn check_the_crowd(&self) -> Result<(), ResidentRulesError> {
        if self.people == 0 {
            return Err(ResidentRulesError::Nobody);
        }
        if !is_a_length(self.pace_m_s) {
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
mod walk_reach;

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{walk_reach::walking_reach_m, *};

    const PERSON_CLIPS: [(&str, f64); 7] = [
        ("Idle", 3.0),
        ("Walk", 1.0),
        ("Play", 2.5),
        ("WalkTalkL", 4.0),
        ("WalkListenL", 4.0),
        ("WalkTalkR", 4.0),
        ("WalkListenR", 4.0),
    ];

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
    fn sixty_people_walk_at_a_real_pace_as_twelve_adults_a_child_and_two_dogs() {
        let rules = ResidentRules::shipped();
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
            ["f01", "f02", "f03", "f04", "f05", "f06"]
        );
        assert_eq!(files(Kind::Man), ["m01", "m02", "m03", "m04", "m05", "m06"]);
        assert_eq!(files(Kind::Child), ["child01"]);
        assert_eq!(files(Kind::Dog), ["dog01", "dog02"]);
    }

    #[test]
    fn every_figure_has_the_height_of_its_own_model() {
        for figure in ResidentRules::shipped().figures {
            let height_m = model_height_m(&model(&figure.file));
            assert!(
                (height_m - f64::from(figure.height_m)).abs() < 1e-3,
                "{}: listed {} m, the model has {height_m} m",
                figure.file,
                figure.height_m
            );
        }
    }

    #[test]
    fn every_figure_reaches_as_far_to_a_side_as_its_model_does_while_it_walks() {
        for figure in ResidentRules::shipped().figures {
            let reach_m = walking_reach_m(&figure.file);
            assert!(
                (reach_m - figure.reach_m).abs() < 1e-3,
                "{}: listed {} m, the model reaches {reach_m} m",
                figure.file,
                figure.reach_m
            );
        }
    }

    #[test]
    fn every_model_holds_the_clips_it_plays_at_the_lengths_they_are_played_at() {
        for figure in ResidentRules::shipped().figures {
            let model = model(&figure.file);
            assert!(!entries(&model["skins"]).is_empty(), "{}", figure.file);
            let count = if figure.kind == Kind::Dog { 3 } else { 7 };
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
    fn a_figure_is_of_the_kind_asked_for_and_one_nobody_beside_wears() {
        let rules = ResidentRules::shipped();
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
    fn faulty_rules_are_refused_with_their_fault() {
        let refused = |from: &str, to: &str| {
            assert!(RESIDENTS_RON.contains(from), "{from}");
            ResidentRules::parse(&RESIDENTS_RON.replacen(from, to, 1))
                .expect_err(to)
                .to_string()
        };
        assert!(refused("people: 60", "people: 0").contains("people"));
        assert!(refused("pace_m_s: 1.4", "pace_m_s: 0.0").contains("pace_m_s"));
        assert!(refused("work_pm: 900", "work_pm: 1001").contains("1001"));
        assert!(refused("cycle_m: 0.58", "cycle_m: 0.0").contains("f01"));
        assert!(refused("height_m: 1.6785", "height_m: -1.0").contains("f01"));
        assert!(refused("reach_m: 0.2786", "reach_m: 0.0").contains("f01"));
        assert!(refused("\"f02\"", "\"f01\"").contains("twice"));
        assert!(refused("\"child01\", kind: Child", "\"child01\", kind: Man").contains("Child"));
        assert!(refused("people: 60,", "people: 60, scale: 4,").contains("scale"));
        // One woman fewer still dresses a party of five. Two fewer do not.
        let two_fewer = RESIDENTS_RON.replacen("kind: Woman", "kind: Man", 2);
        let fault = ResidentRules::parse(&two_fewer).expect_err("four women");
        assert!(fault.to_string().contains("Woman"), "{fault}");
    }
}

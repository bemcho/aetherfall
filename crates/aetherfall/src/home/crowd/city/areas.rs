//! The areas of the city that people walk in, from `data/home/streets.ron`: the ways of each, how
//! many people it has and what stands beside its ways. `tools/find_city_ways.py` writes the file.
//! Whether the installed city carries an area is for `city.rs` to say.

use std::fmt;

use serde::Deserialize;

use super::{
    super::{Circle, off_path_m},
    Cell, HALF_WIDTH_M, Point, Run, Way,
    benches::Benches,
    map_point,
};

pub(super) const STREETS_RON: &str = include_str!("../../../../../../data/home/streets.ron");
/// How far from the ways of their area people may stand, beside a way or past its end. Areas are
/// never compared with each other, so between two of them there is room for the people of both.
pub(super) const REACHES_M: f32 = 15.0;
/// The narrowest a way may be to each side of its middle: room for the largest resident, who walks
/// there in single file.
const NARROWEST_HALF_WIDTH: u8 = 2;

/// A way that is narrower than the others of its area.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct NarrowRun {
    pub run: Run,
    pub half_width: u8,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AreaPlan {
    /// As the log calls it.
    pub name: String,
    pub people: u16,
    /// From the middle of its ways to their sides, in city units, where that is under the full
    /// width. Parties walk a narrow way in single file, one party at a time.
    #[serde(default = "full_half_width")]
    pub half_width: u8,
    /// An area listed before this one, whose ways these people walk. They have none of their own,
    /// and keep the numbers that their place in the list gives them.
    #[serde(default)]
    pub lives_with: Option<String>,
    #[serde(default)]
    pub runs: Vec<Run>,
    /// Ways with less room than the others. A party walks these alone in single file.
    #[serde(default)]
    pub narrow_runs: Vec<NarrowRun>,
    /// What stands so near to the ways that somebody who waits could touch it.
    #[serde(default)]
    pub in_the_way: Vec<Circle>,
}

fn full_half_width() -> u8 {
    HALF_WIDTH_M as u8
}

impl AreaPlan {
    pub fn half_width_m(&self) -> f32 {
        f32::from(self.half_width)
    }

    /// All its ways, the narrow ones last.
    pub fn ways(&self) -> impl Iterator<Item = Way> + '_ {
        let full = self.runs.iter().map(|&run| (run, self.half_width));
        let narrow = self.narrow_runs.iter();
        full.chain(narrow.map(|narrow| (narrow.run, narrow.half_width)))
            .map(|(run, half_width)| Way {
                run,
                half_width_m: f32::from(half_width),
            })
    }

    /// Whether it is the area called `host`, with ways for others too.
    fn takes_in(&self, host: &str) -> bool {
        self.name == host && self.lives_with.is_none()
    }

    /// How far `at` is from the nearest of its ways.
    fn off_ways_m(&self, at: Point) -> f32 {
        self.ways()
            .map(|way| off_way_m(way, at))
            .fold(f32::INFINITY, f32::min)
    }

    /// Whether one of its ways, `side_m` wide to each side, touches the strip along `run`.
    pub fn comes_within(&self, side_m: f32, run: Run) -> bool {
        self.ways().any(|own| gap_m(own.run, run) < side_m)
    }

    /// What is wrong with it by itself.
    fn fault(&self) -> Option<AreaFault> {
        let is_straight = |[from, to]: Run| (from[0] == to[0]) != (from[1] == to[1]);
        let blocks = |circle: &&Circle| {
            let is_a_circle = circle.radius_m.is_finite() && circle.radius_m > 0.0;
            let is_in = |way: Way| off_way_m(way, circle.at) < way.half_width_m + circle.radius_m;
            !is_a_circle || self.ways().any(is_in)
        };
        let is_narrow = |width: u8| (NARROWEST_HALF_WIDTH..self.half_width).contains(&width);
        let mut narrow_widths = self.narrow_runs.iter().map(|narrow| narrow.half_width);
        if self.people == 0 {
            Some(AreaFault::NoPeople)
        } else if !(NARROWEST_HALF_WIDTH..=full_half_width()).contains(&self.half_width) {
            Some(AreaFault::HalfWidth(self.half_width))
        } else if self.lives_with.is_some() {
            let has_ways = self.ways().next().is_some();
            has_ways.then_some(AreaFault::WaysOfItsOwn)
        } else if self.runs.is_empty() {
            Some(AreaFault::NoWays)
        } else if let Some(width) = narrow_widths.find(|&width| !is_narrow(width)) {
            Some(AreaFault::NarrowHalfWidth(width))
        } else if let Some(way) = self.ways().find(|way| !is_straight(way.run)) {
            Some(AreaFault::NotStraight(way.run))
        } else {
            let circle = self.in_the_way.iter().find(blocks)?;
            Some(AreaFault::BlocksAWay(*circle))
        }
    }
}

fn off_way_m(way: Way, at: Point) -> f32 {
    off_path_m(&way.run.map(map_point), at)
}

/// The room between two runs, each straight east or south.
fn gap_m(one: Run, other: Run) -> f32 {
    let [across, along] = [0, 1].map(|axis| {
        let ends = |run: Run| {
            let [from, to] = run.map(|cell: Cell| cell[axis]);
            [from.min(to), from.max(to)]
        };
        let ([low, high], [other_low, other_high]) = (ends(one), ends(other));
        (other_low - high).max(low - other_high).max(0) as f32
    });
    across.hypot(along)
}

/// What is wrong with one area of the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum AreaFault {
    NoPeople,
    NoWays,
    /// It lives with another area and has ways all the same.
    WaysOfItsOwn,
    HalfWidth(u8),
    /// A narrow way is not narrower than the others, or too narrow for anybody.
    NarrowHalfWidth(u8),
    NotStraight(Run),
    BlocksAWay(Circle),
}

impl fmt::Display for AreaFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPeople => write!(f, "has no people"),
            Self::NoWays => write!(f, "has no ways"),
            Self::WaysOfItsOwn => write!(f, "lives with another area and has ways of its own"),
            Self::HalfWidth(width) => write!(
                f,
                "has ways {width} to a side, not {NARROWEST_HALF_WIDTH} to {}",
                full_half_width()
            ),
            Self::NarrowHalfWidth(width) => write!(
                f,
                "has a narrow way {width} to a side, not {NARROWEST_HALF_WIDTH} or more and less \
                 than its others"
            ),
            Self::NotStraight([from, to]) => write!(
                f,
                "has a way from {from:?} to {to:?}, which leads neither east nor south"
            ),
            Self::BlocksAWay(Circle { at, radius_m }) => write!(
                f,
                "has a thing of radius {radius_m} at {at:?}, which is none or stands in a way"
            ),
        }
    }
}

#[derive(Debug)]
pub(super) enum AreasError {
    Syntax(ron::error::SpannedError),
    NoAreas,
    /// The area with this index has no name.
    NoName(usize),
    NameTwice(String),
    Area(String, AreaFault),
    /// No area with ways of the second name stands before the first.
    NobodyToLiveWith([String; 2]),
    /// People of these two could walk into each other.
    TooNear([String; 2]),
}

impl fmt::Display for AreasError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Syntax(error) => write!(f, "{error}"),
            Self::NoAreas => write!(f, "there is no area"),
            Self::NoName(index) => write!(f, "area {index} has no name"),
            Self::NameTwice(name) => write!(f, "two areas are called {name}"),
            Self::Area(name, fault) => write!(f, "{name} {fault}"),
            Self::NobodyToLiveWith([name, host]) => write!(
                f,
                "{name} lives with {host}, and no area of that name with ways stands before it"
            ),
            Self::TooNear([one, other]) => write!(
                f,
                "{one} and {other} are nearer to each other than {} m",
                REACHES_M * 2.0
            ),
        }
    }
}

impl std::error::Error for AreasError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StreetsFile {
    areas: Vec<AreaPlan>,
}

/// The areas that `text` lists, in its order.
pub(super) fn parse(text: &str) -> Result<Vec<AreaPlan>, AreasError> {
    let StreetsFile { areas } = ron::from_str(text).map_err(AreasError::Syntax)?;
    if areas.is_empty() {
        return Err(AreasError::NoAreas);
    }
    for (index, area) in areas.iter().enumerate() {
        if area.name.trim().is_empty() {
            return Err(AreasError::NoName(index));
        }
        if let Some(fault) = area.fault() {
            return Err(AreasError::Area(area.name.clone(), fault));
        }
        if let Some(host) = &area.lives_with
            && areas[..index].iter().all(|before| !before.takes_in(host))
        {
            let names = [&area.name, host].map(String::clone);
            return Err(AreasError::NobodyToLiveWith(names));
        }
        for before in &areas[..index] {
            if before.name == area.name {
                return Err(AreasError::NameTwice(area.name.clone()));
            }
            let is_near = |way: Way| before.comes_within(REACHES_M * 2.0, way.run);
            if area.ways().any(is_near) {
                let names = [before, area].map(|area| area.name.clone());
                return Err(AreasError::TooNear(names));
            }
        }
    }
    Ok(areas)
}

/// The areas the game is built with. Their test reads them, so a fault never ships.
pub(super) fn shipped() -> Vec<AreaPlan> {
    parse(STREETS_RON).unwrap_or_else(|error| panic!("streets.ron: {error}"))
}

/// Those of `benches` that are nearer to the area numbered `index` than to any other of `areas`.
pub(super) fn benches_of(index: usize, areas: &[AreaPlan], benches: &Benches) -> Benches {
    let nearest = |at: Point| {
        let distances = areas.iter().map(|area| area.off_ways_m(at)).enumerate();
        distances
            .min_by(|(_, one), (_, other)| one.total_cmp(other))
            .map(|(nearest, _)| nearest)
    };
    let mut own = benches.clone();
    own.all.retain(|bench| nearest(bench.at) == Some(index));
    own
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::walkers::figures::ResidentRules;

    const MEADOW: &str = r#"(name: "meadow", people: 4, runs: [((0, 0), (40, 0))])"#;

    /// Why a file of these areas is refused.
    fn refusal(areas: &[&str]) -> AreasError {
        parse(&format!("(areas: [{}])", areas.join(", "))).expect_err("a refused file")
    }

    fn fault(area: &str) -> AreaFault {
        match refusal(&[area]) {
            AreasError::Area(name, fault) => {
                assert_eq!(name, "meadow");
                fault
            }
            other => panic!("{other}"),
        }
    }

    #[test]
    fn the_shipped_areas_are_these_with_their_people_and_widths() {
        let areas: Vec<(String, u16, u8)> = shipped()
            .into_iter()
            .map(|area| (area.name, area.people, area.half_width))
            .collect();
        let expected = [
            ("the square", 60, 5),
            ("the north-west field", 30, 5),
            ("the west field", 15, 5),
            ("the north-east terrace", 6, 5),
            ("the court before the Cradle", 3, 5),
            ("the south-west water side", 7, 5),
            ("the north-west corner", 4, 3),
            ("the north walk east", 2, 2),
            ("the north walk west", 2, 2),
            ("the lane west of the Compass Vault", 2, 2),
            ("the far south-east lane", 2, 2),
            // They live with the terrace.
            ("the north-east yard", 2, 5),
            ("the north-west passage", 1, 2),
            ("the far west yard", 2, 2),
            // They live with the field, and its link has the lane's width.
            ("the lane below the north-west field", 1, 5),
            ("the walk east of the Compass Vault", 1, 2),
            ("the west approach to the square", 1, 2),
        ];
        assert_eq!(
            areas,
            expected.map(|(name, people, width)| (name.to_owned(), people, width))
        );
        // The people who show are counted out of those `residents.ron` has, which are the square's.
        assert_eq!(areas[0].1, ResidentRules::shipped().people);
    }

    #[test]
    fn people_may_live_with_an_area_that_stands_before_theirs() {
        let with = |host: &str| {
            format!(r#"(name: "guests of {host}", people: 1, lives_with: Some("{host}"))"#)
        };
        let guests = with("meadow");
        let areas = parse(&format!("(areas: [{MEADOW}, {guests}])")).expect("guests");
        assert_eq!(areas[1].lives_with.as_deref(), Some("meadow"));
        assert_eq!(areas[1].ways().count(), 0);
        for refused in [
            vec![guests.as_str(), MEADOW],
            vec![MEADOW, &with("pasture")],
            vec![MEADOW, &guests, &with("guests of meadow")],
        ] {
            assert!(matches!(refusal(&refused), AreasError::NobodyToLiveWith(_)));
        }
        let with_ways = MEADOW.replace("runs:", r#"lives_with: Some("pasture"), runs:"#);
        assert_eq!(fault(&with_ways), AreaFault::WaysOfItsOwn);
    }

    #[test]
    fn an_area_is_of_full_width_unless_it_says_how_narrow_it_is() {
        let narrow = |width: u8| MEADOW.replace("runs:", &format!("half_width: {width}, runs:"));
        let widths = |area: &str| parse(&format!("(areas: [{area}])")).unwrap()[0].half_width;
        assert_eq!(widths(MEADOW), 5);
        assert_eq!(widths(&narrow(2)), 2);
        for width in [1, 6] {
            assert_eq!(fault(&narrow(width)), AreaFault::HalfWidth(width));
        }
    }

    /// The meadow with a way of `half_width` that leads south from its middle.
    fn meadow_with_a_narrow_way(half_width: u8) -> String {
        let narrow = format!("(run: ((20, 0), (20, 40)), half_width: {half_width})");
        MEADOW.replace("])", &format!("], narrow_runs: [{narrow}])"))
    }

    #[test]
    fn one_way_of_an_area_may_be_narrower_than_the_others() {
        assert!(parse(&format!("(areas: [{}])", meadow_with_a_narrow_way(3))).is_ok());
        for width in [1, 5, 6] {
            let area = meadow_with_a_narrow_way(width);
            assert_eq!(fault(&area), AreaFault::NarrowHalfWidth(width));
        }
    }

    #[test]
    fn a_narrow_way_counts_like_the_others_for_what_stands_near_it() {
        let with = |things: &str| meadow_with_a_narrow_way(3).replace("])", things);
        let beside = with("], in_the_way: [(24.5, 30.0, 1.5)])");
        assert!(parse(&format!("(areas: [{beside}])")).is_ok());
        let inside = with("], in_the_way: [(24.0, 30.0, 1.5)])");
        assert!(matches!(fault(&inside), AreaFault::BlocksAWay(_)));
        let near = MEADOW
            .replace("meadow", "pasture")
            .replace("(0, 0), (40, 0)", "(0, 60), (40, 60)");
        assert!(matches!(
            refusal(&[&meadow_with_a_narrow_way(3), &near]),
            AreasError::TooNear(_)
        ));
        let slanting = meadow_with_a_narrow_way(3).replace("(20, 40)", "(24, 40)");
        assert!(matches!(fault(&slanting), AreaFault::NotStraight(_)));
    }

    #[test]
    fn a_thing_may_stand_nearer_to_a_narrow_way() {
        let area = MEADOW.replace("])", "], half_width: 2, in_the_way: [(20.0, 4.5, 2.5)])");
        assert!(parse(&format!("(areas: [{area}])")).is_ok());
        let full = area.replace("half_width: 2", "half_width: 5");
        assert!(matches!(fault(&full), AreaFault::BlocksAWay(_)));
    }

    #[test]
    fn the_widest_resident_can_walk_off_centre_on_every_shipped_way() {
        let reach = ResidentRules::shipped().berth.alone_reach_m;
        for area in shipped() {
            for (way, circle) in area
                .ways()
                .flat_map(|way| area.in_the_way.iter().map(move |circle| (way, circle)))
            {
                let clearance_m = way.half_width_m * 0.5 + reach;
                assert!(
                    off_way_m(way, circle.at) >= clearance_m + circle.radius_m,
                    "{} has too little room by {circle:?}",
                    area.name
                );
            }
        }
    }

    #[test]
    fn nobody_can_stand_farther_from_a_way_than_the_areas_allow_for() {
        let room = ResidentRules::shipped().berth;
        assert!(HALF_WIDTH_M.max(room.reach_m) + room.reach_m * 2.0 <= REACHES_M);
        assert!(room.row_m + room.reach_m <= REACHES_M);
    }

    #[test]
    fn people_set_out_for_the_benches_of_the_square_alone_and_wait_on_those_elsewhere() {
        let (areas, benches) = (shipped(), Benches::shipped());
        assert_eq!(benches_of(0, &areas, &benches).all, Benches::to_visit().all);
        for index in 1..areas.len() {
            let own = benches_of(index, &areas, &benches).all;
            assert!(own.iter().all(|bench| bench.to_wait_on), "{own:?}");
        }
    }

    #[test]
    fn a_file_that_is_no_list_of_areas_is_refused() {
        for text in ["", "(areas: 1)", "(areas: [], more: 1)"] {
            assert!(matches!(parse(text), Err(AreasError::Syntax(_))), "{text}");
        }
        let with_a_typo = MEADOW.replace("people", "peple");
        assert!(matches!(refusal(&[&with_a_typo]), AreasError::Syntax(_)));
        assert!(matches!(refusal(&[]), AreasError::NoAreas));
    }

    #[test]
    fn an_area_needs_a_name_of_its_own() {
        let nameless = MEADOW.replace("meadow", " ");
        assert!(matches!(refusal(&[&nameless]), AreasError::NoName(0)));
        let far = MEADOW.replace("0)", "90)");
        let twice = refusal(&[MEADOW, &far]);
        assert!(matches!(&twice, AreasError::NameTwice(name) if name == "meadow"));
    }

    #[test]
    fn an_area_needs_people_and_straight_ways() {
        let nobody = MEADOW.replace("people: 4", "people: 0");
        assert_eq!(fault(&nobody), AreaFault::NoPeople);
        let no_ways = MEADOW.replace("((0, 0), (40, 0))", "");
        assert_eq!(fault(&no_ways), AreaFault::NoWays);
        for (east, south) in [(40, 3), (0, 0)] {
            let run = MEADOW.replace("(40, 0)", &format!("({east}, {south})"));
            assert_eq!(fault(&run), AreaFault::NotStraight([[0, 0], [east, south]]));
        }
    }

    #[test]
    fn a_thing_beside_a_way_is_read_and_one_in_it_is_refused() {
        let with = |thing: &str| MEADOW.replace("])", &format!("], in_the_way: [{thing}])"));
        let areas = parse(&format!("(areas: [{}])", with("(20.0, 7.5, 2.5)"))).unwrap();
        let beside = Circle {
            at: [20.0, 7.5],
            radius_m: 2.5,
        };
        assert_eq!(areas[0].in_the_way, [beside]);
        for thing in ["(20.0, 7.4, 2.5)", "(20.0, 30.0, 0.0)"] {
            let fault = fault(&with(thing));
            assert!(
                matches!(fault, AreaFault::BlocksAWay(_)),
                "{thing}: {fault}"
            );
        }
    }

    #[test]
    fn areas_whose_people_could_meet_are_refused() {
        let beside = |south: i32| {
            MEADOW
                .replace("meadow", "pasture")
                .replace("(0, 0), (40, 0)", &format!("(0, {south}), (40, {south})"))
        };
        assert!(parse(&format!("(areas: [{MEADOW}, {}])", beside(30))).is_ok());
        let near = refusal(&[MEADOW, &beside(29)]);
        assert!(
            matches!(&near, AreasError::TooNear([one, other]) if one == "meadow" && other == "pasture"),
            "{near}"
        );
    }
}

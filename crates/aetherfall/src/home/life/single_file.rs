//! A party on a way that is narrower than the others of its area. It goes there one behind the
//! other and in its own rows on every way before and after it. The change of rows takes place on
//! the wide way: who has no place in front falls back beside their companion before all of them step
//! to the middle, and after the narrow way they step apart first and then the front waits for those
//! behind. Nobody ever walks faster for it: where one of them has a longer way than the clock counts,
//! across to the middle or round the outer side of a corner, all take the longer time.

use std::iter;

use super::{Planner, Rows, Slot, track::Track, turned_round};
use crate::home::crowd::{Point, Route};

/// Over how many times the way they fall back they do it: at three quarters of their pace.
const FALLS_BACK_OVER: f32 = 3.0;
/// How much of the way between a place and the lane a party goes straight ahead that is in single
/// file on the lane. Those who stand side by side have no room between them for the first step of
/// one across the other.
const STRAIGHT_SHARE: f32 = 1.0 / 3.0;

/// A place on somebody's way: how far along the route it counts for on their party's clock, how far
/// along it lies, and how far to the right.
#[derive(Clone, Copy, Debug)]
pub(super) struct Passage {
    pub along_m: f32,
    pub lies_m: f32,
    pub right_m: f32,
}

/// Somebody's way over the lanes of a trip, from where they turn onto the first to where they turn
/// off the last.
#[derive(Debug)]
pub(super) struct Course {
    pub passages: Vec<Passage>,
    /// How far along the route their first place and their last one count for.
    pub seats_along_m: [f32; 2],
    /// How far they go straight ahead out of their first place and into their last one.
    pub straight_m: [f32; 2],
    /// From which of the passages to which they are out of their row.
    out_of_row: Vec<[usize; 2]>,
}

impl Course {
    /// How far along the route their first place, each passage and their last place count for.
    fn clocks_m(&self) -> impl Iterator<Item = f32> + '_ {
        let [first_m, last_m] = self.seats_along_m;
        let passages = self.passages.iter().map(|passage| passage.along_m);
        iter::once(first_m).chain(passages).chain([last_m])
    }

    /// Lets the clock go on by `more_m` longer on each piece between two of `clocks_m`.
    fn take_longer(&mut self, more_m: &[f32]) {
        let [_, last_m] = &mut self.seats_along_m;
        let passages = self.passages.iter_mut().map(|passage| &mut passage.along_m);
        let mut later_m = 0.0;
        for (along_m, more_m) in passages.chain([last_m]).zip(more_m) {
            later_m += more_m;
            *along_m += later_m;
        }
    }
}

#[derive(Debug)]
pub(super) struct SingleFile {
    /// Everybody's place behind one another.
    slots: Vec<Slot>,
    pub courses: Vec<Course>,
}

impl Planner<'_> {
    /// How a party in `rows` goes over the narrow ways of trip `number` from its first `seats` to its
    /// last ones. None where `route` leads over ways of the full width only.
    pub(super) fn single_file(
        &self,
        number: u64,
        rows: &Rows,
        route: &Route,
        seats: &[Vec<Point>; 2],
    ) -> Option<SingleFile> {
        let streets = &self.town.streets;
        if !streets.has_narrow_lanes() {
            return None;
        }
        let widths_m: Vec<f32> = route
            .legs()
            .map(|leg| streets.half_width_between_m(leg))
            .collect();
        // Those at both ends lead beside a lane, or on from its end.
        let over_the_lanes = &widths_m[1..widths_m.len() - 1];
        let narrowest_m = over_the_lanes.iter().copied().fold(f32::INFINITY, f32::min);
        if narrowest_m >= streets.half_width_m {
            return None;
        }
        let room_m = self.town.spacing.lag_m + self.town.spacing.turn_m;
        let mut file = self.slots(self.band.draw, narrowest_m, 1, room_m);
        if !number.is_multiple_of(2) {
            file = turned_round(file, narrowest_m);
        }
        let is_narrow: Vec<bool> = widths_m
            .iter()
            .map(|&width_m| width_m < streets.half_width_m)
            .collect();
        let slides_m = streets.half_width_m;
        let mut file = SingleFile::over(route, &is_narrow, &rows.walking, file, slides_m);
        file.keep_to_the_pace(route, seats);
        Some(file)
    }
}

impl SingleFile {
    /// `is_narrow` says it of each leg of `route`. `slides_m` is how far they go as they step to
    /// the middle or apart.
    pub fn over(
        route: &Route,
        is_narrow: &[bool],
        rows: &[Slot],
        file: Vec<Slot>,
        slides_m: f32,
    ) -> Self {
        let falls_back_m = falls_back_m(rows, &file);
        let most_m = falls_back_m.iter().copied().fold(0.0, f32::max);
        let change = Change {
            most_m,
            falls_m: most_m * FALLS_BACK_OVER,
            slides_m,
        };
        let legs_m: Vec<[f32; 2]> = route.legs_m().collect();
        // The first leg and the last one lead out of a place and into one.
        let lanes = 1..legs_m.len() - 1;
        let lanes_m = &legs_m[lanes.clone()];
        let in_file = in_file(lanes_m, &is_narrow[lanes], change.length_m());
        let starts_and_ends_in_file = [in_file[0], in_file[in_file.len() - 1]];
        let straight_m = straight_m(route.end_legs_m(), starts_and_ends_in_file);
        let courses = (0..rows.len())
            .map(|seat| {
                let own = OwnChange {
                    change,
                    falls_back_m: falls_back_m[seat],
                    rights_m: [rows[seat].right_m, file[seat].right_m],
                };
                own.course(lanes_m, &in_file, route.length_m(), straight_m)
            })
            .collect();
        Self {
            slots: file,
            courses,
        }
    }

    /// Gives the party on each piece of its way the time of whoever has the farthest to walk there.
    fn keep_to_the_pace(&mut self, route: &Route, seats: &[Vec<Point>; 2]) {
        let mut more_m = Vec::new();
        for (track, course) in self.tracks(route, seats).iter().zip(&self.courses) {
            let clocks_m: Vec<f32> = course.clocks_m().collect();
            more_m.resize(clocks_m.len() - 1, 0.0_f32);
            for (more_m, piece) in more_m.iter_mut().zip(clocks_m.windows(2)) {
                let walks_m = track.walked_at(piece[1]) - track.walked_at(piece[0]);
                *more_m = more_m.max(walks_m - (piece[1] - piece[0]));
            }
        }
        for course in &mut self.courses {
            course.take_longer(&more_m);
        }
    }

    /// Each companion's way over `route`, from its first seat to its last.
    pub fn tracks(&self, route: &Route, seats: &[Vec<Point>; 2]) -> Vec<Track> {
        let courses = self.courses.iter().enumerate();
        courses
            .map(|(seat, course)| {
                Track::on_a_course(route, course, [seats[0][seat], seats[1][seat]])
            })
            .collect()
    }

    /// The place behind one another of the companion in `seat`, if they are out of their row
    /// `along_m` along the route.
    pub fn slot_at(&self, seat: usize, along_m: f32) -> Option<&Slot> {
        let course = &self.courses[seat];
        let mut out_of_row = course.out_of_row.iter();
        out_of_row
            .any(|ends| {
                let [from_m, to_m] = ends.map(|passage| course.passages[passage].along_m);
                (from_m..to_m).contains(&along_m)
            })
            .then(|| &self.slots[seat])
    }
}

/// How far each falls back from their row to their place in the file, next to whoever falls back
/// the least.
fn falls_back_m(rows: &[Slot], file: &[Slot]) -> Vec<f32> {
    let falls = || {
        rows.iter()
            .zip(file)
            .map(|(row, own)| own.back_m - row.back_m)
    };
    let least_m = falls().fold(f32::INFINITY, f32::min);
    falls().map(|back_m| back_m - least_m).collect()
}

/// On which of the lanes `lanes_m` a party goes in single file: on the narrow ones, and on those
/// between them and beside them that are too short to change rows on.
fn in_file(lanes_m: &[[f32; 2]], is_narrow: &[bool], change_m: f32) -> Vec<bool> {
    let mut in_file = is_narrow.to_vec();
    let is_too_short = |lane: usize, in_file: &[bool]| {
        let before = lane.checked_sub(1).is_some_and(|before| in_file[before]);
        let after = in_file.get(lane + 1).is_some_and(|&after| after);
        let changes = u8::from(before) + u8::from(after);
        let [from_m, to_m] = lanes_m[lane];
        !in_file[lane] && to_m - from_m < f32::from(changes) * change_m
    };
    while let Some(lane) = (0..in_file.len()).find(|&lane| is_too_short(lane, &in_file)) {
        in_file[lane] = true;
    }
    in_file
}

/// How far a party goes straight ahead on the way out of its first place and on the way into its
/// last one, which are `ways_m` long.
fn straight_m(ways_m: [f32; 2], are_in_file: [bool; 2]) -> [f32; 2] {
    [0, 1].map(|end| {
        if are_in_file[end] {
            ways_m[end] * STRAIGHT_SHARE
        } else {
            0.0
        }
    })
}

/// How a party changes between its rows and its file.
#[derive(Clone, Copy)]
struct Change {
    /// The most anybody falls back.
    most_m: f32,
    /// The stretch they fall back on, and the one they step aside on.
    falls_m: f32,
    slides_m: f32,
}

impl Change {
    fn length_m(self) -> f32 {
        self.falls_m + self.slides_m
    }
}

/// The part of one companion in a change.
struct OwnChange {
    change: Change,
    falls_back_m: f32,
    /// How far to the right of the middle they walk in their row and in the file.
    rights_m: [f32; 2],
}

impl OwnChange {
    fn course(
        &self,
        lanes_m: &[[f32; 2]],
        in_file: &[bool],
        length_m: f32,
        straight_m: [f32; 2],
    ) -> Course {
        let last = lanes_m.len() - 1;
        let mut way = LaidWay::of(self);
        if in_file[0] {
            way.starts_in_file();
        }
        for (lane, &[from_m, to_m]) in lanes_m.iter().enumerate() {
            let was_in_file = lane > 0 && in_file[lane - 1];
            if in_file[lane] {
                way.stays_in_file(from_m);
                continue;
            }
            if was_in_file {
                way.comes_out_of_file(from_m);
            } else {
                way.stays_in_rows(from_m);
            }
            if lane < last && in_file[lane + 1] {
                way.goes_into_file(to_m);
            }
        }
        let turns_off_m = lanes_m[last][1];
        if in_file[last] {
            way.turns_off_in_file(turns_off_m);
        } else {
            way.stays_in_rows(turns_off_m);
        }
        way.into_course(length_m, straight_m)
    }
}

/// Somebody's way over the lanes, laid lane by lane.
struct LaidWay<'a> {
    own: &'a OwnChange,
    passages: Vec<Passage>,
    /// By how much the party's clock has gone on while its front waited.
    waited_m: f32,
    /// From which passage on they are out of their row, while they are.
    left_row: Option<usize>,
    out_of_row: Vec<[usize; 2]>,
    /// How far they are behind their row in their first place and in their last one.
    behind_m: [f32; 2],
}

impl<'a> LaidWay<'a> {
    fn of(own: &'a OwnChange) -> Self {
        Self {
            own,
            passages: Vec::new(),
            waited_m: 0.0,
            left_row: None,
            out_of_row: Vec::new(),
            behind_m: [0.0; 2],
        }
    }

    fn into_course(self, length_m: f32, straight_m: [f32; 2]) -> Course {
        let [first_m, last_m] = self.behind_m;
        Course {
            seats_along_m: [first_m, length_m + self.waited_m + last_m],
            passages: self.passages,
            straight_m,
            out_of_row: self.out_of_row,
        }
    }

    /// Out of the first place and onto the first lane.
    fn starts_in_file(&mut self) {
        self.behind_m[0] = self.own.falls_back_m;
        self.leaves_the_row();
    }

    fn leaves_the_row(&mut self) {
        self.left_row = Some(self.passages.len());
    }

    /// At the passage laid last.
    fn is_back_in_the_row(&mut self) {
        if let Some(left) = self.left_row.take() {
            self.out_of_row.push([left, self.passages.len() - 1]);
        }
    }

    /// Leads the way through the point `lies_m` along the route, `later_m` behind the party's clock.
    fn pass(&mut self, later_m: f32, lies_m: f32, right_m: f32) {
        self.passages.push(Passage {
            along_m: lies_m + later_m,
            lies_m,
            right_m,
        });
    }

    fn pass_in_file(&mut self, lies_m: f32) {
        let [_, file_right_m] = self.own.rights_m;
        self.pass(self.waited_m + self.own.falls_back_m, lies_m, file_right_m);
    }

    fn stays_in_file(&mut self, from_m: f32) {
        self.pass_in_file(from_m);
    }

    fn stays_in_rows(&mut self, from_m: f32) {
        let [row_right_m, _] = self.own.rights_m;
        self.pass(self.waited_m, from_m, row_right_m);
    }

    /// All step apart, then the front waits until those behind are level.
    fn comes_out_of_file(&mut self, from_m: f32) {
        let OwnChange {
            change,
            falls_back_m,
            rights_m: [row_right_m, _],
        } = *self.own;
        self.pass_in_file(from_m);
        let apart_m = from_m + change.slides_m;
        self.pass(self.waited_m + falls_back_m, apart_m, row_right_m);
        self.waited_m += change.most_m;
        if change.falls_m > 0.0 {
            self.pass(self.waited_m, apart_m + change.falls_m, row_right_m);
        }
        self.is_back_in_the_row();
    }

    /// Who has no place in front falls back, then all step to the middle, where the lane ends.
    fn goes_into_file(&mut self, to_m: f32) {
        let OwnChange {
            change,
            falls_back_m,
            rights_m: [row_right_m, _],
        } = *self.own;
        let steps_in_m = to_m - change.slides_m;
        let falls_from_m = steps_in_m - change.falls_m;
        self.leaves_the_row();
        if change.falls_m > 0.0 {
            self.pass(self.waited_m, falls_from_m, row_right_m);
        }
        self.pass(self.waited_m + falls_back_m, steps_in_m, row_right_m);
    }

    /// Off the last lane, to the place at the end.
    fn turns_off_in_file(&mut self, last_m: f32) {
        self.behind_m[1] = self.own.falls_back_m;
        self.pass_in_file(last_m);
        self.is_back_in_the_row();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LANES_M: [[f32; 2]; 3] = [[4.0, 64.0], [64.0, 100.0], [100.0, 160.0]];

    fn change(most_m: f32) -> Change {
        Change {
            most_m,
            falls_m: most_m * FALLS_BACK_OVER,
            slides_m: 5.0,
        }
    }

    fn course(falls_back_m: f32, most_m: f32) -> Course {
        let own = OwnChange {
            change: change(most_m),
            falls_back_m,
            rights_m: [3.5, 1.5],
        };
        let narrow = [false, true, false];
        let in_file = in_file(&LANES_M, &narrow, own.change.length_m());
        assert_eq!(in_file, narrow);
        own.course(&LANES_M, &in_file, 164.0, [0.0; 2])
    }

    /// Fails if somebody would have to catch up: they then pass more of the route than its clock.
    #[test]
    fn nobody_gains_on_the_partys_clock_and_all_are_level_again_at_the_end() {
        for falls_back_m in [0.0, 2.5, 6.0] {
            let course = course(falls_back_m, 6.0);
            for pair in course.passages.windows(2) {
                let [clock_m, way_m] = [
                    pair[1].along_m - pair[0].along_m,
                    pair[1].lies_m - pair[0].lies_m,
                ];
                assert!(way_m > 0.0 && way_m <= clock_m + 1e-3, "{pair:?}");
                assert!(way_m >= clock_m * 0.74, "{pair:?}");
            }
            assert_eq!(course.seats_along_m, [0.0, 170.0]);
        }
    }

    #[test]
    fn all_of_the_narrow_lane_is_walked_in_file_and_the_way_to_it_partly() {
        for passage in course(2.5, 6.0).passages {
            let is_on_the_narrow_lane = (64.0..=100.0).contains(&passage.lies_m);
            let right_m = if is_on_the_narrow_lane { 1.5 } else { 3.5 };
            assert_eq!(passage.right_m, right_m, "{passage:?}");
        }
    }

    #[test]
    fn somebody_alone_only_steps_to_the_middle() {
        let course = course(0.0, 0.0);
        assert_eq!(course.seats_along_m, [0.0, 164.0]);
        assert!(course.passages.iter().all(|one| one.along_m == one.lies_m));
    }

    #[test]
    fn a_lane_too_short_to_change_rows_on_is_walked_in_file_too() {
        let lanes_m = [[0.0, 20.0], [20.0, 60.0], [60.0, 105.0], [105.0, 140.0]];
        let narrow = [false, true, false, true];
        assert_eq!(in_file(&lanes_m, &narrow, 21.0), [true, true, false, true]);
        assert_eq!(in_file(&lanes_m, &narrow, 23.0), [true; 4]);
        assert_eq!(in_file(&lanes_m, &[false; 4], 23.0), [false; 4]);
    }
}

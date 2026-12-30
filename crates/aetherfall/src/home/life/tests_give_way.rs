//! People step aside for the player in the installed city. How often they find a way past is
//! measured in `most_people_find_a_way_past_a_player_who_stands`.
//!
//! Most counts have a player who goes straight on whoever is there. They judge the people alone: how
//! much room they make. What the player meets is counted with the body that stops at people, in
//! `a_player_whose_body_stops_never_goes_deeper_into_anybody`.

use std::{cell::RefCell, collections::BTreeMap};

use bevy::{
    math::{Vec2, Vec3, Vec3Swizzles},
    prelude::Transform,
};

use super::{
    tests_bench::life_with_many_visits,
    tests_steps::{city_table, life_in},
    *,
};
use crate::home::{
    crowd::walker_altitude_m,
    on_foot::step_in_the_open,
    walkers::{
        facing,
        gives_way::{GivesWay, Player, Surroundings, tests::ways_counted},
    },
};

const PICTURES_HZ: u16 = 30;
const PICTURE_S: f32 = 1.0 / PICTURES_HZ as f32;
/// What a way past may be too narrow by, for the looks ahead are farther apart than pictures.
const ROUGHLY_M: f32 = 0.05;
/// A hand's breadth. Whoever stands farther into the player than this is counted by themselves.
const HAND_M: f32 = 0.10;

/// Two parties may stand into each other by this much, in real metres. DF-orc-1 set it on
/// 28/12/2026 AFTER a run in which it was 5 and 6 mm: nobody sees that, and the looks ahead are
/// farther apart than pictures. What the timetable does without a player is printed beside it.
const STRANGERS_M: f32 = 0.01;

/// The city's people and a player among them.
struct Scene {
    table: TableLayout,
    life: StreetLife,
    residents: ResidentRules,
    gives_way: GivesWay,
    /// Whether each party shows.
    shown_parties: Vec<bool>,
    clock_s: f32,
}

impl Scene {
    fn of_the_city() -> Option<Self> {
        Self::with(life_in)
    }

    /// The city's people as `live` makes them.
    fn with(live: impl Fn(&TableLayout) -> (StreetLife, ResidentRules)) -> Option<Self> {
        let table = city_table()?;
        let (life, residents) = live(&table);
        Some(Self {
            shown_parties: life.parties_among(u16::MAX).collect(),
            table,
            life,
            residents,
            gives_way: GivesWay::default(),
            clock_s: 0.0,
        })
    }

    fn picture(&mut self, player: Option<Player>) {
        self.clock_s += PICTURE_S;
        self.life.advance(self.clock_s);
        let around = Surroundings {
            table: &self.table,
            streets: &self.life,
            residents: &self.residents,
            shown: &self.shown_parties,
        };
        self.gives_way.bring_to(self.clock_s, around, player);
    }

    fn planned(&self) -> Vec<Moment> {
        let walkers = self.life.walkers();
        walkers
            .map(|walker| self.life.moment(walker.id, self.clock_s))
            .collect()
    }

    fn shown(&self) -> Vec<Moment> {
        let walkers = self.life.walkers().zip(self.planned());
        walkers
            .map(|(walker, planned)| {
                self.gives_way
                    .beside(walker.id, planned, self.residents.pace_m_s)
            })
            .collect()
    }

    fn reaches_m(&self) -> Vec<f32> {
        self.life.walkers().map(|walker| walker.reach_m).collect()
    }

    fn player_at(&self, at: Point, goes_m_s: Vec2) -> Option<Player> {
        Some(Player {
            at: at.into(),
            altitude_m: walker_altitude_m(&self.table, at, || 0.0)?,
            goes_m_s,
        })
    }

    /// Places where people come by in the next minutes, on the way of each of them.
    fn places_on_their_ways(&self, places: usize) -> Vec<Point> {
        let people: Vec<WalkerId> = self.life.walkers().map(|walker| walker.id).collect();
        let on_the_way = (0..).map(|place: usize| {
            let ahead_s = 4.0 + (place % 7) as f32;
            self.life
                .foreseen(people[place % people.len()], self.clock_s + ahead_s)
        });
        on_the_way
            .take(20 * people.len())
            .filter(|moment| moment.state.activity == Activity::Walk)
            .map(|moment| moment.at)
            .take(places)
            .collect()
    }
}

fn walks(moment: &Moment) -> bool {
    moment.state.speed_mps > 0.0 && moment.state.activity == Activity::Walk
}

fn bits(moments: &[Moment]) -> Vec<[u32; 4]> {
    moments
        .iter()
        .map(|moment| {
            let [[east, south], [ahead_east, ahead_south]] = [moment.at, moment.facing];
            [east, south, ahead_east, ahead_south].map(f32::to_bits)
        })
        .collect()
}

#[test]
fn without_a_player_everybody_is_where_the_timetable_says_to_the_bit() {
    let Some(mut scene) = Scene::of_the_city() else {
        return;
    };
    for _ in 0..60 * PICTURES_HZ {
        scene.picture(None);
        assert_eq!(bits(&scene.shown()), bits(&scene.planned()));
    }
}

#[test]
fn after_the_player_has_gone_everybody_goes_back_to_their_way_to_the_bit() {
    let Some(mut scene) = Scene::of_the_city() else {
        return;
    };
    let place = scene.places_on_their_ways(1)[0];
    let player = scene.player_at(place, Vec2::ZERO);
    let mut stepped_aside = false;
    for _ in 0..12 * PICTURES_HZ {
        scene.picture(player);
        stepped_aside |= bits(&scene.shown()) != bits(&scene.planned());
    }
    assert!(stepped_aside, "nobody stepped aside at {place:?}");
    // Who stands beside their place goes back only as they walk on.
    for _ in 0..300 * u32::from(PICTURES_HZ) {
        scene.picture(None);
    }
    assert_eq!(bits(&scene.shown()), bits(&scene.planned()));
}

#[test]
fn who_is_not_shown_neither_steps_aside_nor_is_stepped_aside_for() {
    let Some(mut scene) = Scene::of_the_city() else {
        return;
    };
    let ahead_s = 4.0;
    let met = scene
        .life
        .walkers()
        .find(|walker| {
            let mut ahead = (0..8).map(|at_s| scene.life.foreseen(walker.id, at_s as f32));
            ahead.all(|moment| walks(&moment))
        })
        .map(|walker| walker.id)
        .expect("somebody is on their way");
    let place = scene.life.foreseen(met, ahead_s).at;
    let player = scene.player_at(place, Vec2::ZERO);
    let parties: Vec<usize> = scene
        .life
        .walkers()
        .map(|walker| scene.life.party_of(walker.id))
        .collect();
    let shown = parties[usize::from(met.0)];
    for (party, is_shown) in scene.shown_parties.iter_mut().enumerate() {
        *is_shown = party == shown;
    }
    let mut stepped_aside = false;
    for picture in 0..8 * PICTURES_HZ {
        // Halfway they are gone too.
        if picture == 4 * PICTURES_HZ {
            scene.shown_parties.fill(false);
        }
        scene.picture(player);
        for (id, (planned, beside)) in scene.planned().iter().zip(scene.shown()).enumerate() {
            if scene.shown_parties[parties[id]] {
                stepped_aside |= planned.at != beside.at;
            } else {
                assert_eq!(planned.at, beside.at, "walker {id} at picture {picture}");
            }
        }
    }
    assert!(stepped_aside, "nobody stepped aside at {place:?}");
}

#[test]
fn nobody_jumps_as_they_step_aside() {
    let Some(mut scene) = Scene::of_the_city() else {
        return;
    };
    let rules = scene.residents.gives_way;
    // As fast as they go sideways, and what is left when a sidestep is over.
    let most_m = 1.1 * rules.slant * scene.residents.fastest_pace_m_s() * PICTURE_S
        + scene.residents.metres(0.005);
    let mut farthest_off_m = 0.0_f32;
    for place in scene.places_on_their_ways(20) {
        let player = scene.player_at(place, Vec2::ZERO);
        let mut before = (scene.planned(), scene.shown());
        // Whoever stands beside their place as the player leaves comes back when they walk on.
        for picture in 0..32 * PICTURES_HZ {
            scene.picture(player.filter(|_| picture < 12 * PICTURES_HZ));
            let now = (scene.planned(), scene.shown());
            for id in 0..now.1.len() {
                // Only the sidestep is asked: how far the shown place moved off the planned one.
                let off = |(planned, shown): &(Vec<Moment>, Vec<Moment>)| {
                    Vec2::from(shown[id].at) - Vec2::from(planned[id].at)
                };
                let moved_m = off(&now).distance(off(&before));
                farthest_off_m = farthest_off_m.max(off(&now).length());
                assert!(
                    moved_m < most_m,
                    "walker {id} jumps {moved_m} m at {place:?}"
                );
            }
            before = now;
        }
    }
    // On a corner they swing out a little beyond the farthest they aim for.
    let beyond_m = scene.residents.metres(HAND_M);
    println!(
        "the farthest off their way: {farthest_off_m} m, aimed for {}",
        rules.most_m
    );
    assert!(
        farthest_off_m < rules.most_m + beyond_m,
        "{farthest_off_m} m"
    );
}

#[test]
fn a_player_who_follows_somebody_slowly_does_not_drive_them_aside() {
    let Some(mut scene) = Scene::of_the_city() else {
        return;
    };
    // Somebody alone who has a long way ahead, with nobody else near.
    let followed = scene
        .life
        .walkers()
        .find(|walker| {
            let ahead = (0..8).map(|ahead_s| scene.life.foreseen(walker.id, ahead_s as f32));
            walker.group.is_none() && ahead.into_iter().all(|moment| walks(&moment))
        })
        .map(|walker| walker.id)
        .expect("somebody is on their way alone");
    for _ in 0..6 * PICTURES_HZ {
        let moment = scene.life.moment(followed, scene.clock_s);
        let facing = Vec2::from(moment.facing);
        let behind = Vec2::from(moment.at) - facing * scene.residents.metres(0.9);
        let goes_m_s = facing * (moment.state.speed_mps + scene.residents.metres(0.3));
        let player = scene.player_at(behind.into(), goes_m_s);
        scene.picture(player);
        let id = usize::from(followed.0);
        assert_eq!(
            bits(&scene.shown()[id..=id]),
            bits(&scene.planned()[id..=id])
        );
    }
}

/// Somebody who comes to a bench after `after_s`, and when they begin to turn round there. The
/// timetable is the same on every visit, so a life of its own tells.
fn next_to_a_bench(after_s: f32) -> Option<(WalkerId, f32)> {
    let (mut life, _) = life_with_many_visits(&city_table()?);
    let ids: Vec<WalkerId> = life.walkers().map(|walker| walker.id).collect();
    let pictures = (after_s * f32::from(PICTURES_HZ)) as u32..600 * u32::from(PICTURES_HZ);
    let found = pictures.into_iter().find_map(|picture| {
        let clock_s = picture as f32 * PICTURE_S;
        life.advance(clock_s);
        let turns = |&id: &WalkerId| {
            let gait = life.moment(id, clock_s).state.gait;
            matches!(gait, Gait::TurnsToSit { done, .. } if done < 0.1)
        };
        ids.iter().copied().find(turns).map(|id| (id, clock_s))
    });
    Some(found.expect("somebody comes to a bench within ten minutes"))
}

fn is_seated(moment: &Moment) -> bool {
    use Gait::{GetsUp, Sits, SitsDown, TurnsToSit};
    matches!(
        moment.state.gait,
        TurnsToSit { .. } | SitsDown { .. } | Sits { .. } | GetsUp { .. }
    )
}

#[test]
fn who_comes_to_a_bench_with_the_player_before_it_stays_up_until_they_walk_on() {
    let Some((sitter, turns_at_s)) = next_to_a_bench(10.0) else {
        return;
    };
    let mut scene = Scene::with(life_with_many_visits).expect("the city is there");
    let id = usize::from(sitter.0);
    while scene.clock_s < turns_at_s - 4.0 {
        scene.picture(None);
    }
    let seat = scene.life.before_its_bench(sitter).expect("on the way");
    let player = scene.player_at(seat, Vec2::ZERO);
    let leaves = |scene: &Scene| scene.life.before_its_bench(sitter) != Some(seat);
    let fastest_m = 1.5 * scene.residents.fastest_pace_m_s() * PICTURE_S;
    let mut before = scene.shown()[id];
    let mut stood_at = None;
    // The player goes away after a while. That does not make them sit down.
    while !leaves(&scene) {
        let is_there = scene.clock_s < turns_at_s + 20.0;
        scene.picture(player.filter(|_| is_there));
        let (planned, shown) = (scene.planned()[id], scene.shown()[id]);
        assert!(!is_seated(&shown), "{shown:?} at {}", scene.clock_s);
        assert_ne!(shown.state.activity, Activity::Sit);
        let moved_m = distance(before.at, shown.at);
        assert!(moved_m <= fastest_m, "jumps {moved_m} m");
        if is_seated(&planned) {
            let first = *stood_at.get_or_insert(shown.at);
            assert!(distance(first, shown.at) < 1e-3, "{shown:?} moved");
            assert!(distance(shown.facing, planned.facing) < 1e-5, "{shown:?}");
        }
        before = shown;
    }
    assert!(stood_at.is_some(), "they never came to the bench");
    // Once they are on their way they go back to it.
    for _ in 0..300 * u32::from(PICTURES_HZ) {
        scene.picture(None);
    }
    assert_eq!(bits(&scene.shown()), bits(&scene.planned()));
}

#[test]
fn who_sits_stays_seated_as_the_player_comes_up_to_them() {
    let Some((sitter, turns_at_s)) = next_to_a_bench(10.0) else {
        return;
    };
    let mut scene = Scene::with(life_with_many_visits).expect("the city is there");
    let id = usize::from(sitter.0);
    while scene.clock_s < turns_at_s + 12.0 {
        scene.picture(None);
    }
    let there = scene.shown()[id];
    assert!(matches!(there.state.gait, Gait::Sits { .. }), "{there:?}");
    let player = scene.player_at(there.at, Vec2::ZERO);
    for _ in 0..10 * PICTURES_HZ {
        scene.picture(player);
        let (planned, shown) = (scene.planned()[id], scene.shown()[id]);
        assert_eq!(shown, planned);
        assert!(is_seated(&shown), "{shown:?}");
    }
}

/// Where the player touches somebody, or would on their planned way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Meeting {
    /// The player is in front of them or beside them and comes at 45 degrees or more off their
    /// way, or stands, and they have been on their way for as long as they look ahead.
    Ahead,
    /// The player comes from behind, drifts into them alongside, or is there as they set off: they
    /// need not make room.
    Unforeseen,
}

impl Meeting {
    /// The line between the two kinds, set by the lead on 28/12/2026 before it was measured.
    const LEAST_ANGLE_DEG: f32 = 45.0;

    fn of(moment: &Moment, player: &Player, clock_s: f32, looks_ahead_s: f32) -> Self {
        let facing = Vec2::from(moment.facing);
        let is_in_front = (player.at - Vec2::from(moment.at)).dot(facing) >= 0.0;
        let crosses = player.goes_m_s == Vec2::ZERO
            || facing.angle_to(player.goes_m_s).abs().to_degrees() >= Self::LEAST_ANGLE_DEG;
        let had_time = clock_s - moment.state.started_s >= looks_ahead_s;
        if is_in_front && crosses && had_time {
            Self::Ahead
        } else {
            Self::Unforeseen
        }
    }
}

/// How people got by the player.
#[derive(Debug, Default)]
struct Passes {
    all: usize,
    touched: usize,
    overlapped_by_more_than_a_hand: usize,
    worst_m: f32,
}

impl Passes {
    fn add(&mut self, overlap_m: f32) {
        self.all += 1;
        self.touched += usize::from(overlap_m > ROUGHLY_M);
        self.overlapped_by_more_than_a_hand += usize::from(overlap_m > HAND_M);
        self.worst_m = self.worst_m.max(overlap_m);
    }
}

/// In how many pictures two bodies stand into each other, and how far at the worst.
#[derive(Debug, Default)]
struct Overlaps {
    pictures: usize,
    worst_m: f32,
}

impl Overlaps {
    fn add(&mut self, overlap_m: f32) {
        self.pictures += 1;
        self.worst_m = self.worst_m.max(overlap_m);
    }
}

#[derive(Debug, Default)]
struct Count {
    ahead: Passes,
    unforeseen: Passes,
    /// Those who walk up to the player and stop there by their timetable, while they still walk.
    halted: Passes,
    /// Those who stand there or are about to touch as the player appears.
    left_out: usize,
    /// Two parties in each other as the timetable has them, without a player.
    strangers_as_planned: Overlaps,
    /// Two parties that are apart as planned, while the player is there and after.
    strangers_beside_the_player: Overlaps,
    strangers_on_the_way_back: Overlaps,
    /// How often somebody beside their way has no ground below them.
    without_ground: usize,
}

impl Count {
    fn look_for_strangers(
        &mut self,
        scene: &Scene,
        [planned, shown]: [&[Moment]; 2],
        is_the_player_there: bool,
    ) {
        let walkers: Vec<(usize, f32)> = scene
            .life
            .walkers()
            .map(|walker| (scene.life.party_of(walker.id), walker.reach_m))
            .collect();
        for one in 0..shown.len() {
            let steps_aside = planned[one].at != shown[one].at;
            if steps_aside && walker_altitude_m(&scene.table, shown[one].at, || 0.0).is_none() {
                self.without_ground += 1;
            }
            for other in one + 1..shown.len() {
                if walkers[one].0 == walkers[other].0 {
                    continue;
                }
                let overlap_m = |moments: &[Moment]| {
                    let apart_m = distance(moments[one].at, moments[other].at);
                    (walkers[one].1 + walkers[other].1 - apart_m) / scene.residents.metres(1.0)
                };
                let [planned_m, shown_m] = [planned, shown].map(overlap_m);
                if planned_m > 0.0 {
                    self.strangers_as_planned.add(planned_m);
                } else if shown_m > 0.0 && is_the_player_there {
                    self.strangers_beside_the_player.add(shown_m);
                } else if shown_m > 0.0 {
                    self.strangers_on_the_way_back.add(shown_m);
                }
            }
        }
    }

    fn check_the_others(&self) {
        for overlaps in [
            &self.strangers_beside_the_player,
            &self.strangers_on_the_way_back,
        ] {
            assert!(overlaps.worst_m <= STRANGERS_M, "{self:?}");
        }
        assert_eq!(self.without_ground, 0, "{self:?}");
    }
}

/// `player_at` tells where the player is and goes, so many seconds after they came to `place`.
fn passes(
    count: &mut Count,
    scene: &mut Scene,
    places: &[Point],
    lasts_s: u16,
    player_after: impl Fn(&Scene, Point, f32) -> Option<Player>,
) {
    let reaches_m = scene.reaches_m();
    let body_m = scene.residents.gives_way.player_m;
    let real_m = scene.residents.metres(1.0);
    let (ways_before, clock_before_s) = (ways_counted(), scene.clock_s);
    for &place in places {
        // The farthest that each stands into the player while they walk.
        let mut overlaps_m: BTreeMap<usize, f32> = BTreeMap::new();
        let mut left_out = BTreeSet::new();
        let mut halted = BTreeSet::new();
        let mut first_touch: BTreeMap<usize, (Meeting, String)> = BTreeMap::new();
        for picture in 0..lasts_s * PICTURES_HZ {
            let after_s = f32::from(picture) * PICTURE_S;
            let player = player_after(scene, place, after_s);
            scene.picture(player);
            let Some(player) = player else {
                continue;
            };
            let (planned, shown) = (scene.planned(), scene.shown());
            for id in 0..shown.len() {
                let overlap_m =
                    |moment: &Moment| body_m + reaches_m[id] - player.at.distance(moment.at.into());
                let [planned_m, shown_m] = [&planned[id], &shown[id]].map(overlap_m);
                if planned_m <= 0.0 && shown_m <= 0.0 {
                    continue;
                }
                let is_first = !overlaps_m.contains_key(&id) && !left_out.contains(&id);
                let had_no_time = after_s < scene.residents.gives_way.looks_ahead_s;
                if is_first && (had_no_time || !walks(&planned[id])) {
                    left_out.insert(id);
                }
                if left_out.contains(&id) {
                    continue;
                }
                if !walks(&planned[id]) {
                    halted.insert(id);
                    continue;
                }
                let most_m = overlaps_m.entry(id).or_insert_with(|| {
                    let met = if planned_m > 0.0 {
                        &planned[id]
                    } else {
                        &shown[id]
                    };
                    let looks_ahead_s = scene.residents.gives_way.looks_ahead_s;
                    let meeting = Meeting::of(met, &player, scene.clock_s, looks_ahead_s);
                    let facing = Vec2::from(met.facing);
                    let to_the_player = player.at - Vec2::from(met.at);
                    first_touch.insert(
                        id,
                        (
                            meeting,
                            format!(
                                "player {:.0} degrees off their way, goes {:.0} degrees off it, \
                                 {:.1} s after they set off",
                                facing.angle_to(to_the_player).to_degrees(),
                                facing.angle_to(player.goes_m_s).to_degrees(),
                                scene.clock_s - met.state.started_s,
                            ),
                        ),
                    );
                    0.0
                });
                *most_m = shown_m.max(*most_m);
            }
            count.look_for_strangers(scene, [&planned, &shown], true);
        }
        count.left_out += left_out.len();
        for (id, shown_m) in overlaps_m {
            let shown_m = shown_m / real_m;
            let (meeting, how) = &first_touch[&id];
            if shown_m > ROUGHLY_M {
                let stops = if halted.contains(&id) {
                    ", stops there"
                } else {
                    ""
                };
                println!("walker {id} touched by {shown_m:.2} m, {meeting:?}{stops}: {how}");
            }
            let passes = match meeting {
                _ if halted.contains(&id) => &mut count.halted,
                Meeting::Ahead => &mut count.ahead,
                Meeting::Unforeseen => &mut count.unforeseen,
            };
            passes.add(shown_m);
        }
        // Who walks is back on their way before the player stands somewhere else.
        for _ in 0..8 * PICTURES_HZ {
            scene.picture(None);
            count.look_for_strangers(scene, [&scene.planned(), &scene.shown()], false);
        }
    }
    let ways = ways_counted() - ways_before;
    let lasted_s = f64::from(scene.clock_s - clock_before_s);
    println!(
        "{:.0} ways weighed in a second of the walk",
        ways as f64 / lasted_s
    );
}

#[test]
fn most_people_find_a_way_past_a_player_who_stands() {
    let Some(mut scene) = Scene::of_the_city() else {
        return;
    };
    let places = scene.places_on_their_ways(60);
    let mut count = Count::default();
    passes(&mut count, &mut scene, &places, 15, |scene, place, _| {
        scene.player_at(place, Vec2::ZERO)
    });
    println!("a player who stands: {count:?}");
    let [all, touched] = [
        count.ahead.all + count.unforeseen.all,
        count.ahead.touched + count.unforeseen.touched,
    ];
    assert!(all > places.len(), "too few passes: {count:?}");
    assert!(touched * 20 <= all, "{count:?}");
    count.check_the_others();
}

/// Compare two revisions on the same crossings. Time only the work of
/// stepping aside, including the frames between looks. Hash what is shown
/// separately so a faster run cannot hide a change of position or facing.
#[test]
#[ignore = "timing probe for the installed city, run alone with --show-output"]
fn walking_through_the_square_give_way_cost() {
    use sha2::{Digest, Sha256};
    use std::time::Instant;

    let mut scene = Scene::of_the_city().expect("installed Rock City");
    let places = scene.places_on_their_ways(24);
    assert_eq!(places.len(), 24);
    let mut frames = Vec::new();
    let mut digest = Sha256::new();
    let before = ways_counted();
    for place in places {
        let turn = (place[0] + place[1]).rem_euclid(TAU);
        let velocity = Vec2::from_angle(turn) * scene.residents.metres(1.4);
        for picture in 0..8 * PICTURES_HZ {
            let at = Vec2::from(place) + velocity * (f32::from(picture) * PICTURE_S - 4.0);
            let player = scene.player_at(at.into(), velocity);
            scene.clock_s += PICTURE_S;
            scene.life.advance(scene.clock_s);
            let around = Surroundings {
                table: &scene.table,
                streets: &scene.life,
                residents: &scene.residents,
                shown: &scene.shown_parties,
            };
            let start = Instant::now();
            scene.gives_way.bring_to(scene.clock_s, around, player);
            frames.push(start.elapsed().as_nanos());
            for value in bits(&scene.shown()).into_iter().flatten() {
                digest.update(value.to_le_bytes());
            }
        }
    }
    frames.sort_unstable();
    let ways = ways_counted() - before;
    assert!(ways > 0);
    println!(
        "Crowd crossings: {} frames, {ways} ways, {} ns total, {} ns p95, {} ns p99, {:x}",
        frames.len(),
        frames.iter().sum::<u128>(),
        frames[frames.len() * 95 / 100],
        frames[frames.len() * 99 / 100],
        digest.finalize()
    );
}

/// The player comes to the place straight at `pace_m_s`, in real metres, from each side in turn.
fn count_a_player_who_comes_through(pace_m_s: f32) -> Option<Count> {
    const LASTS_S: u16 = 8;
    let mut scene = Scene::of_the_city()?;
    let mut count = Count::default();
    // People are elsewhere each time, so that no single timetable decides.
    for _ in 0..6 {
        let places = scene.places_on_their_ways(60);
        passes(
            &mut count,
            &mut scene,
            &places,
            LASTS_S,
            |scene, place, after_s| {
                let turn = (place[0] + place[1]).rem_euclid(TAU);
                let goes_m_s = Vec2::from_angle(turn) * scene.residents.metres(pace_m_s);
                let at = Vec2::from(place) + goes_m_s * (after_s - f32::from(LASTS_S) / 2.0);
                scene.player_at(at.into(), goes_m_s)
            },
        );
        println!("ahead at {pace_m_s} m/s up to now: {:?}", count.ahead);
    }
    println!("a player at {pace_m_s} m/s: {count:?}");
    assert!(count.ahead.all > 15, "too few passes: {count:?}");
    Some(count)
}

/// A guard against getting worse, no promise: on 28/12/2026 it was 47 of 226, and 53 of 210 with the
/// benches in. DF-orc-1 then set the limit, 3 in 10. The player here goes on through people, so it
/// says how much room they make and not what the player feels.
#[test]
fn at_most_three_in_ten_are_touched_by_a_walking_player_they_see_come() {
    let Some(count) = count_a_player_who_comes_through(1.4) else {
        return;
    };
    assert!(count.ahead.touched * 10 <= count.ahead.all * 3, "{count:?}");
    count.check_the_others();
}

/// How many the runner touches is printed only: this one goes on through people.
#[test]
fn nobody_steps_into_somebody_else_for_a_running_player() {
    if let Some(count) = count_a_player_who_comes_through(4.5) {
        count.check_the_others();
    }
}

/// A player who holds one key and whose body stops at people.
#[derive(Default)]
struct StoppingPlayer {
    feet: Vec3,
    steps: usize,
    /// Those that led nearer to the middle of somebody touched, as only people who leave no way out
    /// allow. Of a dog only the middle counts.
    steps_deeper: usize,
}

impl StoppingPlayer {
    /// The way of one picture among the people whom the picture before showed. Gives the velocity.
    fn go(&mut self, scene: &Scene, wants_m_s: Vec2) -> Vec2 {
        let people: Vec<(&Walker, LifeState, Transform)> = scene
            .life
            .walkers()
            .zip(scene.shown())
            .filter_map(|(walker, shown)| {
                let altitude_m = walker_altitude_m(&scene.table, shown.at, || 0.0)?;
                let stands = Transform::from_xyz(shown.at[0], altitude_m, shown.at[1]);
                let stands = stands.with_rotation(facing(shown.facing));
                Some((walker, shown.state, stands))
            })
            .collect();
        let along = wants_m_s * PICTURE_S;
        let from = self.feet;
        self.feet = step_in_the_open(people.iter().copied(), from, along);
        let is_deeper = people.iter().any(|(walker, _, stands)| {
            let away_m = |feet: Vec3| feet.xz().distance(stands.translation.xz());
            let touches_m = walker.reach_m + scene.residents.gives_way.player_m;
            let is_beside = (stands.translation.y - from.y).abs() < walker.height_m;
            is_beside && away_m(self.feet) < away_m(from).min(touches_m) - 1e-3
        });
        let went = (self.feet - from).xz();
        self.steps += 1;
        self.steps_deeper += usize::from(is_deeper);
        went / PICTURE_S
    }
}

/// As `count_a_player_who_comes_through`, with the body that stops. Whoever still touches the player walked
/// into them: counted in the city r14, 7 of 72 who saw a walking player come and 11 of 47 at a run.
fn check_a_stopping_player_at(pace_m_s: f32) {
    const LASTS_S: u16 = 8;
    let Some(mut scene) = Scene::of_the_city() else {
        return;
    };
    let mut count = Count::default();
    let player = RefCell::new(StoppingPlayer::default());
    for _ in 0..2 {
        let places = scene.places_on_their_ways(60);
        passes(
            &mut count,
            &mut scene,
            &places,
            LASTS_S,
            |scene, place, after_s| {
                let mut player = player.borrow_mut();
                let turn = (place[0] + place[1]).rem_euclid(TAU);
                let wants_m_s = Vec2::from_angle(turn) * scene.residents.metres(pace_m_s);
                if after_s == 0.0 {
                    let start = Vec2::from(place) - wants_m_s * f32::from(LASTS_S) / 2.0;
                    player.feet = Vec3::new(start.x, 0.0, start.y);
                }
                let at = player.feet.xz().into();
                player.feet.y = walker_altitude_m(&scene.table, at, || 0.0)?;
                let goes_m_s = player.go(scene, wants_m_s);
                scene.player_at(player.feet.xz().into(), goes_m_s)
            },
        );
    }
    let player = player.into_inner();
    println!("a player at {pace_m_s} m/s whose body stops: {count:?}");
    println!(
        "{} of {} steps lead nearer to the middle of somebody touched",
        player.steps_deeper, player.steps
    );
    assert!(count.ahead.all > 5, "too few passes: {count:?}");
    assert!(count.ahead.touched * 10 <= count.ahead.all * 3, "{count:?}");
    assert_eq!(player.steps_deeper, 0);
    count.check_the_others();
}

/// Fails if the body stops at places other than those where people are shown.
#[test]
fn a_player_whose_body_stops_never_goes_deeper_into_anybody() {
    check_a_stopping_player_at(1.4);
}

#[test]
fn a_runner_whose_body_stops_never_goes_deeper_into_anybody() {
    check_a_stopping_player_at(4.5);
}

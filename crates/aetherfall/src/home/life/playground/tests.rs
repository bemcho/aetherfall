//! The shipped groups on stand-in pieces, which move by the same few numbers as the city's.

use std::{
    collections::{BTreeMap, BTreeSet},
    f32::consts::{FRAC_PI_2, FRAC_PI_4},
};

use af_home::time::DayPhase;

use super::{plan::PlayPlanError, shoves::Kind, *};
use crate::home::{
    art::city::INSTALLED,
    crowd::{TICKS_PER_PHASE, distance, visible_walkers},
    layout::builtin_table,
    walkers::{
        clothes::ClothesRules,
        life::{Gait, StreetLife},
    },
};

const PICTURE_S: f32 = 1.0 / 30.0;
/// Long enough for each group to go several times.
const PICTURES: u32 = 30 * 60 * 15;
const PLAYER: WalkerId = WalkerId(u16::MAX);

/// A stand-in of one piece of the city.
struct Stand {
    kind: Kind,
    middle: Point,
    is_turned: bool,
    angle: f32,
    speed_rad_s: f32,
    fastest_seen: f32,
    holders: Vec<Option<WalkerId>>,
}

impl Stand {
    fn named(name: &str) -> Self {
        use Kind::{Roundabout, Seesaw, Swing};
        let (kind, middle, is_turned) = match name {
            "04-P1-1 west" => (Swing, [-110.5, 131.94], true),
            "04-P1-1 east" => (Swing, [-110.5, 129.06], true),
            "11-P1-1 west" => (Swing, [294.06, 12.5], false),
            "11-P1-1 east" => (Swing, [296.94, 12.5], false),
            "13-P1-1 west" => (Swing, [-315.5, -268.06], true),
            "13-P1-1 east" => (Swing, [-315.5, -270.94], true),
            "02-P4-1" => (Seesaw, [50.5, 129.5], false),
            "11-P4-1" => (Seesaw, [296.5, 25.5], false),
            "yard-court-P4" => (Seesaw, [-309.0, -101.0], true),
            "04-P2-1" => (Roundabout, [-93.5, 110.5], false),
            "10-P2-1" => (Roundabout, [215.5, -87.5], false),
            "05-P2-1" => (Roundabout, [-86.5, 165.0], false),
            _ => panic!("the city has no piece {name}"),
        };
        let seats = match kind {
            Swing => 1,
            Seesaw => 2,
            Roundabout => 4,
        };
        Self {
            kind,
            middle,
            is_turned,
            angle: 0.0,
            speed_rad_s: 0.0,
            fastest_seen: 0.0,
            holders: vec![None; seats],
        }
    }

    fn go_on(&mut self, seconds: f32) {
        let (drawn_back, slowed, rubbed) = match self.kind {
            Kind::Swing => (5.3, 0.16, 0.01),
            Kind::Seesaw => (3.0, 0.9, 0.01),
            Kind::Roundabout => (0.0, 0.14, 0.04),
        };
        let pulled = self.speed_rad_s - drawn_back * self.angle.sin() * seconds;
        let slower = pulled * (1.0 - slowed * seconds);
        self.speed_rad_s = (slower.abs() - rubbed * seconds).max(0.0).copysign(slower);
        self.angle += self.speed_rad_s * seconds;
        if self.kind == Kind::Seesaw && self.angle.abs() > 0.17 {
            self.angle = 0.17_f32.copysign(self.angle);
            self.speed_rad_s *= -0.25;
        }
        self.fastest_seen = self.fastest_seen.max(self.speed_rad_s.abs());
    }

    /// Somebody keeps a seesaw rocking from end to end. It is slow for a moment at each.
    fn rock(&mut self, speed_rad_s: f32) {
        let is_at_an_end = self.angle.abs() > 0.16;
        self.speed_rad_s = if is_at_an_end {
            speed_rad_s.copysign(-self.angle)
        } else {
            speed_rad_s.copysign(self.speed_rad_s)
        };
    }

    /// `[x, z]` of the piece's own frame over the map.
    fn placed(&self, [x, z]: Point) -> Point {
        let turn = match (self.kind, self.is_turned) {
            (Kind::Roundabout, _) => self.angle,
            (_, true) => FRAC_PI_2,
            (_, false) => 0.0,
        };
        let (sin, cos) = turn.sin_cos();
        [
            self.middle[0] + x * cos + z * sin,
            self.middle[1] - x * sin + z * cos,
        ]
    }

    fn spot(&self, seat: u8) -> SeatSpot {
        let (at, step_on_from, before) = match self.kind {
            Kind::Swing => ([0.0, 0.05], [0.0, -1.6], [0.0, -1.0]),
            Kind::Seesaw => {
                let x = if seat == 0 { -3.0 } else { 3.0 };
                ([x, 0.0], [x, 1.9], [0.0, 0.0])
            }
            Kind::Roundabout => {
                let (sin, cos) = (FRAC_PI_4 + FRAC_PI_2 * f32::from(seat)).sin_cos();
                ([2.9 * cos, 2.9 * sin], [4.95 * cos, 4.95 * sin], [0.0, 0.0])
            }
        };
        let [at, step_on_from, before] = [at, step_on_from, before].map(|place| self.placed(place));
        SeatSpot {
            at,
            step_on_from,
            looks: heading(at, before).unwrap(),
        }
    }
}

struct Stands(Vec<Stand>);

impl Stands {
    fn of(playgrounds: &Playgrounds) -> Self {
        let names = playgrounds.pieces().iter();
        Self(names.map(|name| Stand::named(name)).collect())
    }

    fn holders(&self) -> impl Iterator<Item = WalkerId> {
        let holders = self.0.iter().flat_map(|stand| &stand.holders);
        holders.flatten().copied()
    }

    fn holder(&self, seat: Seat) -> Option<WalkerId> {
        self.0[seat.piece.0].holders[usize::from(seat.number)]
    }
}

impl Equipment for Stands {
    fn claim(&mut self, seat: Seat, who: WalkerId) -> bool {
        let place = &mut self.0[seat.piece.0].holders[usize::from(seat.number)];
        *place.get_or_insert(who) == who
    }

    fn release(&mut self, seat: Seat, who: WalkerId) {
        assert_eq!(self.holder(seat), Some(who), "{seat:?} is not theirs");
        self.0[seat.piece.0].holders[usize::from(seat.number)] = None;
    }

    fn spot(&self, seat: Seat) -> SeatSpot {
        self.0[seat.piece.0].spot(seat.number)
    }

    fn is_calm(&self, piece: Piece) -> bool {
        let stand = &self.0[piece.0];
        let is_level = stand.kind != Kind::Swing || stand.angle.abs() < 0.06;
        is_level && stand.speed_rad_s.abs() < 0.15
    }

    fn speed_rad_s(&self, piece: Piece) -> f32 {
        self.0[piece.0].speed_rad_s
    }

    fn shove(&mut self, piece: Piece, more_rad_s: f32) {
        self.0[piece.0].speed_rad_s += more_rad_s;
    }
}

/// The shipped groups and their pieces, picture by picture.
struct Afternoon {
    playgrounds: Playgrounds,
    stands: Stands,
    picture: u32,
    are_shown: bool,
}

impl Afternoon {
    fn begins() -> Self {
        let residents = ResidentRules::shipped();
        let free = FreeNumbers::default();
        let playgrounds = Playgrounds::of(PlayPlan::shipped(), free, &residents);
        Self {
            stands: Stands::of(&playgrounds),
            playgrounds,
            picture: 0,
            are_shown: true,
        }
    }

    fn clock_s(&self) -> f32 {
        self.picture as f32 * PICTURE_S
    }

    fn next_picture(&mut self) {
        self.picture += 1;
        for stand in &mut self.stands.0 {
            stand.go_on(PICTURE_S);
        }
        let clock_s = self.clock_s();
        let shown = std::iter::repeat(self.are_shown);
        self.playgrounds.advance(clock_s, shown, &mut self.stands);
    }

    fn until(&mut self, is_so: impl Fn(&Self) -> bool) {
        while !is_so(self) {
            assert!(self.picture < PICTURES, "it never comes to that");
            self.next_picture();
        }
    }

    fn piece_named(&self, name: &str) -> Piece {
        let mut pieces = self.playgrounds.pieces().iter();
        Piece(pieces.position(|piece| piece == name).unwrap())
    }

    fn walkers(&self) -> Vec<Walker> {
        self.playgrounds.walkers().cloned().collect()
    }

    fn moment(&self, walker: WalkerId) -> Moment {
        let place = self.playgrounds.place_of(walker).unwrap();
        self.playgrounds.moment(place, self.clock_s())
    }

    fn ride(&self, walker: WalkerId) -> Option<(Seat, OnPiece)> {
        self.playgrounds.ride_of(walker, self.clock_s())
    }

    fn somebody_rides(&self) -> bool {
        let mut walkers = self.playgrounds.walkers();
        walkers.any(|one| matches!(self.ride(one.id), Some((_, OnPiece::Rides { .. }))))
    }
}

#[test]
fn eight_groups_of_a_grown_person_and_children_use_twelve_pieces() {
    let afternoon = Afternoon::begins();
    let walkers = afternoon.walkers();
    let grown = walkers.iter().filter(|one| one.role == Role::Adult).count();
    assert_eq!((afternoon.playgrounds.groups(), grown), (8, 8));
    assert_eq!(walkers.len(), 8 + 20);
    // The two swings of a frame are two pieces.
    assert_eq!(afternoon.playgrounds.pieces().len(), 12);
    for walker in &walkers {
        let (group, place) = afternoon.playgrounds.place_of(walker.id).unwrap();
        assert_eq!(place == 0, walker.role == Role::Adult, "group {group}");
        assert!(walker.household.is_some() && walker.group.is_some());
    }
}

#[test]
fn every_child_rides_every_piece_moves_and_nobody_shares_a_seat() {
    let mut afternoon = Afternoon::begins();
    let children = afternoon.walkers();
    let children = children.iter().filter(|one| one.role == Role::Child);
    let children: BTreeSet<WalkerId> = children.map(|child| child.id).collect();
    let mut rode = BTreeSet::new();
    while afternoon.picture < PICTURES {
        afternoon.next_picture();
        let mut seats = Vec::new();
        for &child in &children {
            let Some((seat, _)) = afternoon.ride(child) else {
                continue;
            };
            assert_eq!(afternoon.stands.holder(seat), Some(child));
            assert!(!seats.contains(&seat), "{seat:?} has two riders");
            seats.push(seat);
            rode.insert(child);
        }
    }
    assert_eq!(rode, children);
    for (name, stand) in afternoon
        .playgrounds
        .pieces()
        .iter()
        .zip(&afternoon.stands.0)
    {
        let least = match stand.kind {
            Kind::Swing => 1.0,
            Kind::Seesaw => 0.3,
            Kind::Roundabout => 0.8,
        };
        assert!(stand.fastest_seen > least, "{name}: {}", stand.fastest_seen);
        assert!(stand.fastest_seen < 2.5, "{name}: {}", stand.fastest_seen);
    }
}

#[test]
fn on_the_ground_nobody_jumps_and_whoever_gets_on_stands_before_the_seat() {
    let mut afternoon = Afternoon::begins();
    let walkers = afternoon.walkers();
    let mut before: BTreeMap<WalkerId, Moment> = BTreeMap::new();
    while afternoon.picture < PICTURES {
        afternoon.next_picture();
        for walker in &walkers {
            let now = afternoon.moment(walker.id);
            let last = before.insert(walker.id, now);
            let rides = |moment: &Moment| matches!(moment.state.gait, Gait::OnPiece(_));
            if let Some((seat, OnPiece::GetsOn { .. })) = afternoon.ride(walker.id)
                && last.is_some_and(|last| !rides(&last))
            {
                let spot = afternoon.stands.spot(seat);
                let sides = [spot.step_on_from, spot.across()];
                let off = sides.map(|side| distance(now.at, side));
                // A calm roundabout may still creep on while they settle.
                assert!(off[0].min(off[1]) < 0.8, "{:?} {off:?}", walker.id);
            }
            let Some(last) = last.filter(|last| !rides(last) && !rides(&now)) else {
                continue;
            };
            let went = distance(last.at, now.at);
            assert!(
                went <= walker.pace_m_s * PICTURE_S * 1.3 + 1e-3,
                "{:?} went {went} at {} s",
                walker.id,
                afternoon.clock_s()
            );
        }
    }
}

#[test]
fn nobody_gets_on_or_off_where_a_roundabout_has_no_room() {
    let mut afternoon = Afternoon::begins();
    let walkers = afternoon.walkers();
    while afternoon.picture < PICTURES {
        afternoon.next_picture();
        for walker in &walkers {
            let Some((seat, OnPiece::GetsOn { .. } | OnPiece::GetsOff { .. })) =
                afternoon.ride(walker.id)
            else {
                continue;
            };
            let (group, _) = afternoon.playgrounds.place_of(walker.id).unwrap();
            let plays = afternoon.playgrounds.groups[group].plays.iter();
            let mut its_play =
                plays.filter(|play| play.choices.iter().flatten().any(|one| *one == seat));
            let play = its_play.next().unwrap();
            assert!(play.place.is_open(afternoon.moment(walker.id).at));
        }
    }
}

#[test]
fn a_group_that_is_not_shown_any_more_gives_every_seat_back_at_once() {
    let mut afternoon = Afternoon::begins();
    afternoon.until(Afternoon::somebody_rides);
    assert!(afternoon.stands.holders().count() > 0);
    afternoon.are_shown = false;
    afternoon.next_picture();
    assert_eq!(afternoon.stands.holders().count(), 0);
    assert!(!afternoon.somebody_rides());
    afternoon.are_shown = true;
    afternoon.until(Afternoon::somebody_rides);
}

#[test]
fn a_seat_that_the_player_holds_stays_theirs_and_its_crew_waits_in_the_group() {
    let mut afternoon = Afternoon::begins();
    let taken = afternoon.piece_named("13-P1-1 west");
    let seat = Seat {
        piece: taken,
        number: 0,
    };
    assert!(afternoon.stands.claim(seat, PLAYER));
    let other = afternoon.piece_named("13-P1-1 east");
    while afternoon.picture < PICTURES / 3 {
        afternoon.next_picture();
        assert_eq!(afternoon.stands.holder(seat), Some(PLAYER));
        assert_eq!(afternoon.stands.0[other.0].holders[0], None);
    }
}

#[test]
fn whoever_waits_too_long_for_a_piece_goes_back_and_leaves_it_free() {
    let mut afternoon = Afternoon::begins();
    let seesaw = afternoon.piece_named("02-P4-1");
    let is_held = |afternoon: &Afternoon| afternoon.stands.0[seesaw.0].holders[0].is_some();
    let keep_it_going = |afternoon: &mut Afternoon| {
        afternoon.stands.0[seesaw.0].rock(0.5);
        afternoon.next_picture();
        let mut walkers = afternoon.playgrounds.walkers();
        let rides = walkers.any(|one| {
            let ride = afternoon.ride(one.id);
            ride.is_some_and(|(seat, _)| seat.piece == seesaw)
        });
        assert!(!rides, "somebody got on while it went");
        assert!(afternoon.picture < PICTURES);
    };
    while !is_held(&afternoon) {
        keep_it_going(&mut afternoon);
    }
    while is_held(&afternoon) {
        keep_it_going(&mut afternoon);
    }
}

#[test]
fn the_other_side_of_a_seat_lies_across_the_way_its_sitter_looks() {
    let seat = SeatSpot {
        at: [10.0, 5.0],
        step_on_from: [10.5, 7.0],
        looks: [1.0, 0.0],
    };
    let across = seat.across();
    assert!(distance(across, [10.5, 3.0]) < 1e-5, "{across:?}");
}

#[test]
fn the_groups_come_after_everybody_and_move_nobody_of_the_streets() {
    let table = builtin_table();
    let residents = ResidentRules::as_written();
    let mut alone = StreetLife::of(&table, &residents);
    let mut both =
        StreetLife::of(&table, &residents).with_playgrounds(PlayPlan::shipped(), &residents);
    let (people, groups) = (alone.headcount().people, alone.headcount().groups);
    assert_eq!(both.headcount().people, people + 28);
    assert_eq!(both.headcount().groups, groups + 8);
    assert_eq!(both.headcount().dogs, alone.headcount().dogs);
    for clock_s in [0.0, 10.0, 60.0] {
        alone.advance(clock_s);
        both.advance(clock_s);
        for walker in alone.walkers() {
            let id = walker.id;
            assert_eq!(alone.party_of(id), both.party_of(id));
            assert_eq!(alone.moment(id, clock_s), both.moment(id, clock_s));
            assert_eq!(
                alone.foreseen(id, clock_s + 0.5),
                both.foreseen(id, clock_s + 0.5)
            );
        }
        // Avoidance also looks ahead for the visitors who have no street trip.
        for walker in both.walkers().skip(alone.walkers().count()) {
            let ahead = clock_s + 0.5;
            assert_eq!(
                both.foreseen(walker.id, ahead),
                both.moment(walker.id, ahead)
            );
        }
    }
    let ids: BTreeSet<WalkerId> = both.walkers().map(|walker| walker.id).collect();
    assert_eq!(ids.len(), both.walkers().count());
    let parties = alone.parties_among(residents.people).count();
    let by_day: Vec<bool> = both.parties_among(residents.people).collect();
    let by_night: Vec<bool> = both.parties_among(residents.people / 5).collect();
    assert_eq!(by_day[parties..], [true; 8]);
    assert_eq!(by_night[parties..], [false; 8]);
}

/// Of the 60 people that the city counts by default, 54 or 60 are out by day and 12 at night.
#[test]
fn with_the_people_there_are_by_default_all_groups_are_out_by_day_and_none_at_night() {
    let table = builtin_table();
    let residents = ResidentRules::as_written();
    let streets =
        StreetLife::of(&table, &residents).with_playgrounds(PlayPlan::shipped(), &residents);
    let crowding = residents.crowding(table.walkers.ramp_ticks);
    for (phase, people, are_out) in [
        (DayPhase::Dawn, 60, true),
        (DayPhase::Work, 54, true),
        (DayPhase::Commons, 60, true),
        (DayPhase::Night, 12, false),
    ] {
        // Its last tick: by then the number has gone over from the phase before.
        let shown = visible_walkers(&crowding, phase, TICKS_PER_PHASE - 1);
        assert_eq!(shown, people, "{phase:?}");
        let parties: Vec<bool> = streets.parties_among(shown).collect();
        let groups = &parties[parties.len() - 8..];
        assert_eq!(groups, [are_out; 8], "{phase:?}");
    }
}

/// A new city can have another floor there. Measure it again before the name changes.
#[test]
fn every_floor_of_a_groups_own_was_measured_in_the_installed_city() {
    let plan = PlayPlan::shipped();
    let floors: Vec<_> = plan
        .groups
        .iter()
        .filter_map(|group| group.floor.as_ref())
        .collect();
    assert_eq!(floors.len(), 1);
    for floor in floors {
        assert_eq!(floor.measured_on, INSTALLED.folder_in_data);
    }
}

#[test]
fn a_floor_without_a_height_is_refused() {
    let text = include_str!("../../../../../../data/home/playgrounds.ron");
    let broken = text.replace("height_m: 9.65", "height_m: inf");
    assert_ne!(broken, text);
    assert!(matches!(
        PlayPlan::parse(&broken),
        Err(PlayPlanError::Floor { .. })
    ));
}

#[test]
fn everybody_in_the_groups_finds_clothes_unlike_their_companions() {
    let residents = ResidentRules::as_written();
    let streets = StreetLife::of(&builtin_table(), &residents)
        .with_playgrounds(PlayPlan::shipped(), &residents);
    let outfits = ClothesRules::as_written().dress(&streets);
    assert_eq!(outfits.len(), streets.walkers().count());
}

#[test]
fn a_plan_that_cannot_be_played_is_refused() {
    let plan = |children: u8, play: &str| {
        PlayPlan::parse(&format!(
            "(rests_s: (1, 2), rides_s: (1, 2), patience_s: 1, groups: [(name: \"one\", at: (0, 0), \
             children: {children}, plays: [{play}])])"
        ))
    };
    let swing = "Swings([(piece: \"a\", seat: 0, way: [(1, 1)])])";
    let round = |open: &str| {
        format!(
            "Roundabout((piece: \"a\", middle: (5, 0), walk: 2, open: {open}, ways: [[(7, 0)]]))"
        )
    };
    assert!(plan(1, swing).is_ok());
    assert!(plan(1, &round("(-45, 90)")).is_ok());
    assert!(matches!(
        plan(0, swing),
        Err(PlayPlanError::GroupSize { children: 0, .. })
    ));
    assert!(matches!(
        plan(5, swing),
        Err(PlayPlanError::GroupSize { children: 5, .. })
    ));
    assert!(matches!(
        plan(1, "Swings([])"),
        Err(PlayPlanError::CrewSize { crew: 0, .. })
    ));
    assert!(matches!(
        plan(1, "Swings([(piece: \"a\", seat: 0, way: [])])"),
        Err(PlayPlanError::NoWay { .. })
    ));
    // Its gate is east of it, where this one has no room.
    assert!(matches!(
        plan(1, &round("(90, 180)")),
        Err(PlayPlanError::Ring { .. })
    ));
    assert!(matches!(plan(1, "Slide"), Err(PlayPlanError::Syntax(_))));
}

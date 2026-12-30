//! The clock of the lift and of the sliding doors on its way. It knows places by name only; where
//! they are is for `parts.rs`.
//!
//! The lift needs no key. It comes to the rider who stands before one of its doors, and it leaves once
//! they have been in the car for a moment. Whoever has arrived rides again only after they have left
//! the car, so nobody is taken back by standing still.
//!
//! The rider is the player: no way of the city's people leads through the car. For the others the doors
//! open and wait, but they do not call the car away and do not hold a rider back.

/// The approved motion of the lift, 9.5 s from doors to doors.
const DOORS_S: f32 = 0.75;
pub(super) const RIDE_S: f32 = 8.;
/// So long somebody stands in the car before its doors shut.
const BOARDS_S: f32 = 1.5;
/// So long doors stay open once nobody is near them.
const LINGERS_S: f32 = 2.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Landing {
    Street,
    Laboratory,
}

impl Landing {
    pub(super) const BOTH: [Self; 2] = [Self::Street, Self::Laboratory];

    pub(super) fn other(self) -> Self {
        match self {
            Self::Street => Self::Laboratory,
            Self::Laboratory => Self::Street,
        }
    }
}

/// What the lift's doors see in one picture.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Seen {
    /// Anybody before the doors of a landing. By `Landing as usize`, as the next.
    pub(super) near: [bool; 2],
    /// Some of anybody where the leaves shut.
    pub(super) in_doorway: [bool; 2],
    /// The landing at whose doors the rider is.
    pub(super) waits_at: Option<Landing>,
    /// Some of the rider is in the car.
    pub(super) in_car: bool,
}

fn smooth(share: f32) -> f32 {
    share * share * (3. - 2. * share)
}

/// Leaves that slide aside.
#[derive(Clone, Copy, Debug)]
struct Doors {
    /// 0 shut, 1 open.
    slid: f32,
    takes_s: f32,
}

impl Doors {
    fn shut(takes_s: f32) -> Self {
        Self { slid: 0., takes_s }
    }

    fn open_for(&mut self, seconds: f32) {
        self.slid = (self.slid + seconds / self.takes_s).min(1.);
    }

    fn shut_for(&mut self, seconds: f32) {
        self.slid = (self.slid - seconds / self.takes_s).max(0.);
    }

    fn are_shut(self) -> bool {
        self.slid == 0.
    }

    /// The share of their way that the leaves have gone. They start and stop softly.
    fn share(self) -> f32 {
        smooth(self.slid)
    }
}

/// Doors that open for whoever comes near and shut behind them.
#[derive(Clone, Copy, Debug)]
pub(super) struct DoorsForPassers {
    doors: Doors,
    alone_s: f32,
}

impl DoorsForPassers {
    pub(super) fn shut(takes_s: f32) -> Self {
        Self {
            doors: Doors::shut(takes_s),
            alone_s: LINGERS_S,
        }
    }

    pub(super) fn step(&mut self, somebody_is_near: bool, seconds: f32) {
        self.alone_s = if somebody_is_near {
            0.
        } else {
            self.alone_s + seconds
        };
        if self.alone_s < LINGERS_S {
            self.doors.open_for(seconds);
        } else {
            self.doors.shut_for(seconds);
        }
    }

    pub(super) fn share(self) -> f32 {
        self.doors.share()
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Lift {
    /// Where the car stands, or where its ride began.
    at: Landing,
    /// The doors of the car and of the landing where it stands. The other landing's stay shut.
    doors: Doors,
    ridden_s: Option<f32>,
    /// How long nothing has asked for open doors.
    unasked_s: f32,
    /// The rider came with the car and is still in it.
    has_arrived: bool,
}

impl Default for Lift {
    /// As the city's model has it: at the top with shut doors.
    fn default() -> Self {
        Self {
            at: Landing::Street,
            doors: Doors::shut(DOORS_S),
            ridden_s: None,
            unasked_s: LINGERS_S,
            has_arrived: false,
        }
    }
}

impl Lift {
    pub(super) fn step(&mut self, seen: &Seen, seconds: f32) {
        if let Some(ridden_s) = self.ridden_s {
            self.ride_on(ridden_s + seconds, seen);
            return;
        }
        self.has_arrived &= seen.in_car;
        self.move_the_doors(seen, seconds);
        if self.doors.are_shut() && (self.is_boarded(seen) || self.is_called_away(seen)) {
            self.ridden_s = Some(0.);
        }
    }

    fn ride_on(&mut self, ridden_s: f32, seen: &Seen) {
        if ridden_s < RIDE_S {
            self.ridden_s = Some(ridden_s);
            return;
        }
        self.ridden_s = None;
        self.at = self.at.other();
        self.has_arrived = seen.in_car;
    }

    fn is_boarded(&self, seen: &Seen) -> bool {
        seen.in_car && !self.has_arrived
    }

    fn is_called_away(&self, seen: &Seen) -> bool {
        !seen.in_car && seen.waits_at == Some(self.at.other())
    }

    fn move_the_doors(&mut self, seen: &Seen, seconds: f32) {
        let here = self.at as usize;
        let stay_open_s = if seen.in_doorway[here] {
            f32::INFINITY
        } else if self.is_boarded(seen) {
            BOARDS_S
        } else if self.is_called_away(seen) {
            0.
        } else if seen.near[here] || seen.in_car {
            f32::INFINITY
        } else {
            LINGERS_S
        };
        if stay_open_s == f32::INFINITY {
            self.unasked_s = 0.;
        } else {
            self.unasked_s += seconds;
        }
        if self.unasked_s < stay_open_s {
            self.doors.open_for(seconds);
        } else {
            self.doors.shut_for(seconds);
        }
    }

    /// How far down the car is: 0 at the street, 1 at the laboratory.
    pub(super) fn share_down(&self) -> f32 {
        let gone = smooth(self.ridden_s.unwrap_or(0.) / RIDE_S);
        match self.at {
            Landing::Street => gone,
            Landing::Laboratory => 1. - gone,
        }
    }

    /// The share of their way that the doors at `landing` have opened.
    pub(super) fn open_share(&self, landing: Landing) -> f32 {
        if landing == self.at {
            self.doors.share()
        } else {
            0.
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Landing::*, *};

    const PICTURE_S: f32 = 1. / 60.;

    const AWAY: Seen = Seen {
        near: [false; 2],
        in_doorway: [false; 2],
        waits_at: None,
        in_car: false,
    };
    const IN_CAR: Seen = Seen {
        in_car: true,
        ..AWAY
    };

    fn at(landing: Landing) -> [bool; 2] {
        Landing::BOTH.map(|one| one == landing)
    }

    /// The rider, before the doors.
    fn before(landing: Landing) -> Seen {
        Seen {
            near: at(landing),
            waits_at: Some(landing),
            ..AWAY
        }
    }

    /// The rider, half in the car.
    fn in_doorway(landing: Landing) -> Seen {
        Seen {
            in_doorway: at(landing),
            in_car: true,
            ..before(landing)
        }
    }

    fn run(lift: &mut Lift, seen: Seen, seconds: f32) {
        for _ in 0..(seconds / PICTURE_S).round() as usize {
            let was_down = lift.share_down();
            let open = Landing::BOTH.map(|landing| lift.open_share(landing));
            lift.step(&seen, PICTURE_S);
            assert!(
                lift.share_down() == was_down || open == [0., 0.],
                "the car moves with an open door: {lift:?}"
            );
        }
    }

    fn open_at_the_street() -> Lift {
        let mut lift = Lift::default();
        run(&mut lift, before(Street), 1.);
        assert_eq!(lift.open_share(Street), 1.);
        lift
    }

    #[test]
    fn a_lift_that_nobody_wants_stays_shut_at_the_street() {
        let mut lift = Lift::default();
        run(&mut lift, AWAY, 60.);
        assert_eq!((lift.share_down(), lift.open_share(Street)), (0., 0.));
    }

    #[test]
    fn it_takes_a_passenger_down_and_lets_them_out_only_there() {
        let mut lift = open_at_the_street();
        run(&mut lift, in_doorway(Street), 1.);
        run(&mut lift, IN_CAR, 1.);
        assert_eq!(lift.open_share(Street), 1., "they have only just come in");
        run(&mut lift, IN_CAR, 12.);
        assert_eq!(lift.share_down(), 1.);
        assert_eq!(lift.open_share(Laboratory), 1.);
        assert_eq!(lift.open_share(Street), 0.);
    }

    #[test]
    fn whoever_stays_in_the_car_is_not_taken_back_but_whoever_returns_is() {
        let mut lift = open_at_the_street();
        run(&mut lift, IN_CAR, 60.);
        assert_eq!(lift.share_down(), 1.);
        // Half out is not out: whoever lay across the sill is not taken back either.
        run(&mut lift, in_doorway(Laboratory), 1.);
        run(&mut lift, IN_CAR, 12.);
        assert_eq!(lift.share_down(), 1.);
        run(&mut lift, before(Laboratory), 1.);
        run(&mut lift, IN_CAR, 12.);
        assert_eq!(lift.share_down(), 0.);
        assert_eq!(lift.open_share(Street), 1.);
    }

    #[test]
    fn somebody_in_the_doorway_opens_shutting_doors_and_holds_the_car() {
        let mut lift = open_at_the_street();
        run(&mut lift, IN_CAR, BOARDS_S + 0.4);
        let half_shut = lift.open_share(Street);
        assert!(half_shut > 0. && half_shut < 1., "{half_shut}");
        run(&mut lift, in_doorway(Street), 30.);
        assert_eq!((lift.share_down(), lift.open_share(Street)), (0., 1.));
    }

    #[test]
    fn it_comes_empty_to_whoever_waits_at_the_other_landing() {
        let mut lift = open_at_the_street();
        run(&mut lift, before(Laboratory), 10.);
        assert_eq!(lift.share_down(), 1.);
        assert_eq!(lift.open_share(Laboratory), 1.);
        run(&mut lift, AWAY, 10.);
        assert_eq!((lift.share_down(), lift.open_share(Laboratory)), (1., 0.));
    }

    #[test]
    fn a_bystander_holds_the_doors_but_neither_the_rider_nor_the_car() {
        let mut lift = Lift::default();
        let bystander = Seen {
            near: at(Street),
            ..AWAY
        };
        run(&mut lift, bystander, 30.);
        assert_eq!((lift.share_down(), lift.open_share(Street)), (0., 1.));
        let with_a_rider = Seen {
            in_car: true,
            ..bystander
        };
        run(&mut lift, with_a_rider, 12.);
        assert_eq!(lift.share_down(), 1.);
        run(&mut lift, bystander, 30.);
        assert_eq!(lift.share_down(), 1., "who never rides calls nothing");
        let below = Seen {
            near: [true; 2],
            ..before(Laboratory)
        };
        run(&mut lift, below, 2.);
        assert_eq!(lift.open_share(Laboratory), 1.);
    }

    #[test]
    fn a_bystander_at_the_open_doors_lets_the_car_go_to_the_rider() {
        let mut lift = open_at_the_street();
        let both = Seen {
            near: [true; 2],
            ..before(Laboratory)
        };
        run(&mut lift, both, 12.);
        assert_eq!(lift.share_down(), 1.);
        assert_eq!(lift.open_share(Laboratory), 1.);
    }

    #[test]
    fn a_bystander_in_the_doorway_holds_a_car_with_a_rider_in_it() {
        let mut lift = open_at_the_street();
        let crossed = Seen {
            in_doorway: at(Street),
            ..IN_CAR
        };
        run(&mut lift, crossed, 30.);
        assert_eq!((lift.share_down(), lift.open_share(Street)), (0., 1.));
        run(&mut lift, IN_CAR, 12.);
        assert_eq!(lift.share_down(), 1.);
    }

    #[test]
    fn a_ride_that_its_passenger_gives_up_ends_at_the_landing() {
        let mut lift = open_at_the_street();
        run(&mut lift, IN_CAR, 5.);
        assert!(lift.share_down() > 0. && lift.share_down() < 1.);
        run(&mut lift, AWAY, 10.);
        assert_eq!((lift.share_down(), lift.open_share(Laboratory)), (1., 0.));
    }

    #[test]
    fn a_held_clock_holds_the_car() {
        let mut lift = open_at_the_street();
        run(&mut lift, IN_CAR, 5.);
        let held = lift.share_down();
        for _ in 0..100 {
            lift.step(&IN_CAR, 0.);
        }
        assert_eq!(lift.share_down(), held);
    }

    #[test]
    fn the_ride_is_the_same_at_every_frame_rate() {
        for hz in [20., 60., 144.] {
            let mut lift = Lift {
                ridden_s: Some(0.),
                ..Lift::default()
            };
            for _ in 0..(3. * hz) as usize {
                lift.step(&IN_CAR, 1. / hz);
            }
            let wanted = smooth(3. / RIDE_S);
            assert!((lift.share_down() - wanted).abs() < 1e-4, "{hz}: {lift:?}");
        }
    }

    #[test]
    fn doors_for_passers_wait_a_moment_before_they_shut() {
        let mut doors = DoorsForPassers::shut(1.);
        doors.step(false, 5.);
        assert_eq!(doors.share(), 0.);
        doors.step(true, 1.);
        doors.step(false, 1.);
        assert_eq!(doors.share(), 1.);
        doors.step(false, 1.);
        assert_eq!(doors.share(), 0.);
    }
}

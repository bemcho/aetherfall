//! The clock of the house's great gate. It opens by itself when the walker comes near and shuts
//! once they have been away for a moment. It never stops a body: only the frame is solid.

/// How near the walker comes, in real metres, before the gate opens.
const OPENS_WITHIN_M: f32 = 5.;
/// Farther away than this they have left it. Between the two the gate goes on as it was.
const LEFT_BEYOND_M: f32 = 6.;
const WAITS_S: f32 = 2.;
const SWING_S: f32 = 1.5;
/// Inwards, round each leaf's hinge.
const WIDE_OPEN_DEG: f32 = 88.;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Gate {
    /// 0 shut, 1 wide open.
    swung: f32,
    opening: bool,
    away_s: f32,
}

impl Gate {
    pub(super) fn step(&mut self, walker_m: f32, seconds: f32) {
        if walker_m <= OPENS_WITHIN_M {
            self.opening = true;
        }
        if walker_m > LEFT_BEYOND_M {
            self.away_s += seconds;
            self.opening &= self.away_s < WAITS_S;
        } else {
            self.away_s = 0.;
        }
        let way = if self.opening { seconds } else { -seconds };
        self.swung = (self.swung + way / SWING_S).clamp(0., 1.);
    }

    pub(super) fn is_shut(self) -> bool {
        self.swung == 0.
    }

    /// How far each leaf is turned. It starts and stops softly.
    pub(super) fn turn_rad(self) -> f32 {
        let soft = self.swung * self.swung * (3. - 2. * self.swung);
        soft * WIDE_OPEN_DEG.to_radians()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Twenty pictures a second, for `seconds`.
    fn stand(gate: &mut Gate, walker_m: f32, seconds: f32) {
        for _ in 0..(seconds * 20.).round() as u32 {
            gate.step(walker_m, 0.05);
        }
    }

    fn open() -> Gate {
        let mut gate = Gate::default();
        stand(&mut gate, 4., 2.);
        gate
    }

    #[test]
    fn it_stays_shut_for_somebody_who_only_passes() {
        let mut gate = Gate::default();
        stand(&mut gate, 5.5, 60.);
        assert!(gate.is_shut());
        assert_eq!(gate.turn_rad(), 0.);
    }

    #[test]
    fn it_is_wide_open_before_a_walker_from_five_metres_arrives() {
        let mut gate = Gate::default();
        let (mut away_m, walk_m_s) = (5., 1.4);
        while away_m > 1.5 {
            away_m -= walk_m_s * 0.05;
            gate.step(away_m, 0.05);
        }
        assert_eq!(gate.turn_rad(), WIDE_OPEN_DEG.to_radians());
    }

    #[test]
    fn it_waits_two_seconds_before_it_shuts() {
        let mut gate = open();
        stand(&mut gate, 6.5, 1.9);
        assert_eq!(gate.turn_rad(), WIDE_OPEN_DEG.to_radians());
        stand(&mut gate, 6.5, 0.2 + SWING_S);
        assert!(gate.is_shut());
    }

    #[test]
    fn it_stays_open_between_the_two_distances() {
        let mut gate = open();
        stand(&mut gate, 5.5, 60.);
        assert_eq!(gate.turn_rad(), WIDE_OPEN_DEG.to_radians());
    }

    #[test]
    fn it_opens_again_while_it_shuts() {
        let mut gate = open();
        stand(&mut gate, 7., 2.5);
        let half = gate.turn_rad();
        assert!(half > 0. && half < WIDE_OPEN_DEG.to_radians());
        stand(&mut gate, 4., 0.1);
        assert!(gate.turn_rad() > half);
    }

    #[test]
    fn a_step_back_and_forth_does_not_add_up_to_an_absence() {
        let mut gate = open();
        for _ in 0..10 {
            stand(&mut gate, 6.5, 1.);
            stand(&mut gate, 5.5, 0.1);
        }
        assert_eq!(gate.turn_rad(), WIDE_OPEN_DEG.to_radians());
    }
}

//! Leaves that slide aside, and doors of them that open for whoever comes near.

/// So long doors stay open once nobody is near them.
pub(super) const LINGERS_S: f32 = 2.;

pub(super) fn smooth(share: f32) -> f32 {
    share * share * (3. - 2. * share)
}

/// Leaves that slide aside.
#[derive(Clone, Copy, Debug)]
pub(super) struct Doors {
    /// 0 shut, 1 open.
    slid: f32,
    takes_s: f32,
}

impl Doors {
    pub(super) fn shut(takes_s: f32) -> Self {
        Self { slid: 0., takes_s }
    }

    pub(super) fn open_for(&mut self, seconds: f32) {
        self.slid = (self.slid + seconds / self.takes_s).min(1.);
    }

    pub(super) fn shut_for(&mut self, seconds: f32) {
        self.slid = (self.slid - seconds / self.takes_s).max(0.);
    }

    pub(super) fn are_shut(self) -> bool {
        self.slid == 0.
    }

    /// The share of their way that the leaves have gone. They start and stop softly.
    pub(super) fn share(self) -> f32 {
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

#[cfg(test)]
mod tests {
    use super::*;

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

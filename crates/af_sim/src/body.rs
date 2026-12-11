//! Hit points of structures. Capped bodies lose them through a pending pool (architecture 3.7).

use crate::{MilliHp, Seat, data::CapRules};

/// Not `Copy`: a body is mutable match state, so a copy would be a stale snapshot.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Body {
    pub hp: MilliHp,
    pub max_hp: MilliHp,
    pub pending: MilliHp,
    pub capped: bool,
    pub last_hit_by: Option<Seat>,
}

impl Body {
    pub fn new(max_hp: MilliHp, capped: bool) -> Body {
        Body {
            hp: max_hp,
            max_hp,
            pending: 0,
            capped,
            last_hit_by: None,
        }
    }

    /// A capped body takes the damage into `pending`, where what the pool cannot hold is lost.
    /// An uncapped one loses it from `hp` at once. A living body records the attacker even when
    /// the damage is zero or the pool is full. Dead bodies and negative damage are ignored.
    pub fn hit(&mut self, damage: MilliHp, by: Seat, caps: &CapRules) {
        if !self.alive() || damage < 0 {
            return;
        }
        self.last_hit_by = Some(by);
        if self.capped {
            self.pending = self.pending.saturating_add(damage).min(caps.pool());
        } else {
            self.hp = (self.hp - damage).max(0);
        }
    }

    /// Once per tick: moves at most the cap per tick from `pending` to `hp`. A body that dies
    /// drops what was still pending.
    pub fn drain(&mut self, caps: &CapRules) {
        let moved = self.pending.min(caps.per_tick()).min(self.hp);
        self.hp -= moved;
        self.pending -= moved;
        if !self.alive() {
            self.pending = 0;
        }
    }

    pub fn alive(&self) -> bool {
        self.hp > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{data::CapRules, data::GameData, hp};

    fn caps() -> CapRules {
        GameData::builtin().balance.caps
    }

    #[test] // Req 9, Req 11: 40 HP/s is 2,000 milli-HP per tick
    fn a_capped_body_loses_at_most_40_hp_per_second() {
        let mut b = Body::new(hp(1600), true);
        b.hit(hp(100), Seat::West, &caps());
        assert_eq!((b.hp, b.pending), (hp(1600), hp(100)));
        for _ in 0..20 {
            b.drain(&caps());
        }
        assert_eq!((b.hp, b.pending), (hp(1560), hp(60)));
    }

    #[test] // canon 6 L531, E69: the pool holds 4 s of the cap and the overflow is lost
    fn the_pool_holds_160_hp_and_loses_the_rest() {
        let mut b = Body::new(hp(1600), true);
        b.hit(hp(10_000), Seat::West, &caps());
        assert_eq!(b.pending, hp(160));
        for _ in 0..200 {
            b.drain(&caps());
        }
        assert_eq!((b.hp, b.pending), (hp(1440), 0));
    }

    #[test] // Req 41: 1,600 HP takes 40 s, a 1,200 HP Pylon 30 s
    fn sixteen_hundred_hp_under_constant_fire_takes_800_ticks() {
        let mut b = Body::new(hp(1600), true);
        let mut ticks = 0;
        while b.alive() {
            b.hit(hp(42), Seat::East, &caps());
            b.drain(&caps());
            ticks += 1;
        }
        assert_eq!(ticks, 800);
        assert_eq!((b.hp, b.pending), (0, 0));
    }

    #[test]
    fn an_uncapped_body_takes_the_hit_at_once_and_stops_at_zero() {
        let mut b = Body::new(hp(400), false);
        b.hit(hp(450), Seat::West, &caps());
        assert_eq!((b.hp, b.pending, b.alive()), (0, 0, false));
    }

    #[test] // Review Focus 2
    fn a_hit_on_a_dead_body_changes_nothing() {
        let mut b = Body::new(hp(10), false);
        b.hit(hp(10), Seat::West, &caps());
        let before = b.clone();
        b.hit(hp(50), Seat::East, &caps());
        assert_eq!(b, before);
        assert_eq!(b.last_hit_by, Some(Seat::West));
    }

    #[test]
    fn a_negative_hit_changes_nothing() {
        let mut b = Body::new(hp(100), true);
        b.hit(-5_000, Seat::West, &caps());
        assert_eq!(b, Body::new(hp(100), true));
    }

    #[test]
    fn a_zero_damage_hit_updates_attribution_without_changing_the_pending_damage() {
        let caps = caps();
        let mut b = Body::new(hp(100), true);
        b.hit(hp(10), Seat::West, &caps);
        b.hit(0, Seat::East, &caps);
        assert_eq!((b.hp, b.pending), (hp(100), hp(10)));
        assert_eq!(b.last_hit_by, Some(Seat::East));
    }

    #[test]
    fn a_maximum_hit_on_a_nonempty_pool_caps_without_overflow() {
        let caps = caps();
        let mut b = Body::new(hp(100), true);
        b.hit(hp(10), Seat::West, &caps);
        b.hit(i64::MAX, Seat::East, &caps);
        assert_eq!((b.hp, b.pending), (hp(100), caps.pool()));
        assert_eq!(b.last_hit_by, Some(Seat::East));
    }
}

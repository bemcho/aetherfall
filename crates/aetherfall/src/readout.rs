//! Player-facing squad status and alert timing.

use af_sim::{
    Cover, Squad, Target,
    data::{SuppressionRules, UnitDef},
};
use bevy::prelude::Resource;

pub struct Readout {
    pub health: f32,
    pub suppression: f32,
    pub pinned: bool,
    pub cover: Cover,
}

pub fn readout(squad: &Squad, unit: &UnitDef, cover: Cover, rules: &SuppressionRules) -> Readout {
    let max_hp = i64::from(unit.soldier_hp) * i64::from(unit.soldiers) * 1_000;
    let pinned_at = i64::from(rules.pinned_at) * 1_000;
    Readout {
        health: (squad.hp as f32 / max_hp as f32).clamp(0.0, 1.0),
        suppression: (squad.suppression as f32 / (i64::from(rules.max) * 1_000) as f32)
            .clamp(0.0, 1.0),
        pinned: squad.suppression >= pinned_at,
        cover,
    }
}

pub const PING_REPEAT_S: f32 = 5.0;
pub const PING_SHOWN_S: f32 = 3.0;

#[derive(Resource, Default)]
pub struct PingLog(Vec<(Target, f32)>);

impl PingLog {
    pub fn should_ping(&mut self, what: Target, now_s: f32) -> bool {
        if let Some((_, last)) = self.0.iter_mut().find(|(target, _)| *target == what) {
            if now_s - *last < PING_REPEAT_S {
                return false;
            }
            *last = now_s;
        } else {
            self.0.push((what, now_s));
        }
        true
    }
}

pub fn clamp_to_view(at: [f32; 2], view: [f32; 2], margin: f32) -> [f32; 2] {
    std::array::from_fn(|axis| {
        let extent = view[axis];
        // Center the ping on any axis that cannot fit both insets.
        if extent <= 2.0 * margin {
            extent * 0.5
        } else {
            at[axis].clamp(margin, extent - margin)
        }
    })
}

#[cfg(test)]
mod tests {
    use af_sim::{
        Cover, IslandId, Layer, Order, Place, Seat, Squad, SquadId, Target, data::GameData,
    };

    use super::*;

    fn squad(data: &GameData) -> Squad {
        Squad {
            id: SquadId(1),
            seat: Seat::West,
            unit: data.unit_named("Bulwark Squad").unwrap(),
            hp: 700_000,
            place: Place::Ground {
                island: IslandId(0),
                layer: Layer::Deck,
                pos: af_sim::Pos2 { x: 0, y: 0 },
            },
            order: Order::Idle,
            step_carry: 0,
            still_ticks: 0,
            accumulator: 0,
            suppression: 0,
            last_fired_on: 0,
            target: None,
        }
    }

    #[test]
    fn a_readout_follows_the_pool_and_the_meter() {
        let data = GameData::builtin();
        let unit = data.unit(data.unit_named("Bulwark Squad").unwrap());
        let mut squad = squad(&data);
        let rules = &data.balance.suppression;

        let full = readout(&squad, unit, Cover::High, rules);
        assert_eq!(full.health, 1.0);
        assert_eq!(full.cover, Cover::High);

        squad.hp = 560_000;
        squad.suppression = 50_000;
        let damaged = readout(&squad, unit, Cover::Low, rules);
        assert_eq!(damaged.health, 0.8);
        assert_eq!(damaged.suppression, 0.5);
        assert!(damaged.pinned);
        assert_eq!(damaged.cover, Cover::Low);

        squad.hp = 560_001;
        squad.suppression = 49_999;
        let just_above = readout(&squad, unit, Cover::None, rules);
        assert!(!just_above.pinned);
    }

    #[test]
    fn one_ping_per_target_in_five_seconds() {
        let mut log = PingLog::default();
        let (a, b) = (Target::Squad(SquadId(1)), Target::Squad(SquadId(2)));
        assert!(log.should_ping(a, 0.0));
        assert!(!log.should_ping(a, 4.9));
        assert!(log.should_ping(b, 1.0));
        assert!(log.should_ping(a, 5.0));
    }

    #[test]
    fn an_off_screen_ping_is_clamped_to_the_edge() {
        assert_eq!(
            clamp_to_view([-50.0, 300.0], [1280.0, 720.0], 12.0),
            [12.0, 300.0]
        );
        assert_eq!(
            clamp_to_view([640.0, 900.0], [1280.0, 720.0], 12.0),
            [640.0, 708.0]
        );
        assert_eq!(
            clamp_to_view([640.0, 360.0], [1280.0, 720.0], 12.0),
            [640.0, 360.0]
        );
    }

    #[test]
    fn a_ping_is_centered_on_axes_too_small_for_two_insets() {
        let point = [-50.0, 900.0];
        assert_eq!(clamp_to_view(point, [16.0, 720.0], 12.0), [8.0, 708.0]);
        assert_eq!(clamp_to_view(point, [1280.0, 16.0], 12.0), [12.0, 8.0]);
        assert_eq!(clamp_to_view(point, [24.0, 24.0], 12.0), [12.0, 12.0]);
    }
}

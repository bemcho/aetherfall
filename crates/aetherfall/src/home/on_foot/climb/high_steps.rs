//! Automatic steps only lead onto a tread. A rail, a gap behind it or a
//! surface too short to hold both boots still needs an explicit jump.
use super::super::{figure::FIGURE_CYCLE_M, ragdoll::Skin, walker::Walker};
use super::*;

impl Climb {
    pub(in super::super) fn walk_up(
        walker: &Walker,
        direction: Vec2,
        solid: &impl Footing,
        rules: &WalkRules,
    ) -> Option<Self> {
        let direction = direction.try_normalize()?;
        let stone = solid.climbing_stone()?;
        let from = walker.feet;
        let m = |v| rules.scale.metres(v);
        let stand = rules.limits();
        let body = rules.body();
        // Keep a regular stride on the cheap path. Do not query all the
        // possible crossing heights until an edge stands above the boot.
        let ahead = direction * m(rules.climb.reach_m);
        let probe = from + Vec3::Y * stand.up_m;
        let along = ahead.extend(0.).xzy();
        let above = from + Vec3::Y * m(rules.climb.auto_step_m + 0.03);
        // Open ground is no refusal: this is asked on every step of a walk.
        if stone.ball_way(probe, probe + along, m(0.005)) >= 1. {
            return None;
        }
        if stone.ball_way(above, above + along, m(0.005)) < 1. {
            return refuse(|| Refusal::TallerThanAStep);
        }
        if !stone.step(from, ahead, body, stand).blocked {
            return refuse(|| Refusal::NotStoppedByIt);
        }
        let over = stone
            .over(
                from,
                ahead,
                body,
                OverLimits {
                    lowest_m: stand.up_m * 0.65,
                    highest_m: m(rules.climb.auto_step_m),
                    bent_m: body.height_m,
                    thickest_m: m(0.20),
                    deepest_m: 0.,
                    stand,
                },
            )
            .or_else(|| refuse(|| Refusal::NoStepOver))?;
        let height = over.landing.y - from.y;
        let forward = (over.landing - over.start).with_y(0.).try_normalize()?;
        if height <= stand.up_m
            || (rules.scale.real(height) * 1000.).round() > rules.climb.auto_step_m * 1000.
        {
            return refuse(|| Refusal::StepHeight {
                rise_m: rules.scale.real(height),
            });
        }
        let over_the_top = (over.top.y - over.landing.y).abs();
        if over_the_top > m(FIT_M) {
            return refuse(|| Refusal::UnevenStepTop {
                by_m: rules.scale.real(over_the_top),
            });
        }
        let uneven = (over.start.y - from.y).abs();
        if uneven > m(FIT_M) {
            return refuse(|| Refusal::StartNotLevel {
                by_m: rules.scale.real(uneven),
            });
        }
        if direction.dot(forward.xz()) < 0.85 {
            return refuse(|| Refusal::NotSquareToStep {
                dot: direction.dot(forward.xz()),
            });
        }
        // On a high ledge the fitted palm and heel can take the load. Use
        // exactly the Space path when there is room for the entire clip.
        if height >= m(LOWEST_FIT_M)
            && let Some(path) = Self::fit(from, over, stone, rules)
            && !path.drops(rules)
            && path.free(solid, rules)
            && path.proven(stone, rules)
        {
            return Some(path);
        }
        let step = Self::onto_tread(walker, over, forward, stone, rules)?;
        (step.free(solid, rules) && step.proven(stone, rules)).then_some(step)
    }

    fn onto_tread(
        walker: &Walker,
        over: Over,
        forward: Vec3,
        stone: &Stone,
        rules: &WalkRules,
    ) -> Option<Self> {
        let m = |v| rules.scale.metres(v);
        let landing = over.landing;
        let side = Vec3::Y.cross(forward);
        // Heel, toe and both sides of the stance must share real, dry stone.
        // A low fence under a capsule is not a tread.
        for across in [-0.17, 0., 0.17] {
            for along in [-0.22, 0., 0.22] {
                let p = landing + side * m(across) + forward * m(along);
                let held = stone
                    .floor(p, m(FIT_M), m(FIT_M))
                    .is_some_and(|(y, normal)| {
                        normal.y >= rules.limits().steepest_rad.cos()
                            && !stone.is_in_deep_water(p.with_y(y), rules.limits())
                    });
                if !require(held, || Refusal::TreadHold {
                    across_m: across,
                    along_m: along,
                    found: stone
                        .floor(p, m(0.3), m(0.3))
                        .map(|(y, normal)| (rules.scale.real(y - p.y), normal.y)),
                }) {
                    return None;
                }
            }
        }
        let from = walker.feet;
        let start = over.start - forward * m(0.02);
        let reach = rules.scale.real((landing - start).dot(forward));
        if !(0.5..=0.88).contains(&reach) {
            return refuse(|| Refusal::TreadReach { reach_m: reach });
        }
        let rise = rules.scale.real(landing.y - from.y);
        Some(Self {
            from,
            takeoff: start,
            start,
            exit: landing,
            landing,
            forward,
            approach_s: rules.scale.real(from.distance(start)) / rules.walk_m_s,
            rise_s: 0.22 + rise / rules.climb.rise_m_s,
            elapsed_s: 0.,
            waiting_s: 0.,
            down_m_s: 0.,
            landed_s: None,
            grip: None,
            lead_foot: Some(usize::from(
                (walker.walked_m / FIGURE_CYCLE_M).fract() >= 0.5,
            )),
        })
    }

    /// The collision capsule moves up, then over. The visible hips pass over
    /// the planted knee in one curve and never instantly gain the step height.
    pub(super) fn step_position(&self) -> Vec3 {
        let t = self.phase();
        let along = smooth((t - 0.16) / 0.84);
        let lift = smooth((t - 0.22) / 0.66);
        self.start
            .lerp(self.exit, along)
            .with_y(self.start.y.lerp(self.exit.y, lift))
    }

    pub(in super::super) fn plant_step(
        &self,
        skin: &Skin,
        clip: &mut [Transform],
        rules: &WalkRules,
    ) {
        let Some(lead) = self.lead_foot else {
            return;
        };
        let t = self.phase();
        let weight = smooth(t / 0.16) * smooth((1. - t) / 0.14);
        if weight <= 0. {
            return;
        }
        let to_actor = |point: Vec3| {
            let d = point - self.start;
            Vec3::new(
                0.,
                rules.scale.real(d.y),
                rules.scale.real(d.dot(self.forward)),
            )
        };
        let held = to_actor(self.step_position());
        let exit = to_actor(self.exit);
        let steps = [0, 1].map(|i| {
            // Raise each boot before swinging it across the stone. The
            // opposite foot follows only once the lead heel has taken weight.
            let (lift, across) = if i == lead {
                (smooth(t / 0.20), smooth((t - 0.14) / 0.24))
            } else {
                (smooth((t - 0.33) / 0.31), smooth((t - 0.54) / 0.34))
            };
            let rise = exit.y * lift + 0.07 * (std::f32::consts::PI * across).sin();
            let forward = if i == lead { exit.z - 0.10 } else { exit.z };
            let side = if i == 0 { 0.10 } else { -0.10 };
            Vec3::new(side, rise, forward * across) - held
        });
        skin.on_tread(clip, steps, weight, exit.y);
    }
}

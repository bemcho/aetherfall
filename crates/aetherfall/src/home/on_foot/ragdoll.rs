//! Home's temporary player body. The walk owns the feet until a physical fall starts.
//! Only the displayed bones cross into the private metre-scale solver.
mod anatomy;
mod body;
mod braking;
mod catch;
mod drive;
mod hands;
mod load;
mod low;
mod motion;
mod recovery;
mod scene;
mod terrain;
#[cfg(test)]
mod tests;

use std::sync::LazyLock;

use bevy::{app::AnimationSystems, prelude::*};
use gt_collision::Support;
use serde::Deserialize;

use super::{
    Footing, OnFoot, Stone, WalkRules, Walker, eye,
    walker::{Posture, direction_of, heading},
};

pub(super) use body::Skin;
pub(super) use hands::Lips;
pub(super) use motion::MotionSource;

#[derive(Clone, Copy, Default)]
pub(super) struct ContactPhase {
    pub(super) idle: f32,
    pub(super) jump: f32,
    pub(super) phase: f32,
    pub(super) moving: f32,
    pub(super) prone: f32,
    pub(super) crouch: f32,
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

#[derive(Deserialize)]
struct Rules {
    mass_kg: f32,
    leg_spring_n_m: f32,
    max_squat_m: f32,
    brake_share: f32,
    brake_m_s2: f32,
    brace_step_m: f32,
    brake_sink_m: f32,
    idle_foot_spacing_m: f32,
    fall_from_m: f32,
    look_ahead_s: f32,
    catch_m: f32,
    catch_s: f32,
    brace_s: f32,
    settle_s: f32,
    rise_s: f32,
    shove_ns: f32,
    trunk_nm: f32,
    limb_nm: f32,
    extremity_nm: f32,
    stiffness: f32,
    damping: f32,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    ron::from_str(include_str!("../../../../../data/home/ragdoll.ron"))
        .expect("built-in on-foot body settings")
});

pub(super) fn add(app: &mut App) {
    app.init_non_send::<scene::Stage>().add_systems(
        PostUpdate,
        scene::pose
            .after(AnimationSystems)
            .before(TransformSystems::Propagate)
            .before(eye::place),
    );
}

#[derive(Clone, Copy, Debug)]
struct Launch {
    // In real metres per second. Safe is a world-space fallback for water or a missing tile.
    velocity: Vec3,
    safe: Vec3,
    shove: Vec3,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Balance {
    pub(super) climbing: super::climb_mode::ClimbInput,
    pub(super) reach: super::climb::ArmReach,
    pub(super) forward_held: bool,
    /// The key itself, also where it does not lead forward.
    pub(super) w_is_down: bool,
    /// Where the direction keys lead in this picture, on (x, z). Zero without one.
    pub(super) heading: Vec2,
    pub(super) ready: bool,
    pressed: bool,
    held: bool,
    physical: bool,
    launch: Option<Launch>,
    // The correction left in the trunk, in world (east, south) coordinates.
    lean: Vec2,
    lean_rate: Vec2,
    lower_m: f32,
    lowering_m_s: f32,
    lead_foot: usize,
    brake: Option<braking::Stop>,
    catch: Vec2,
    brace: Option<catch::Brace>,
    pub(super) impact: Option<(Vec3, f32)>,
}

impl Balance {
    pub(super) fn down(self) -> bool {
        self.physical
    }

    pub(super) fn read(&mut self, pressed: bool, held: bool) {
        self.pressed = pressed;
        self.held = held;
    }

    fn start(&mut self, launch: Launch) {
        self.brake = None;
        self.launch = Some(launch);
        self.physical = true;
        self.catch = Vec2::ZERO;
        self.impact = None;
    }

    fn finish(&mut self) {
        *self = Self {
            ready: self.ready,
            reach: self.reach,
            ..default()
        };
    }
}

/// A clear landing is the walker's. Hand a failed plant to physics while the sweep
/// still has its incoming velocity. The prediction never moves the actor.
fn begin(walker: &mut Walker, solid: &impl Footing, rules: &WalkRules, dt: f32) -> bool {
    let pressed = std::mem::take(&mut walker.balance.pressed);
    if walker.balance.down() {
        return true;
    }
    if !walker.balance.ready || dt <= 0. {
        return false;
    }
    let (vy, safe) = match walker.posture {
        Posture::Standing | Posture::Crouched if pressed => (0., walker.feet),
        Posture::InTheAir(jump) => {
            if !pressed {
                if jump.rises_m_s > -3. || jump.then_rolls.is_some() {
                    return false;
                }
                let unit = rules.scale.metres(1.);
                let Some(end) = solid.step_in_air(
                    walker.feet,
                    walker.velocity_m_s.extend(jump.rises_m_s).xzy() * unit,
                    rules.jump.gravity_m_s2() * unit,
                    RULES.look_ahead_s.max(dt),
                    rules.body(),
                    rules.limits(),
                ) else {
                    return false;
                };
                let depth = (jump.descent_m(end.feet, rules) * 1000.).round() / 1000.;
                if !matches!(end.support, Support::Floor { .. })
                    || !(RULES.fall_from_m..rules.jump.roll_from_m).contains(&depth)
                    || solid.is_in_deep_water(end.feet, rules.limits())
                    || catch::can_plant(walker, solid, rules, end.feet)
                {
                    return false;
                }
            }
            (jump.rises_m_s, jump.from)
        }
        // A roll, climb or crawl has its own clearance contract.
        _ => return false,
    };
    walker.balance.start(Launch {
        velocity: walker.velocity_m_s.extend(vy).xzy(),
        safe,
        shove: Vec3::ZERO,
    });
    true
}

pub(super) fn takes_over(walk: &mut OnFoot, solid: &impl Footing, dt: f32) -> bool {
    let w = &mut walk.walker;
    let shoved = w.balance.pressed && walk.steering.runs;
    if walk.steering.rolls.is_some() && !w.balance.pressed && !w.balance.down() {
        return false;
    }
    let sign = if walk.steering.right < 0. { -1. } else { 1. };
    let impulse = direction_of(w.facing).perp() * (sign * RULES.shove_ns);
    if shoved
        && w.balance.ready
        && !w.balance.down()
        && w.posture == Posture::Standing
        && w.velocity_m_s.length() <= walk.rules.walk_m_s
    {
        let landing = catch::landing(w, solid, &walk.rules, impulse);
        if !matches!(landing, catch::Landing::Fall) {
            let b = &mut w.balance;
            b.lean = impulse / RULES.mass_kg * 0.52;
            b.lowering_m_s = 1.65;
            b.pressed = false;
            match landing {
                catch::Landing::Step(distance) => b.catch = distance / RULES.catch_s,
                catch::Landing::Palm(at) => b.brace = Some(catch::Brace { at, age: 0. }),
                catch::Landing::Fall => unreachable!(),
            }
            return false;
        }
    }
    if !begin(w, solid, &walk.rules, dt) {
        return false;
    }
    if let Some(launch) = &mut w.balance.launch
        && shoved
    {
        launch.shove = impulse.extend(0.).xzy();
    }
    walk.moving = false;
    w.flown_up_m = 0.;
    true
}

/// The walk still decides every accepted step. Stopping, turning and landing briefly load
/// the stance leg. A counter-step can take up the residual motion on a clear tread.
pub(super) fn react(walk: &mut OnFoot, before: Walker, solid: &impl Footing, seconds: f32) {
    let w = &mut walk.walker;
    let dt = seconds.min(0.25);
    if !w.balance.ready || dt <= 0. {
        return;
    }
    let b = &mut w.balance;
    if let Some(brace) = &mut b.brace {
        brace.age += dt;
        if brace.age >= RULES.brace_s {
            b.brace = None;
        }
    }
    if w.posture != Posture::Standing {
        b.unload();
        b.catch = Vec2::ZERO;
        b.brace = None;
        return;
    }
    let lost = before.velocity_m_s - w.velocity_m_s;
    let mut impact = 0.;
    if let Posture::InTheAir(jump) = before.posture {
        // The ground sweep has already cancelled the normal speed. Reconstruct
        // only its last, airborne interval, including a partial landing frame.
        let descent = walk.rules.scale.real(before.feet.y - w.feet.y);
        let speed = (jump.rises_m_s.min(0.).powi(2)
            + 2. * walk.rules.jump.gravity_m_s2() * descent)
            .max(0.)
            .sqrt();
        let unit = walk.rules.scale.metres(1.);
        let normal = solid
            .climbing_stone()
            .and_then(|stone| stone.floor(w.feet, 0.04 * unit, 0.06 * unit))
            .map_or(Vec3::Y, |(_, n)| n);
        let incoming = before.velocity_m_s.extend(-speed).xzy();
        impact = (-normal.dot(incoming)).max(0.);
        let drop = jump.descent_m(w.feet, &walk.rules);
        if drop > 0.85 {
            b.catch = w.velocity_m_s.clamp_length_max(1.) * (RULES.catch_m / RULES.catch_s);
        }
    }
    b.absorb(lost, impact, RULES.mass_kg, dt);
    if b.catch.length_squared() < 1e-4 {
        return;
    }
    let keys = heading(walk.steering, walk.eye.way_yaw());
    let oppose = (-keys.dot(b.catch.normalize_or_zero())).max(0.);
    let shrink = (-dt * (1. + 2. * oppose) / RULES.catch_s).exp();
    let along = b.catch * ((1. - shrink) * RULES.catch_s / (1. + 2. * oppose));
    b.catch *= shrink;
    let step = solid.step(
        w.feet,
        along * walk.rules.scale.metres(1.),
        walk.rules.body(),
        walk.rules.limits(),
    );
    if !step.blocked && !solid.is_in_deep_water(step.feet, walk.rules.limits()) {
        w.walked_m += walk.rules.scale.real((step.feet - w.feet).xz().length());
        w.feet = step.feet;
    } else {
        b.catch = Vec2::ZERO;
    }
}

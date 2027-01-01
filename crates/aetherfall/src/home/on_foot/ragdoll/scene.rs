//! A private fixed-rate Avian world. Advancing Home's shared Fixed clock would also
//! advance the battle and calendar. Nothing in this world belongs to a saved Month.
use std::time::Duration;

use avian3d::prelude::*;
use bevy::{ecs::system::SystemParam, prelude::*, time::TimeUpdateStrategy};
use gt_ragdoll::RiseStep;

use super::super::{
    Footing, HomeLook, People,
    fixtures::{MovingBox, MovingSolids},
    people::Post,
    roll::MELT_S,
    rooms::House,
    walker::Posture,
};
use super::{
    Launch, Lips, OnFoot, Skin, Stone,
    body::Body,
    drive::Drive,
    heading,
    load::SINK_M_S,
    recovery::Recovery,
    terrain::{Street, Terrain},
};

// At 7 m/s one control tick takes a boot through more than its radius.
// Refresh contacts in between, instead of revisiting the same stale contacts
// in more solver substeps. Only this small world uses the faster clock.
const CONTACTS_PER_STEP: u32 = 3;
const CONTACT_TICK: Duration = Duration::from_nanos(2_777_778);
const STEP: f32 = 1. / 120.;

#[derive(Default)]
pub(in super::super) struct Stage {
    player: Option<Entity>,
    previous: Option<Vec<Transform>>,
    release: Option<Release>,
    fall: Option<Fall>,
    /// Where the last climb put the walker down, until it moves from there.
    climbed_to: Option<Vec3>,
    /// How far the hips are down for a boot over lower stone.
    sunk_m: f32,
}

/// A low grip can be only a few centimetres off the floor. Keep the
/// last displayed hand targets until the fingers have withdrawn, even
/// if the walker lands first. The released hands move with the actor.
struct Release {
    lip: Lips,
    held: f32,
    age_s: f32,
}

#[cfg(test)]
impl Stage {
    pub(super) fn has_player(&self) -> bool {
        self.player.is_some() || self.fall.is_some()
    }

    pub(super) fn active_fall(&self) -> Option<&Fall> {
        self.fall.as_ref()
    }
}

pub(super) struct Fall {
    pub app: App,
    pub body: Body,
    pub drive: Drive,
    pub terrain: Terrain,
    /// What moves in the city round the body.
    moving: Vec<Entity>,
    recovery: Recovery,
    safe: Vec3,
    left: f32,
    age: f32,
    last_impact: f32,
    #[cfg(test)]
    pub trace: Trace,
}

#[cfg(test)]
#[derive(Debug, Default)]
pub(super) struct Trace {
    pub first_rise_s: Option<f32>,
    pub stop_count: u32,
    pub stable_ticks: u32,
    pub blocked_starts: u32,
    pub moving_ticks: u32,
    pub unsupported_ticks: u32,
    pub last_blocked_fraction: Option<f32>,
    pub max_sole_depth_m: f32,
    pub last_sole_depth_m: f32,
}

#[derive(SystemParam)]
pub(super) struct View<'w> {
    stone: Option<Res<'w, Stone>>,
    house: Option<Res<'w, House>>,
    look: Option<Res<'w, HomeLook>>,
    moving: Option<Res<'w, MovingSolids>>,
    time: Res<'w, Time<Real>>,
}

impl View<'_> {
    fn street<'a>(&'a self, walk: &OnFoot, people: &People) -> Option<Street<'a>> {
        let stone = self.stone.as_deref()?;
        let root = self
            .look
            .as_ref()
            .map(|look| Vec3::Y * look.table.root_height_m());
        let closed_gate = root.filter(|_| {
            self.house
                .as_ref()
                .is_some_and(|h| !h.lets_a_body_through())
        });
        let near = walk.rules.scale.metres(4.);
        let posts = people
            .iter()
            .filter(|&(_, _, pose, shown)| {
                *shown != Visibility::Hidden
                    && pose.translation.distance_squared(walk.walker.feet) < near * near
            })
            .flat_map(|(person, state, pose, _)| Post::row_of(person, state, pose))
            .collect();
        Some(Street {
            stone,
            rules: walk.rules,
            posts,
            closed_gate,
            moving: self
                .moving
                .iter()
                .flat_map(|moving| moving.near(walk.walker.feet))
                .copied()
                .collect(),
        })
    }
}

/// Run after clip evaluation on every frame, including a paused picture where the
/// animation plugin might have put its unmodified locals back.
pub(super) fn pose(
    mut stage: NonSendMut<Stage>,
    walk: Option<ResMut<OnFoot>>,
    skins: Query<(&Skin, Option<&super::motion::Motion>)>,
    gaits: Query<&super::super::figure::Gait>,
    view: View,
    mut entities: ParamSet<(Query<&mut Transform>, People)>,
) {
    let Some(mut walk) = walk else {
        if stage.player.is_some() {
            *stage = Stage::default();
        }
        return;
    };
    if stage.player != Some(walk.figure) {
        *stage = Stage {
            player: Some(walk.figure),
            ..default()
        };
    }
    let Ok((skin, motion)) = skins.get(walk.figure) else {
        stage.previous = None;
        return;
    };
    let sample = match motion {
        Some(source) => source.read(skin, &entities.p0()),
        None => skin.read(&entities.p0()),
    };
    let Some(mut clip) = sample else {
        stage.previous = None;
        walk.walker.balance.ready = false;
        if stage.fall.is_some() {
            walk.leave = true;
        }
        return;
    };
    let dt = if walk.active {
        view.time.delta_secs().min(0.25)
    } else {
        0.
    };
    if !walk.walker.balance.down() {
        if !walk.active {
            // The player can reapply its raw clips even in a paused frame.
            // Keep the last weighted pose until animation time advances again.
            if let Some(held) = &stage.previous {
                skin.write(&mut entities.p0(), held);
            }
            return;
        }
        let phase = gaits
            .single()
            .map(|gait| gait.contact_phase())
            .unwrap_or_default();
        let w = &mut walk.walker;
        if w.posture == Posture::Standing {
            skin.stance(&mut clip, &mut w.balance, w.facing, phase);
        } else {
            skin.loading(&mut clip, w.balance, w.facing);
        }
        skin.squat(&mut clip, phase);
        if phase.prone > 0.
            && let Some(stone) = view.stone.as_deref()
        {
            let actor = super::super::figure_place(
                walk.walker.feet,
                walk.walker.facing,
                walk.walker.slope,
                walk.rules.scale.metres(1.),
            );
            skin.crawl(&mut clip, phase, actor, stone);
            if phase.prone < 1. {
                skin.kneel(&mut clip, phase.prone, actor, stone);
            }
        }
        if let Posture::Climbing(climb) = walk.walker.posture {
            stage.climbed_to = climb.landed().then_some(walk.walker.feet);
            climb.plant_step(skin, &mut clip, &walk.rules);
            stage.release = climb
                .hands_at_edge(skin, &mut clip, walk.walker.feet, &walk.rules)
                .map(|(lip, held)| Release {
                    lip,
                    held,
                    age_s: 0.,
                });
        } else if let Some(release) = &mut stage.release {
            release.age_s += dt;
            let weight = release.held * (1. - super::smooth(release.age_s / 0.235));
            if weight > 0.
                && matches!(
                    walk.walker.posture,
                    Posture::InTheAir(_) | Posture::Standing | Posture::Crouched
                )
            {
                skin.hold_lip(&mut clip, release.lip, weight, 0.);
            } else {
                stage.release = None;
            }
        }
        let posture = walk.walker.posture;
        let stepped = walk.rules.scale.metres(0.01);
        stage.climbed_to = stage
            .climbed_to
            .filter(|at| at.distance(walk.walker.feet) < stepped);
        // A held climb can have landed while its last clip is still
        // blending. The tread already carries the boots in that interval.
        let on_stone = matches!(posture, Posture::Standing | Posture::Crouched)
            || matches!(posture,Posture::Climbing(c) if c.is_high_step() || c.landed());
        let reaching = matches!(posture,Posture::InTheAir(j) if j.may_grab)
            || matches!(posture,Posture::Climbing(c) if c.hanging());
        if !on_stone {
            stage.sunk_m = 0.;
        }
        let braced = matches!(posture, Posture::Climbing(c) if c.bracing_feet());
        let near_ground = matches!(posture, Posture::Climbing(c) if c.is_near_the_ground());
        let panel = matches!(posture, Posture::Climbing(c) if c.against_panel());
        let uphill = matches!(posture, Posture::Climbing(c) if c.swinging_uphill());
        if (on_stone || reaching || near_ground || braced || panel || uphill)
            && let Some(stone) = view.stone.as_deref()
        {
            let actor = super::super::figure_place(
                walk.walker.shown_feet(&walk.rules),
                walk.walker.facing,
                walk.walker.slope,
                walk.rules.scale.metres(1.),
            );
            if braced {
                skin.brace_toes(&mut clip, actor, stone);
            }
            if near_ground && !on_stone {
                skin.seat_whole_soles(&mut clip, stone, &walk.rules, actor, None);
            }
            if on_stone {
                let wanted = stage.climbed_to.map_or(0., |_| {
                    skin.drop_to_the_lower_boot(&clip, stone, &walk.rules, actor)
                });
                let step = SINK_M_S * dt;
                stage.sunk_m = wanted.clamp(stage.sunk_m - step, stage.sunk_m + step);
                skin.lower_the_hips(&mut clip, stage.sunk_m);
                if stage.climbed_to.is_some() || stage.sunk_m > 0. {
                    skin.seat_whole_soles(&mut clip, stone, &walk.rules, actor, None);
                } else {
                    skin.seat_boots(&mut clip, stone, &walk.rules, actor);
                }
            } else if uphill {
                skin.seat_whole_soles(&mut clip, stone, &walk.rules, actor, None);
            } else if reaching {
                // The jump blend opens the stance before both boots
                // clear a neighbouring step. Keep the takeoff floor fixed.
                if let Posture::InTheAir(jump) = posture
                    && jump.rises_m_s > 0.
                    && jump.flown_s() <= MELT_S
                {
                    skin.seat_whole_soles(&mut clip, stone, &walk.rules, actor, Some(jump.from.y));
                }
                skin.tuck_at_wall(&mut clip, actor, stone);
            }
            if panel {
                skin.clear_panel(&mut clip, actor, stone);
            }
        }
        if let Some(brace) = walk.walker.balance.brace {
            let yaw = walk.walker.facing + std::f32::consts::PI;
            let point = Quat::from_rotation_y(-yaw) * (brace.at - walk.walker.feet)
                / walk.rules.scale.metres(1.);
            let t = brace.age / super::RULES.brace_s;
            let strength = (t * 5.).min((1. - t) * 3.).clamp(0., 1.);
            skin.reach(&mut clip, point, strength);
        }
        skin.write(&mut entities.p0(), &clip);
        stage.previous = Some(clip);
        return;
    }
    let Some(street) = view.street(&walk, &entities.p1()) else {
        walk.leave = true;
        return;
    };
    let actor = walk.figure;
    if let Some(launch) = walk.walker.balance.launch.take() {
        stage.release = None;
        let root =
            super::super::figure_place(walk.walker.feet, walk.walker.facing, walk.walker.slope, 1.);
        stage.fall = Fall::new(
            skin,
            &street,
            launch,
            root,
            &clip,
            stage.previous.as_deref(),
            dt,
        );
        stage.previous = None;
        if stage.fall.is_none() {
            walk.walker.balance.finish();
            return;
        }
        walk.walker.posture = Posture::Crouched;
        walk.walker.velocity_m_s = Vec2::ZERO;
        walk.walker.slope = default();
    }
    let Some(fall) = stage.fall.as_mut() else {
        walk.walker.balance.finish();
        return;
    };
    let intent = heading(walk.steering, walk.eye.way_yaw()).extend(0.).xzy();
    let w = &mut walk.walker;
    w.balance.impact = None;
    let before = w.feet.y;
    fall.stand_among(&street.moving);
    let result = fall.advance(skin, &street, w, &clip, intent, dt);
    w.flown_up_m = street.rules.scale.real(w.feet.y - before);
    let mut transforms = entities.p0();
    if result == Outcome::Unsafe {
        // A missing piece of ground, a non-finite solve or deep water uses the same
        // recovery as a failed jump, but never inside a newly occupied standing spot.
        if let Some(at) = street.supported(fall.safe, Posture::Standing) {
            w.feet = at;
            w.posture = Posture::Standing;
            w.balance.finish();
            if let Ok(mut root) = transforms.get_mut(actor) {
                *root = super::super::figure_place(
                    at,
                    w.facing,
                    w.slope,
                    street.rules.scale.metres(1.),
                );
            }
        } else {
            walk.leave = true;
        }
        stage.fall = None;
        return;
    }
    fall.display(actor, skin, &mut transforms);
    if result == Outcome::Up {
        w.balance.finish();
        stage.fall = None;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Down,
    Up,
    Unsafe,
}

fn physics(gravity: f32) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin, PhysicsPlugins::default()))
        .insert_resource(Time::<Fixed>::from_duration(CONTACT_TICK))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
        .insert_resource(SubstepCount(4))
        .insert_resource(Gravity(Vec3::NEG_Y * gravity));
    app.finish();
    app.cleanup();
    app.update();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(CONTACT_TICK));
    app
}

impl Fall {
    pub fn new(
        skin: &Skin,
        street: &Street,
        launch: Launch,
        actor: Transform,
        clip: &[Transform],
        previous: Option<&[Transform]>,
        dt: f32,
    ) -> Option<Self> {
        let mut app = physics(street.rules.jump.gravity_m_s2());
        let world = app.world_mut();
        let terrain = Terrain::spawn(world, street, actor.translation)?;
        let mut body = skin.copy_into(world)?;
        world.get_mut::<Transform>(body.root)?.rotation = actor.rotation;
        let mut local = clip.to_vec();
        skin.fit_hinges(&mut local);
        body.set(world, &local);
        body.rig
            .activate(world, launch.velocity, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO);
        let drive = Drive::start(world, &mut body, skin, launch, previous, dt);
        info!(
            "Walk fall: {} active parts, {:.2} m/s",
            body.bodies().count(),
            launch.velocity.length()
        );
        Some(Self {
            app,
            body,
            drive,
            terrain,
            moving: Vec::new(),
            recovery: default(),
            safe: launch.safe,
            left: 0.,
            age: 0.,
            last_impact: f32::NEG_INFINITY,
            #[cfg(test)]
            trace: Trace::default(),
        })
    }

    /// The boxes push the body and it does not push them back.
    fn stand_among(&mut self, boxes: &[MovingBox]) {
        let space = self.terrain.space;
        let world = self.app.world_mut();
        for entity in self.moving.drain(..) {
            world.despawn(entity);
        }
        for one in boxes {
            let size = one.half * (2. / space.unit);
            let placed = one
                .placed
                .with_translation(space.metres(one.placed.translation));
            let entity = world.spawn((
                RigidBody::Kinematic,
                Collider::cuboid(size.x, size.y, size.z),
                placed,
                LinearVelocity(one.velocity / space.unit),
                AngularVelocity(Vec3::Y * one.spin_rad_s),
            ));
            self.moving.push(entity.id());
        }
    }

    pub fn advance(
        &mut self,
        skin: &Skin,
        street: &Street,
        w: &mut super::Walker,
        goal: &[Transform],
        intent: Vec3,
        dt: f32,
    ) -> Outcome {
        if dt <= 0. {
            return Outcome::Down;
        }
        if self
            .terrain
            .update(self.app.world_mut(), street, w.feet)
            .is_none()
        {
            return Outcome::Unsafe;
        }
        self.left += dt.min(8. * STEP);
        while self.left + 1e-7 >= STEP {
            self.left = (self.left - STEP).max(0.);
            self.age += STEP;
            if let Some(rise) = &mut self.recovery.rising {
                match rise.advance(
                    &self.body,
                    self.app.world_mut(),
                    &self.terrain,
                    street,
                    STEP,
                ) {
                    RiseStep::Reached => {
                        w.feet = rise.feet;
                        w.facing = rise.facing;
                        w.posture = Posture::Crouched;
                        info!("Walk fall: control after {:.3} s", self.age);
                        return Outcome::Up;
                    }
                    RiseStep::Approaching => continue,
                    RiseStep::Blocked => {
                        #[cfg(test)]
                        {
                            self.trace.stop_count += 1;
                            self.trace.last_blocked_fraction = Some(rise.fraction);
                        }
                        // Re-enter at the last clear pose. Never replay the original impact.
                        let world = self.app.world_mut();
                        self.body.rig.activate(
                            world,
                            Vec3::ZERO,
                            Vec3::ZERO,
                            Vec3::ZERO,
                            Vec3::ZERO,
                        );
                        let still = Launch {
                            velocity: Vec3::ZERO,
                            shove: Vec3::ZERO,
                            safe: self.safe,
                        };
                        self.drive = Drive::start(world, &mut self.body, skin, still, None, 0.);
                        self.recovery = default();
                    }
                }
            }
            if self.tick(street, w, (skin, goal), intent).is_none() {
                return Outcome::Unsafe;
            }
        }
        if self.recovery.rising.is_none() {
            self.body
                .rig
                .write_pose(self.app.world_mut(), self.left / STEP);
        }
        Outcome::Down
    }

    fn tick(
        &mut self,
        street: &Street,
        w: &mut super::Walker,
        goal: (&Skin, &[Transform]),
        intent: Vec3,
    ) -> Option<()> {
        let space = self.terrain.space;
        let world = self.app.world_mut();
        let supported = self.body.support(world);
        self.drive
            .step(world, &self.body.rig, intent, supported, STEP);
        let mut impact = None;
        for _ in 0..CONTACTS_PER_STEP {
            self.app.update();
            let world = self.app.world();
            if self.age - self.last_impact > 0.22
                && let Some((point, impulse)) = self.body.impact(world)
                && impact.is_none_or(|(_, largest)| impulse > largest)
            {
                impact = Some((point, impulse));
            }
            #[cfg(test)]
            {
                let at = space.city(self.body.rig.hips(world)?.translation);
                if let Some((height, _)) =
                    street.stone.floor(at, 0.04 * space.unit, 1.35 * space.unit)
                {
                    // A boot can be several steps below the hips. Compare its
                    // lowest collider point to the tread directly underneath.
                    let deepest = self.drive.boot_depth(world, |sole| {
                        let y = street.tread(at.with_y(height), space.city(sole))?;
                        Some((y - space.origin.y) / space.unit)
                    });
                    self.trace.max_sole_depth_m = self.trace.max_sole_depth_m.max(deepest);
                    self.trace.last_sole_depth_m = deepest;
                }
            }
        }
        let world = self.app.world_mut();
        self.body.rig.sample(world);
        let hips = self.body.rig.hips(world)?.translation;
        let at = space.city(hips);
        let has_sunk_away = hips.y < -12. && !street.is_carried(at);
        if !at.is_finite() || has_sunk_away || !street.stone.knows(at) {
            return None;
        }
        let floor = street.floor(at, 0.04 * space.unit, 1.35 * space.unit);
        let feet = at.with_y(floor.map_or(at.y - 0.65 * space.unit, |(h, _)| h));
        if street.stone.is_in_deep_water(feet, street.rules.limits()) {
            return None;
        }
        w.feet = feet;
        // Follow the displaced player while the solver remains in its original frame.
        // write_pose will put the bones back in their exact world positions.
        world.get_mut::<Transform>(self.body.root)?.translation = space.metres(feet);
        if let Some((point, impulse)) = impact
            && impulse > 0.22 * super::RULES.mass_kg
        {
            self.last_impact = self.age;
            let gain = (0.35 + 0.35 * impulse / super::RULES.mass_kg).min(1.1);
            w.balance.impact = Some((space.city(point), gain));
        }
        let support = self.body.support(world);
        let quiet = !w.balance.held && support && self.drive.core_quiet(world);
        #[cfg(test)]
        if !w.balance.held {
            if quiet {
                self.trace.stable_ticks += 1;
            } else if support {
                self.trace.moving_ticks += 1;
            } else {
                self.trace.unsupported_ticks += 1;
            }
        }
        if self.recovery.supported(hips, quiet, STEP) {
            let began =
                self.recovery
                    .begin(&mut self.body, world, &self.terrain, street, goal, intent);
            #[cfg(test)]
            if !began {
                self.trace.blocked_starts += 1;
            }
            if began {
                #[cfg(test)]
                {
                    self.trace.first_rise_s.get_or_insert(self.age);
                }
                debug!("Walk fall: beginning rise after {:.3} s", self.age);
            }
        }
        Some(())
    }

    fn display(&self, actor: Entity, skin: &Skin, transforms: &mut Query<&mut Transform>) {
        let world = self.app.world();
        let root = world.get::<Transform>(self.body.root).unwrap();
        let space = self.terrain.space;
        if let Ok(mut shown) = transforms.get_mut(actor) {
            *shown = Transform::from_translation(space.city(root.translation))
                .with_rotation(root.rotation)
                .with_scale(Vec3::splat(space.unit));
        }
        skin.write(transforms, &self.body.pose(world));
    }
}

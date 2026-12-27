//! The still water of the ponds round the two lantern towers at the great stair. Clear at the rim
//! and dark over the deep bed, it mirrors the sky of the hour and, while the lamps burn, its own
//! lit tower as a path of light on the ripples.
//!
//! - **Which.** The mesh whose model named its material [`STILL_WATER`]. That material brings the
//!   ripples as its normal map, and the mesh the depth as its vertex colours' alpha. The canal
//!   flows and keeps the material of `water.rs`.
//! - **The lamp.** Each pond knows the lamp of its own tower ([`LAMPS`]) by the model it came with.
//!   The path lies where the tower's lit column, from its door up to that lamp, really mirrors.
//!   Only its strength and colours are chosen by eye.
//! - **The breeze.** Small waves travel with the wind of the plants, in gusts that wander over the
//!   pond, and stay low at the rim. The breeze goes to and fro between a light and a lively one by
//!   itself ([`SPELLS_S`]), in the water's own time, which Reduce Motion, the Pause menu and
//!   Settings hold.
//! - **A broken shader** gives the ponds their plain material back, with one warning.
//! - **`gt_*`.** None fits: the template has no water.

use std::time::Duration;

use bevy::{
    asset::{AssetEventSystems, LoadState},
    ecs::system::SystemParam,
    gltf::GltfMaterialName,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin, PbrPlugin},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};
use gt_gpu::PipelineBacklog;
use gt_settings::{ReduceMotion, settings_closed};

use super::{ShaderWatch, WatchedShader};
use crate::{
    AppState,
    home::{
        HomeMode,
        art::{
            city::CityRoot,
            glow::{TableLight, lamp_share},
            look::{HomeLookSetting, ViewDaylight, view_carries_the_look},
            metal::still_plain,
        },
        driver::HomeGame,
        table_light_consumers,
    },
    pause::pause_closed,
};

pub(in crate::home) type PondMaterial = ExtendedMaterial<StandardMaterial, StillWater>;

const SHADER_PATH: &str = "shaders/pond_water.wesl";
/// The name the tower models give the ponds' water.
const STILL_WATER: &str = "Pond | Still water";

/// The middle of the lamp room of each model with a pond, `(east, up, south)` in metres from the
/// city root.
const LAMPS: [(&str, Vec3); 2] = [
    ("rc-50-west-stair-lantern", Vec3::new(-36.0, 33.09, 250.0)),
    ("rc-58-east-stair-lantern", Vec3::new(41.0, 33.09, 249.0)),
];
/// How much brighter than its drawn panes the lamp counts in the water at full night. Water
/// mirrors 2 to 5 % from above and the ripples spread that, so the panes' own brightness would
/// not show. Set by eye beside reference 48.
const LAMP_STRENGTH: f32 = 75.0;

/// The wind of the plants across the ground, `(east, south)`: `gust` of `garden_motion.wesl`
/// without its slow veer. A test holds the two together.
const PLANT_WIND: Vec2 = Vec2::new(0.91, 0.34);
/// How fast a breeze of 1 carries the long waves, the short ones and the lamp's swell downwind, in
/// repeats of the map a second: 28, 18 and 13 cm a second.
const WAVE_REPEATS_PER_S: [f64; 3] = [0.035, 0.053, 0.0062];
/// How fast a breeze of 1 moves the three waves whose sum is the gusts, in repeats a second: their
/// patches drift downwind at about half a metre a second and change shape on the way.
const GUST_REPEATS_PER_S: [f64; 3] = [0.027, 0.016, 0.013];
const LIGHT_BREEZE: f32 = 1.0;
const LIVELY_BREEZE: f32 = 2.0;
/// How long the breeze stays and how long it then takes to change, in seconds: a light stay and a
/// lively one in turns, from a light one. The lengths are uneven, so that no beat shows, and after
/// ten minutes the round starts again.
const SPELLS_S: [(f64, f64); 8] = [
    (52.0, 17.0),
    (67.0, 15.0),
    (81.0, 19.0),
    (44.0, 16.0),
    (61.0, 20.0),
    (73.0, 18.0),
    (42.0, 15.0),
    (58.0, 19.0),
];

/// Bevy's standard surface with the pond's ripples and mirrors on top.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(in crate::home) struct StillWater {
    #[uniform(50)]
    water: PondUniform,
    #[texture(51)]
    #[sampler(52)]
    ripples: Handle<Image>,
}

impl StillWater {
    pub(in crate::home) fn ripples(&self) -> &Handle<Image> {
        &self.ripples
    }
}

impl MaterialExtension for StillWater {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    /// Light passes through water: a sheet's shadow would darken its own bed.
    fn enable_shadows() -> bool {
        false
    }
}

/// What `pond_water.wesl` reads, in its field order. The default lies flat and mirrors nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType, Reflect)]
struct PondUniform {
    lamp: Vec3,
    lamp_strength: f32,
    zenith: Vec3,
    sky_share: f32,
    horizon: Vec3,
    breeze: f32,
    waves: Vec3,
    gusts: Vec3,
    downwind: Vec2,
}

struct Still;

impl WatchedShader for Still {
    const PATH: &'static str = SHADER_PATH;
}

/// Meshes that took a plain material and may be a pond's water, not looked at yet.
#[derive(Resource, Default)]
struct Arrivals(Vec<Entity>);

/// The water of one pond on its mesh: the way back to the plain material, and its tower's lamp.
#[derive(Component)]
struct Pond {
    plain: Handle<StandardMaterial>,
    lamp: Option<Vec3>,
}

/// The water's own time: it stands while Reduce Motion is on and while the Pause menu or Settings
/// is open.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
struct PondClock {
    /// How long the water has run: where the breeze is in its rhythm.
    running: Duration,
    /// The way the breeze has carried the water, as the time a light breeze needs for it. It is
    /// summed frame by frame: the whole time at today's speed would throw the pattern.
    carried: Duration,
}

impl PondClock {
    fn advance(&mut self, step: Duration) {
        self.running += step;
        // Higher waves are longer, and longer waves run faster, by the square root.
        let pace = f64::from(self.breeze()).sqrt();
        self.carried += step.mul_f64(pace);
    }

    fn breeze(self) -> f32 {
        breeze_after(self.running)
    }
}

/// The breeze on the ponds after the water has run for `running`. The waves' height grows with it.
fn breeze_after(running: Duration) -> f32 {
    let round_s: f64 = SPELLS_S.iter().map(|(stay, change)| stay + change).sum();
    let mut into_s = running.as_secs_f64() % round_s;
    for (spell, &(stay_s, change_s)) in SPELLS_S.iter().enumerate() {
        if into_s < stay_s + change_s {
            let (from, to) = if spell.is_multiple_of(2) {
                (LIGHT_BREEZE, LIVELY_BREEZE)
            } else {
                (LIVELY_BREEZE, LIGHT_BREEZE)
            };
            return from + (to - from) * soft_step((into_s - stay_s) / change_s);
        }
        into_s -= stay_s + change_s;
    }
    // The round ends in the light breeze it began with.
    LIGHT_BREEZE
}

/// 0 up to 0, 1 from 1 on, and between them a curve that sets out and arrives at rest.
fn soft_step(share: f64) -> f32 {
    let share = share.clamp(0.0, 1.0);
    (share * share * (3.0 - 2.0 * share)) as f32
}

#[derive(Resource)]
struct PondShader(Handle<Shader>);

/// The shader cannot be built, so the ponds keep their plain material.
#[derive(Resource)]
struct PondUnavailable;

pub(in crate::home) fn add(app: &mut App) {
    if app.is_plugin_added::<PbrPlugin>() {
        app.add_plugins(MaterialPlugin::<PondMaterial>::default());
        let shader = app.world().resource::<AssetServer>().load(SHADER_PATH);
        app.insert_resource(PondShader(shader));
    } else {
        app.init_asset::<PondMaterial>();
    }
    ShaderWatch::<Still>::add_to(app);
    app.init_resource::<Arrivals>()
        .init_resource::<PondClock>()
        .add_observer(note_arrival)
        .add_systems(
            Update,
            advance_the_clock
                .run_if(in_state(AppState::Home))
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(
            PostUpdate,
            (
                give_up_on_a_broken_shader,
                fill_the_ponds.run_if(resource_exists::<Assets<StandardMaterial>>),
                // F4 writes the light in PostUpdate: read it in the same frame, like the glow.
                follow_the_hour
                    .in_set(table_light_consumers())
                    .run_if(in_state(AppState::Home))
                    .run_if(resource_exists::<HomeGame>),
            )
                .chain()
                .run_if(not(resource_exists::<PondUnavailable>))
                .before(AssetEventSystems),
        );
}

/// Every mesh that takes a plain material, so that no frame has to scan them. Its model's name for
/// the material is looked at later: it may not be there yet.
fn note_arrival(
    inserted: On<Insert<MeshMaterial3d<StandardMaterial>>>,
    unavailable: Option<Res<PondUnavailable>>,
    mut arrivals: ResMut<Arrivals>,
) {
    if unavailable.is_none() {
        arrivals.0.push(inserted.entity);
    }
}

/// Whether a noted pond still wears its plain water: what Home's cover waits for.
pub(in crate::home) fn ponds_pending(world: &World) -> bool {
    world.get_resource::<Arrivals>().is_some_and(|arrivals| {
        still_plain(world, &arrivals.0, |_, name| name == Some(STILL_WATER))
    })
}

/// What the app knows of the ponds' shader. A headless app loads no file.
#[derive(SystemParam)]
struct ShaderFile<'w> {
    shader: Option<Res<'w, PondShader>>,
    server: Option<Res<'w, AssetServer>>,
    watch: Res<'w, ShaderWatch<Still>>,
}

impl ShaderFile<'_> {
    fn load_state(&self) -> Option<LoadState> {
        let shader = self.shader.as_ref()?;
        Some(self.server.as_ref()?.load_state(shader.0.id()))
    }

    fn not_loaded_yet(&self) -> bool {
        self.load_state().is_some_and(|state| !state.is_loaded())
    }
}

fn give_up_on_a_broken_shader(
    mut commands: Commands,
    file: ShaderFile,
    time: Res<Time<Real>>,
    mut retried_s: Local<f32>,
    backlog: Option<Res<PipelineBacklog>>,
    ponds: Query<(Entity, &Pond, Has<MeshMaterial3d<StandardMaterial>>)>,
    mut arrivals: ResMut<Arrivals>,
) {
    let report = file.watch.report();
    *retried_s = report.retried_s(*retried_s, time.delta_secs());
    let Some(reason) = report.give_up_if_broken(
        file.load_state(),
        *retried_s,
        backlog.as_deref(),
        &mut commands,
    ) else {
        return;
    };
    warn!("City ponds: the shader cannot be built, the ponds keep their plain water: {reason}");
    // Before the plain materials return, so that their arrival is not noted again.
    commands.insert_resource(PondUnavailable);
    arrivals.0.clear();
    for (mesh, pond, was_replaced) in &ponds {
        let mut mesh = commands.entity(mesh);
        mesh.remove::<(MeshMaterial3d<PondMaterial>, Pond)>();
        if !was_replaced {
            mesh.insert(MeshMaterial3d(pond.plain.clone()));
        }
    }
}

/// The lamp of the tower whose model file, without its ending, is `model`.
fn lamp_of(model: Option<&str>) -> Option<Vec3> {
    let model = model?;
    LAMPS
        .iter()
        .find(|(tower, _)| *tower == model)
        .map(|&(_, lamp)| lamp)
}

/// The name of the file a material was loaded from, without its ending.
fn model_of(material: &Handle<StandardMaterial>) -> Option<&str> {
    material.path()?.path().file_stem()?.to_str()
}

/// The plain water with its ripples handed to the pond's shader. None without ripples.
fn still_water(plain: &StandardMaterial) -> Option<PondMaterial> {
    let mut base = plain.clone();
    let ripples = base.normal_map_texture.take()?;
    // The shader's colour is premultiplied, so that clear water does not thin what it mirrors.
    base.alpha_mode = AlphaMode::Premultiplied;
    Some(ExtendedMaterial {
        base,
        extension: StillWater {
            water: PondUniform::default(),
            ripples,
        },
    })
}

/// Gives each noted pond its still water. Until the shader and the pond's own material have loaded
/// the meshes stay noted.
fn fill_the_ponds(
    mut commands: Commands,
    file: ShaderFile,
    server: Res<AssetServer>,
    mut arrivals: ResMut<Arrivals>,
    meshes: Query<(&MeshMaterial3d<StandardMaterial>, &GltfMaterialName), With<Mesh3d>>,
    plain: Res<Assets<StandardMaterial>>,
    mut materials: ResMut<Assets<PondMaterial>>,
) {
    if file.not_loaded_yet() {
        return;
    }
    let mut noted = std::mem::take(&mut arrivals.0);
    noted.sort_unstable();
    noted.dedup();
    for mesh in noted {
        let Ok((MeshMaterial3d(source), name)) = meshes.get(mesh) else {
            continue;
        };
        if name.0 != STILL_WATER {
            continue;
        }
        let Some(material) = plain.get(source) else {
            if server.load_state(source).is_failed() {
                warn!("City ponds: a pond's material cannot be loaded, it gets no still water");
            } else {
                arrivals.0.push(mesh);
            }
            continue;
        };
        let Some(water) = still_water(material) else {
            warn!("City ponds: a pond without ripples keeps its plain water");
            continue;
        };
        let pond = Pond {
            plain: source.clone(),
            lamp: lamp_of(model_of(source)),
        };
        commands
            .entity(mesh)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert((MeshMaterial3d(materials.add(water)), pond));
    }
}

/// The clock holds while Reduce Motion is on and goes on from the held time.
fn advance_the_clock(
    time: Res<Time<Virtual>>,
    reduced: Option<Res<ReduceMotion>>,
    mut clock: ResMut<PondClock>,
) {
    if !reduced.is_some_and(|reduced| reduced.on()) {
        clock.advance(time.delta());
    }
}

/// How far something moving at `per_s` repeats a second is after `elapsed`, wrapped to one repeat
/// in double precision before the shader's single precision sees it.
fn wrapped<const N: usize>(elapsed: Duration, per_s: [f64; N]) -> [f32; N] {
    let seconds = elapsed.as_secs_f64();
    per_s.map(|speed| (seconds * speed).rem_euclid(1.0) as f32)
}

/// The water where its clock and the breeze have carried it, not yet lit.
fn moved_water(clock: PondClock) -> PondUniform {
    PondUniform {
        breeze: clock.breeze(),
        waves: Vec3::from_array(wrapped(clock.carried, WAVE_REPEATS_PER_S)),
        gusts: Vec3::from_array(wrapped(clock.carried, GUST_REPEATS_PER_S)),
        downwind: PLANT_WIND.normalize(),
        ..default()
    }
}

/// What the light on the ponds follows.
#[derive(SystemParam)]
struct Hour<'w> {
    view: ViewDaylight<'w>,
    mode: Res<'w, HomeMode>,
    golden: Res<'w, HomeLookSetting>,
    table: Option<Res<'w, TableLight>>,
}

impl Hour<'_> {
    /// How far the lamps are lit, 0 by day and 1 at night.
    fn lamps_lit(&self) -> f32 {
        self.table
            .as_ref()
            .map_or(0.0, |table| lamp_share(table.daylight_pm))
    }

    /// The moved water lit by this hour, with its lamp at `lamp` in the world if it has one.
    fn light(&self, moved: PondUniform, lamp: Option<Vec3>) -> PondUniform {
        let daylight = self.view.now();
        // The golden look brings a sky of its own.
        let has_its_own_sky = view_carries_the_look(*self.mode, *self.golden);
        PondUniform {
            lamp: lamp.unwrap_or_default(),
            lamp_strength: lamp.map_or(0.0, |_| LAMP_STRENGTH * self.lamps_lit()),
            zenith: daylight.sky.zenith,
            sky_share: if has_its_own_sky { 0.0 } else { 1.0 },
            horizon: daylight.sky.horizon,
            ..moved
        }
    }
}

/// Keeps the ponds at the hour, the clock and the place of their lamps. A material is written only
/// when that changed, so still water prepares nothing again.
fn follow_the_hour(
    hour: Hour,
    clock: Res<PondClock>,
    roots: Query<&GlobalTransform, With<CityRoot>>,
    ponds: Query<(&Pond, &MeshMaterial3d<PondMaterial>)>,
    mut materials: ResMut<Assets<PondMaterial>>,
) {
    let root = roots.single().ok();
    let moved = moved_water(*clock);
    for (pond, MeshMaterial3d(material)) in &ponds {
        let lamp = root
            .zip(pond.lamp)
            .map(|(root, lamp)| root.transform_point(lamp));
        let now = hour.light(moved, lamp);
        let is_stale = materials
            .get(material)
            .is_some_and(|material| material.extension.water != now);
        if is_stale && let Some(mut material) = materials.get_mut(material) {
            material.extension.water = now;
        }
    }
}

#[cfg(test)]
pub(in crate::home) fn test_pond_material(ripples: Handle<Image>) -> PondMaterial {
    still_water(&StandardMaterial {
        normal_map_texture: Some(ripples),
        ..default()
    })
    .expect("water with ripples")
}

#[cfg(test)]
mod tests {
    use af_home::time::HomeTick;
    use bevy::{
        asset::AssetPath,
        reflect::{TypeInfo, Typed},
        time::TimeUpdateStrategy,
    };
    use gt_settings::OpenSettings;

    use std::{f32::consts::SQRT_2, time::Instant};

    use super::{
        super::{ShaderReport, shader_build},
        *,
    };
    use crate::{
        home::{
            live_home_app,
            tests::{add_headless_visibility, stand_the_clock_at, store_the_golden_light},
        },
        pause::MatchPhase,
        tests::Scratch,
    };

    const NOON: HomeTick = 100;
    const NIGHT: HomeTick = 200;
    const WEST: &str = "rc-50-west-stair-lantern";
    const EAST: &str = "rc-58-east-stair-lantern";
    const FRAME: Duration = Duration::from_millis(16);

    /// The clock of water that has run for `span`.
    fn clock_after(span: Duration) -> PondClock {
        const STEP: Duration = Duration::from_millis(100);
        let mut clock = PondClock::default();
        while clock.running < span {
            clock.advance(STEP);
        }
        clock
    }

    /// Live Home without a renderer.
    fn home(scratch: &Scratch) -> App {
        live_home_app(scratch, |app| {
            add_headless_visibility(app);
            app.init_asset::<StandardMaterial>();
        })
    }

    fn lift_a_root(app: &mut App, lift: Vec3) {
        let at = Transform::from_translation(lift);
        app.world_mut()
            .spawn((CityRoot, at, GlobalTransform::from(at)));
    }

    /// A material as the file `model` brings it, with ripples if asked for.
    fn source(
        app: &mut App,
        model: &str,
        ripples: Option<Handle<Image>>,
    ) -> Handle<StandardMaterial> {
        let path = AssetPath::from(format!("{model}.glb#Material0/std"));
        let handle = app.world().resource::<AssetServer>().load(path);
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .insert(
                &handle,
                StandardMaterial {
                    normal_map_texture: ripples,
                    alpha_mode: AlphaMode::Blend,
                    ..default()
                },
            )
            .expect("the handle is alive");
        handle
    }

    fn mesh(app: &mut App, material: &Handle<StandardMaterial>, name: &str) -> Entity {
        app.world_mut()
            .spawn((
                Mesh3d::default(),
                MeshMaterial3d(material.clone()),
                GltfMaterialName(name.to_owned()),
            ))
            .id()
    }

    fn pond_in(app: &mut App, model: &str) -> Entity {
        let plain = source(app, model, Some(Handle::default()));
        mesh(app, &plain, STILL_WATER)
    }

    fn worn(app: &App, mesh: Entity) -> Option<&PondMaterial> {
        let worn = app.world().get::<MeshMaterial3d<PondMaterial>>(mesh)?;
        app.world().resource::<Assets<PondMaterial>>().get(&worn.0)
    }

    fn water_of(app: &App, mesh: Entity) -> PondUniform {
        worn(app, mesh).expect("still water").extension.water
    }

    #[test]
    fn only_the_ponds_take_the_still_water() {
        let scratch = Scratch::new("pond-water-names");
        let mut app = home(&scratch);
        let pond = pond_in(&mut app, WEST);
        let plain = source(&mut app, WEST, Some(Handle::default()));
        let others = ["Pond | Worn ledge", "Canal | Floor", "Lantern | Glass"]
            .map(|name| mesh(&mut app, &plain, name));

        app.update();

        let base = &worn(&app, pond).expect("still water").base;
        assert_eq!(base.alpha_mode, AlphaMode::Premultiplied);
        assert_eq!(base.normal_map_texture, None, "the pond's shader has it");
        for other in others {
            assert!(worn(&app, other).is_none());
        }
    }

    #[test]
    fn a_pond_without_ripples_keeps_its_plain_water() {
        let scratch = Scratch::new("pond-water-no-ripples");
        let mut app = home(&scratch);
        let plain = source(&mut app, WEST, None);
        let pond = mesh(&mut app, &plain, STILL_WATER);

        app.update();

        assert!(worn(&app, pond).is_none());
        assert!(
            app.world()
                .entity(pond)
                .contains::<MeshMaterial3d<StandardMaterial>>()
        );
    }

    #[test]
    fn each_pond_mirrors_its_own_towers_lamp_from_where_the_city_stands() {
        const LIFT: Vec3 = Vec3::new(3.0, 27.8, -5.0);
        let scratch = Scratch::new("pond-water-lamps");
        let mut app = home(&scratch);
        lift_a_root(&mut app, LIFT);
        let ponds = [WEST, EAST].map(|tower| pond_in(&mut app, tower));
        let elsewhere = pond_in(&mut app, "garden-15-copper-conservatory");

        stand_the_clock_at(&mut app, NIGHT);

        // Measured on the models, east and west of the great stair.
        let lamps = [
            Vec3::new(-36.0, 33.09, 250.0),
            Vec3::new(41.0, 33.09, 249.0),
        ];
        for (pond, lamp) in ponds.into_iter().zip(lamps) {
            let water = water_of(&app, pond);
            assert!(water.lamp.distance(lamp + LIFT) < 1.0e-3, "{}", water.lamp);
            assert_eq!(water.lamp_strength, LAMP_STRENGTH);
        }
        assert_eq!(water_of(&app, elsewhere).lamp_strength, 0.0);
    }

    #[test]
    fn the_lamp_is_out_by_day() {
        let scratch = Scratch::new("pond-water-noon");
        let mut app = home(&scratch);
        lift_a_root(&mut app, Vec3::ZERO);
        let pond = pond_in(&mut app, WEST);

        stand_the_clock_at(&mut app, NOON);

        let water = water_of(&app, pond);
        assert_eq!(water.lamp_strength, 0.0);
        assert_eq!(water.sky_share, 1.0, "the sky is there");
    }

    #[test]
    fn the_golden_looks_own_sky_is_not_added_twice() {
        let scratch = Scratch::new("pond-water-golden");
        store_the_golden_light(&scratch, "on");
        let mut app = home(&scratch);
        let pond = pond_in(&mut app, WEST);

        stand_the_clock_at(&mut app, NOON);

        assert_eq!(water_of(&app, pond).sky_share, 0.0);
    }

    #[test]
    fn the_waves_travel_with_the_plants_wind_and_take_the_clocks_breeze() {
        let plants = shader_build::source("shaders/garden_motion.wesl");
        let air = format!("air = vec2<f32>({:?}, {:?} + ", PLANT_WIND.x, PLANT_WIND.y);
        assert!(plants.contains(&air), "the plants take another wind");

        let scratch = Scratch::new("pond-water-wind");
        let mut app = home(&scratch);
        // In the middle of the first lively stay.
        app.insert_resource(clock_after(Duration::from_secs(100)));
        let pond = pond_in(&mut app, WEST);
        stand_the_clock_at(&mut app, NOON);

        let water = water_of(&app, pond);
        assert_eq!(water.breeze, LIVELY_BREEZE);
        assert_eq!(water.downwind, PLANT_WIND.normalize());
    }

    /// The breeze every 100 ms of the first twenty minutes: the rhythm's round and more.
    fn breezes() -> Vec<f32> {
        (0..20 * 600)
            .map(|tenth| breeze_after(Duration::from_millis(tenth * 100)))
            .collect()
    }

    #[test]
    fn the_breeze_goes_from_light_to_lively_and_no_farther() {
        let breezes = breezes();

        assert_eq!(breezes[0], LIGHT_BREEZE);
        assert_eq!(breezes.iter().copied().fold(f32::MAX, f32::min), 1.0);
        assert_eq!(breezes.iter().copied().fold(f32::MIN, f32::max), 2.0);
    }

    #[test]
    fn a_stay_lasts_a_change_takes_its_time_and_no_beat_shows() {
        let breezes = breezes();
        let stays_there = |breeze: &f32| *breeze == LIGHT_BREEZE || *breeze == LIVELY_BREEZE;
        let mut runs: Vec<&[f32]> = breezes
            .chunk_by(|a, b| stays_there(a) == stays_there(b))
            .collect();
        runs.pop(); // cut off by the end of the samples

        let stays: Vec<_> = runs.iter().step_by(2).collect();
        let changes = runs.iter().skip(1).step_by(2);
        assert!(stays.len() > 10, "{}", stays.len());
        for (turn, stay) in stays.iter().enumerate() {
            let breeze = [LIGHT_BREEZE, LIVELY_BREEZE][turn % 2];
            assert!(stay.iter().all(|&now| now == breeze), "stay {turn}");
            assert!((398..=902).contains(&stay.len()), "{} tenths", stay.len());
        }
        for change in changes {
            assert!(
                (148..=202).contains(&change.len()),
                "{} tenths",
                change.len()
            );
        }
        assert!(
            stays
                .windows(2)
                .all(|two| two[0].len().abs_diff(two[1].len()) > 50),
            "one stay as long as the next"
        );
    }

    #[test]
    fn neither_the_breeze_nor_the_water_jumps_in_an_hour_of_uneven_frames() {
        const FRAMES_MS: [u64; 7] = [16, 4, 33, 7, 250, 16, 101];
        const HOUR: Duration = Duration::from_secs(3_600);
        const LATE: Duration = Duration::from_secs(40 * 3_600);
        // The soft step is steepest in its middle, half again its mean, over the shortest change.
        const STEEPEST_PER_S: f32 = 1.5 / 15.0;
        const ROUNDING: f32 = 1.0e-6;
        let mut clock = PondClock {
            running: LATE,
            carried: LATE,
        };
        let mut before = moved_water(clock);
        let frames = FRAMES_MS.into_iter().cycle().map(Duration::from_millis);
        for step in frames.take(60_000) {
            let seconds = step.as_secs_f32();
            clock.advance(step);
            let now = moved_water(clock);

            let change = (now.breeze - before.breeze).abs();
            assert!(change <= STEEPEST_PER_S * seconds + ROUNDING, "{change}");
            for (now, before, per_s) in [
                (now.waves, before.waves, WAVE_REPEATS_PER_S),
                (now.gusts, before.gusts, GUST_REPEATS_PER_S),
            ] {
                assert!(now.min_element() >= 0.0 && now.max_element() <= 1.0);
                // The way round one repeat from the frame before.
                let way = (now - before + Vec3::splat(0.5)).map(|part| part.rem_euclid(1.0))
                    - Vec3::splat(0.5);
                // No slower than in a light breeze, no faster than in a lively one.
                let light = Vec3::from_array(per_s.map(|speed| speed as f32)) * seconds;
                assert!(way.cmpge(light - ROUNDING).all(), "{way} {light}");
                assert!(way.cmple(light * SQRT_2 + ROUNDING).all(), "{way} {light}");
            }
            before = now;
        }
        assert!(clock.running >= LATE + HOUR);
    }

    #[test]
    fn a_breeze_carries_the_water_at_the_liked_speed() {
        // In the middle of the first light stay and of the first lively one.
        for (after_s, pace) in [(10, 1.0), (100, std::f64::consts::SQRT_2)] {
            let before = clock_after(Duration::from_secs(after_s));
            let mut now = before;

            now.advance(FRAME);

            let added = now.carried - before.carried;
            let liked = FRAME.mul_f64(pace);
            assert!(
                added.abs_diff(liked) <= Duration::from_nanos(1),
                "{added:?} {liked:?}"
            );
        }
    }

    /// Whether the water's clock goes on over the next frame.
    fn water_runs(app: &mut App) -> bool {
        let before = *app.world().resource::<PondClock>();
        app.update();
        *app.world().resource::<PondClock>() != before
    }

    fn enter(app: &mut App, phase: MatchPhase) {
        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(phase);
        app.update();
    }

    #[test]
    fn the_pause_menu_and_settings_each_hold_the_water() {
        let scratch = Scratch::new("pond-water-held");
        let mut app = home(&scratch);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        assert!(water_runs(&mut app), "nothing is open");

        enter(&mut app, MatchPhase::PauseMenu);
        assert!(!water_runs(&mut app), "the Pause menu is open");
        enter(&mut app, MatchPhase::Running);
        assert!(water_runs(&mut app), "the Pause menu is closed");

        app.world_mut().write_message(OpenSettings);
        app.update();
        assert!(!water_runs(&mut app), "Settings is open");
    }

    #[test]
    fn reduce_motion_holds_the_water_and_the_breeze_and_they_go_on_from_there() {
        // In the middle of the first change.
        let held = clock_after(Duration::from_secs(60));
        let mut app = App::new();
        let mut time = Time::<Virtual>::default();
        time.advance_by(FRAME);
        app.insert_resource(time)
            .insert_resource(ReduceMotion {
                setting: true,
                forced: false,
            })
            .insert_resource(held)
            .add_systems(Update, advance_the_clock);

        app.update();
        app.update();
        assert_eq!(*app.world().resource::<PondClock>(), held);

        app.world_mut().resource_mut::<ReduceMotion>().setting = false;
        app.update();
        let now = *app.world().resource::<PondClock>();
        assert_eq!(now.running, held.running + FRAME);
        assert!(now.carried > held.carried + FRAME);
        assert!(now.carried < held.carried + FRAME.mul_f64(SQRT_2.into()));
    }

    #[test]
    fn the_cover_waits_until_a_noted_pond_wears_its_still_water() {
        let scratch = Scratch::new("pond-water-pending");
        let mut app = home(&scratch);
        assert!(!ponds_pending(app.world()));
        pond_in(&mut app, WEST);
        assert!(ponds_pending(app.world()));

        app.update();

        assert!(!ponds_pending(app.world()));
    }

    #[test]
    fn a_pond_whose_material_cannot_load_is_waited_for_no_longer() {
        let scratch = Scratch::new("pond-water-no-material");
        let mut app = home(&scratch);
        let server = app.world().resource::<AssetServer>().clone();
        let missing: Handle<StandardMaterial> = server.load("no-such-tower.glb#Material0/std");
        mesh(&mut app, &missing, STILL_WATER);
        assert!(ponds_pending(app.world()));

        let until = Instant::now() + Duration::from_secs(10);
        while !server.load_state(&missing).is_failed() {
            assert!(Instant::now() < until, "the load neither ends nor fails");
            app.update();
        }
        app.update();

        assert!(!ponds_pending(app.world()));
    }

    #[test]
    fn a_mesh_noted_twice_gets_one_material() {
        let scratch = Scratch::new("pond-water-twice");
        let mut app = home(&scratch);
        let plain = source(&mut app, WEST, Some(Handle::default()));
        let pond = mesh(&mut app, &plain, STILL_WATER);
        app.world_mut()
            .entity_mut(pond)
            .insert(MeshMaterial3d(plain));

        app.update();

        assert_eq!(app.world().resource::<Assets<PondMaterial>>().len(), 1);
    }

    #[test]
    fn a_broken_shader_gives_the_plain_water_back() {
        let scratch = Scratch::new("pond-water-broken");
        let mut app = home(&scratch);
        let plain = source(&mut app, WEST, Some(Handle::default()));
        let pond = mesh(&mut app, &plain, STILL_WATER);
        app.update();
        assert!(worn(&app, pond).is_some());

        app.world()
            .resource::<ShaderWatch<Still>>()
            .publish(ShaderReport::Failed("expected `;`".into()));
        app.update();
        let later = mesh(&mut app, &plain, STILL_WATER);
        app.update();

        for pond in [pond, later] {
            assert!(worn(&app, pond).is_none());
            let back = app.world().get::<MeshMaterial3d<StandardMaterial>>(pond);
            assert_eq!(back.map(|material| material.id()), Some(plain.id()));
        }
    }

    #[test]
    fn the_shader_builds_in_every_look_and_reads_the_uniform_in_order() {
        const PLAIN_HDR_VIEW: &[&str] = &["DEPTH_PREPASS"];
        const POND_MESH: &[&str] = &[
            "VERTEX_POSITIONS",
            "VERTEX_NORMALS",
            "VERTEX_UVS",
            "VERTEX_UVS_A",
            "VERTEX_COLORS",
            "VERTEX_OUTPUT_INSTANCE_INDEX",
            "VIEW_PROJECTION_PERSPECTIVE",
            "SHADOW_FILTER_METHOD_GAUSSIAN",
            "PREMULTIPLY_ALPHA",
            "BLEND_PREMULTIPLIED_ALPHA",
        ];
        let source = shader_build::source(SHADER_PATH);
        // Clear water writes no depth, so Bevy draws it without the ambient occlusion.
        let city_look: Vec<_> = shader_build::CITY_LOOK
            .iter()
            .copied()
            .filter(|def| *def != "SCREEN_SPACE_AMBIENT_OCCLUSION")
            .collect();
        for view in [shader_build::PLAIN_VIEW, PLAIN_HDR_VIEW, &city_look] {
            for more in [
                &[][..],
                &["VISIBILITY_RANGE_DITHER"],
                &["VERTEX_TANGENTS"],
                &["MOTION_VECTOR_PREPASS"],
            ] {
                shader_build::compile(SHADER_PATH, &source, &[POND_MESH, view, more], &[])
                    .unwrap_or_else(|error| panic!("{view:?} {more:?}: {error}"));
            }
        }

        let TypeInfo::Struct(uniform) = PondUniform::type_info() else {
            panic!("a struct");
        };
        assert_eq!(
            shader_build::wgsl_fields(&source, "PondUniform"),
            uniform.field_names()
        );
    }
}

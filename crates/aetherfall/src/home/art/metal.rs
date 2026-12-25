//! The metal of the two engine halls, and the bronze of the city's lanterns, mirrors the sky. Live
//! Home has no environment light, so a metal has nothing to mirror there and is nearly black. These
//! metals, and only they, wear `city_metal.wesl`, which adds what a metal would see: the sky of the
//! hour, a dark ground and the bright line of the horizon between them. A view with the golden look
//! has an environment light of its own, and there this adds nothing.
//!
//! A mesh of the city arrives with the glTF loader's `StandardMaterial`. One whose model named that
//! material as a hall metal takes the one `MetalMaterial` of its source instead, so meshes that
//! shared a material still share one. A metal shader that cannot be built puts every mesh back on
//! its plain material and logs one warning: the city stays readable without the shine.

use std::collections::BTreeMap;

use af_home::time::tick_of_day;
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

use super::{
    city,
    look::{Daylight, HomeLookSetting, ViewDaylight, view_carries_the_look},
    water::{ShaderWatch, WatchedShader},
};
use crate::{
    AppState,
    home::{
        HomeMode,
        driver::HomeGame,
        light::{daylight_fraction, daylight_pm},
    },
};

pub(in crate::home) type MetalMaterial = ExtendedMaterial<StandardMaterial, Mirror>;

pub(in crate::home) const SHADER_PATH: &str = "shaders/city_metal.wesl";

/// The names the models give the metals of the two engine halls and of the lanterns. A mesh wears
/// the metal by its name here and by nothing else: the houses' bronze and brass stay as they are.
const HALL_METALS: [&str; 6] = [
    "Works | Bronze",
    "Works | Roof",
    "Works | Iron",
    "Works | Gold",
    "Works | Boiler",
    "Lantern | Bronze",
];

/// The share of the mirrored surroundings the metals show by day. The owner has not yet chosen
/// between darker, half and shinier.
const SHINE: f32 = 0.5;
/// The share of the day's shine that is left at night.
const NIGHT_SHINE: f32 = 0.4;
/// How far the night sky's colours go to grey in what the metals mirror.
const NIGHT_GREY: f32 = 0.75;
/// What each linear channel adds to a colour's brightness (Rec. 709).
const LUMINANCE: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);

/// Bevy's standard surface with the mirrored surroundings on top.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(in crate::home) struct Mirror {
    #[uniform(50)]
    surroundings: Surroundings,
}

impl MaterialExtension for Mirror {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }
}

/// What `city_metal.wesl` reads, in its field order. The default mirrors nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, ShaderType, Reflect)]
pub(in crate::home) struct Surroundings {
    zenith: Vec3,
    strength: f32,
    horizon: Vec3,
    sky_light_cd_m2: f32,
    nadir: Vec3,
}

impl Surroundings {
    /// What the metals mirror in `daylight`: less of it the darker the night, and greyer.
    pub(super) fn of_the_hour(daylight: Daylight, darkness: f32) -> Self {
        let grey = NIGHT_GREY * darkness;
        Self {
            zenith: greyed(daylight.sky.zenith, grey),
            strength: SHINE * (1.0 + (NIGHT_SHINE - 1.0) * darkness),
            horizon: greyed(daylight.sky.horizon, grey),
            sky_light_cd_m2: daylight.sky_light_cd_m2,
            nadir: greyed(daylight.sky.nadir, grey),
        }
    }
}

/// The colour `share` of the way to a grey of the same brightness.
fn greyed(colour: Vec3, share: f32) -> Vec3 {
    colour.lerp(Vec3::splat(colour.dot(LUMINANCE)), share)
}

/// 0 by day and 1 at night, by the Home clock.
pub(super) fn darkness(game: &HomeGame) -> f32 {
    1.0 - daylight_fraction(daylight_pm(tick_of_day(game.sim.tick())))
}

/// The metal's shader, for the watch of its pipelines.
struct Metal;

impl WatchedShader for Metal {
    const PATH: &'static str = SHADER_PATH;
}

/// Meshes that took a plain material and may be a hall's metal, not looked at yet.
#[derive(Resource, Default)]
struct Arrivals(Vec<Entity>);

/// The one metal material of each plain source material.
#[derive(Resource, Default)]
struct Metals(BTreeMap<AssetId<StandardMaterial>, Handle<MetalMaterial>>);

impl Metals {
    /// The one metal material of `source`, made on first use.
    fn of_source(
        &mut self,
        source: AssetId<StandardMaterial>,
        plain: &StandardMaterial,
        materials: &mut Assets<MetalMaterial>,
    ) -> Handle<MetalMaterial> {
        self.0
            .entry(source)
            .or_insert_with(|| materials.add(metal_copy(plain)))
            .clone()
    }
}

/// The source's every setting and map, mirroring nothing until the hour is known.
fn metal_copy(plain: &StandardMaterial) -> MetalMaterial {
    ExtendedMaterial {
        base: plain.clone(),
        extension: Mirror {
            surroundings: Surroundings::default(),
        },
    }
}

/// The plain material a mesh wore before it took the metal: the way back.
#[derive(Component)]
struct PlainSource(Handle<StandardMaterial>);

#[derive(Resource)]
struct MetalShader(Handle<Shader>);

/// The metal shader cannot be built, so the halls keep their plain materials.
#[derive(Resource)]
struct MetalUnavailable;

pub(in crate::home) fn add(app: &mut App) {
    if app.is_plugin_added::<PbrPlugin>() {
        app.add_plugins(MaterialPlugin::<MetalMaterial>::default());
        let shader = app.world().resource::<AssetServer>().load(SHADER_PATH);
        app.insert_resource(MetalShader(shader));
    } else {
        app.init_asset::<MetalMaterial>();
    }
    ShaderWatch::<Metal>::add_to(app);
    app.init_resource::<Arrivals>()
        .init_resource::<Metals>()
        .add_observer(note_arrival);
    let available = || not(resource_exists::<MetalUnavailable>);
    app.add_systems(
        PostUpdate,
        (
            give_up_on_a_broken_shader.run_if(available()),
            drop_metals_without_a_source,
            swap_in_metal.run_if(available()),
            follow_the_hour
                .run_if(in_state(AppState::Home))
                .run_if(resource_exists::<HomeGame>),
            report_metal_meshes
                .run_if(in_state(AppState::Home))
                .run_if(city::ready),
        )
            .chain()
            .before(AssetEventSystems),
    );
}

/// Every mesh that takes a plain material, whenever it arrives, so that no frame has to scan them.
/// Its model's name for the material is looked at later: it may not be there yet.
fn note_arrival(
    inserted: On<Insert<MeshMaterial3d<StandardMaterial>>>,
    unavailable: Option<Res<MetalUnavailable>>,
    mut arrivals: ResMut<Arrivals>,
) {
    if unavailable.is_none() {
        arrivals.0.push(inserted.entity);
    }
}

fn is_hall_metal(name: &str) -> bool {
    HALL_METALS.contains(&name)
}

/// Whether one of the `noted` meshes still wears a plain material that `is_to_be_replaced`, given
/// the material and its model's name for it: what Home's cover waits for, here and for the stone.
pub(in crate::home) fn still_plain(
    world: &World,
    noted: &[Entity],
    is_to_be_replaced: impl Fn(&Handle<StandardMaterial>, Option<&str>) -> bool,
) -> bool {
    noted.iter().any(|&mesh| {
        let name = world.get::<GltfMaterialName>(mesh);
        let name = name.map(|name| name.0.as_str());
        world
            .get::<MeshMaterial3d<StandardMaterial>>(mesh)
            .is_some_and(|MeshMaterial3d(source)| is_to_be_replaced(source, name))
    })
}

/// Whether a noted hall mesh still wears its plain material. A shader given up on notes no mesh.
pub(in crate::home) fn pending(world: &World) -> bool {
    world.get_resource::<Arrivals>().is_some_and(|arrivals| {
        still_plain(world, &arrivals.0, |_, name| {
            name.is_some_and(is_hall_metal)
        })
    })
}

/// What the app knows of the metal shader's file. A headless app loads none.
#[derive(SystemParam)]
struct ShaderFile<'w> {
    shader: Option<Res<'w, MetalShader>>,
    server: Option<Res<'w, AssetServer>>,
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

/// Every mesh that wears the metal or is noted for it, and the metals in use.
#[derive(SystemParam)]
struct Halls<'w, 's> {
    wearing: Query<
        'w,
        's,
        (
            Entity,
            &'static PlainSource,
            Has<MeshMaterial3d<StandardMaterial>>,
        ),
    >,
    metals: ResMut<'w, Metals>,
    arrivals: ResMut<'w, Arrivals>,
}

impl Halls<'_, '_> {
    /// Gives every mesh its own material back. A plain material that other code put on a mesh
    /// meanwhile wins.
    fn restore_plain(&mut self, commands: &mut Commands) {
        for (mesh, plain, replaced) in &self.wearing {
            let mut mesh = commands.entity(mesh);
            mesh.remove::<(MeshMaterial3d<MetalMaterial>, PlainSource)>();
            if !replaced {
                mesh.insert(MeshMaterial3d(plain.0.clone()));
            }
        }
        self.metals.0.clear();
        self.arrivals.0.clear();
    }
}

fn give_up_on_a_broken_shader(
    mut commands: Commands,
    file: ShaderFile,
    watch: Res<ShaderWatch<Metal>>,
    time: Res<Time<Real>>,
    mut retried_s: Local<f32>,
    backlog: Option<Res<PipelineBacklog>>,
    mut halls: Halls,
) {
    let report = watch.report();
    *retried_s = report.retried_s(*retried_s, time.delta_secs());
    let Some(reason) = report.give_up_if_broken(
        file.load_state(),
        *retried_s,
        backlog.as_deref(),
        &mut commands,
    ) else {
        return;
    };
    warn!(
        "City metals: the shader cannot be built, the halls keep their plain materials: {reason}"
    );
    // Before the plain materials return, so that their arrival is not noted again.
    commands.insert_resource(MetalUnavailable);
    halls.restore_plain(&mut commands);
}

/// A source that is gone takes its metal with it.
fn drop_metals_without_a_source(mut metals: ResMut<Metals>, plain: Res<Assets<StandardMaterial>>) {
    metals.0.retain(|source, _| plain.contains(*source));
}

/// A mesh with a plain material and the name its model gave that material.
type NamedMeshes<'w, 's> = Query<
    'w,
    's,
    (
        &'static MeshMaterial3d<StandardMaterial>,
        &'static GltfMaterialName,
    ),
    With<Mesh3d>,
>;

/// Gives each noted hall mesh its source's metal material. Until the shader has loaded the meshes
/// stay noted: a metal pipeline would only wait for it.
fn swap_in_metal(
    mut commands: Commands,
    mut arrivals: ResMut<Arrivals>,
    mut metals: ResMut<Metals>,
    meshes: NamedMeshes,
    plain: Res<Assets<StandardMaterial>>,
    mut materials: ResMut<Assets<MetalMaterial>>,
    file: ShaderFile,
) {
    if file.not_loaded_yet() {
        return;
    }
    for mesh in std::mem::take(&mut arrivals.0) {
        let Ok((MeshMaterial3d(source), name)) = meshes.get(mesh) else {
            continue;
        };
        if !is_hall_metal(&name.0) {
            continue;
        }
        let Some(material) = plain.get(source) else {
            arrivals.0.push(mesh);
            continue;
        };
        let metal = metals.of_source(source.id(), material, &mut materials);
        commands
            .entity(mesh)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert((MeshMaterial3d(metal), PlainSource(source.clone())));
    }
}

/// Keeps what the metals mirror at the sky of the hour. A material is written only when that
/// changed, so a still hour prepares nothing again.
fn follow_the_hour(
    view: ViewDaylight,
    mode: Res<HomeMode>,
    golden: Res<HomeLookSetting>,
    game: Res<HomeGame>,
    metals: Res<Metals>,
    mut materials: ResMut<Assets<MetalMaterial>>,
) {
    // The golden look brings a sky of its own.
    let now = if view_carries_the_look(*mode, *golden) {
        Surroundings::default()
    } else {
        Surroundings::of_the_hour(view.now(), darkness(&game))
    };
    for metal in metals.0.values() {
        let is_stale = materials
            .get(metal)
            .is_some_and(|material| material.extension.surroundings != now);
        if is_stale && let Some(mut material) = materials.get_mut(metal) {
            material.extension.surroundings = now;
        }
    }
}

/// Says once, when the city is drawn and no mesh is left to look at, how many mirror the sky.
fn report_metal_meshes(
    wearing: Query<(), With<MeshMaterial3d<MetalMaterial>>>,
    arrivals: Res<Arrivals>,
    mut reported: Local<bool>,
) {
    if !*reported && arrivals.0.is_empty() {
        *reported = true;
        info!(
            "City metals: {} meshes mirror the sky",
            wearing.iter().count()
        );
    }
}

#[cfg(test)]
pub(in crate::home) fn test_metal_material() -> MetalMaterial {
    metal_copy(&StandardMaterial::default())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use af_home::time::HomeTick;
    use bevy::{
        asset::UntypedAssetId, ecs::schedule::SingleThreadedExecutor, state::app::StatesPlugin,
        time::TimeUpdateStrategy,
    };
    use gt_settings::SetGameValue;

    use super::{
        super::{
            city::StrandedPipelines,
            look::{HOME_LOOK_SETTING, home_daylight_at},
            water::ShaderReport,
        },
        *,
    };
    use crate::{
        home::{
            live_home_app,
            tests::{add_headless_visibility, stand_the_clock_at, store_the_golden_light},
        },
        tests::{Scratch, logged_by},
    };

    const NOON: HomeTick = 100;
    const NIGHT: HomeTick = 200;

    /// The metal as `add` wires it, in an app without a renderer.
    fn metal_app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin));
        app.init_asset::<Image>()
            .init_asset::<Shader>()
            .init_asset::<StandardMaterial>()
            .init_resource::<HomeLookSetting>()
            .insert_resource(HomeMode::Live)
            .insert_state(AppState::Home);
        add(&mut app);
        app
    }

    /// Runs the schedule that logs on the test's thread, where `logged_by` listens.
    fn log_on_this_thread(app: &mut App) {
        app.edit_schedule(PostUpdate, |schedule| {
            schedule.set_executor(SingleThreadedExecutor::new());
        });
    }

    fn source(app: &mut App) -> Handle<StandardMaterial> {
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                metallic: 1.0,
                ..default()
            })
    }

    /// A mesh whose model named its material `name`, if it named it at all.
    fn mesh(app: &mut App, material: &Handle<StandardMaterial>, name: Option<&str>) -> Entity {
        let mut mesh = app
            .world_mut()
            .spawn((Mesh3d::default(), MeshMaterial3d(material.clone())));
        if let Some(name) = name {
            mesh.insert(GltfMaterialName(name.to_owned()));
        }
        mesh.id()
    }

    fn metal_of(app: &App, mesh: Entity) -> Option<AssetId<MetalMaterial>> {
        app.world()
            .get::<MeshMaterial3d<MetalMaterial>>(mesh)
            .map(|material| material.0.id())
    }

    fn plain_of(app: &App, mesh: Entity) -> Option<AssetId<StandardMaterial>> {
        app.world()
            .get::<MeshMaterial3d<StandardMaterial>>(mesh)
            .map(|material| material.0.id())
    }

    fn worn_metal(app: &App, mesh: Entity) -> &MetalMaterial {
        let id = metal_of(app, mesh).expect("a metal material");
        app.world()
            .resource::<Assets<MetalMaterial>>()
            .get(id)
            .expect("the metal material")
    }

    fn mirrored_by(app: &App, mesh: Entity) -> Surroundings {
        worn_metal(app, mesh).extension.surroundings
    }

    /// What Home's cover still misses, and the materials it names, with all uploaded and built.
    fn cover_misses(app: &mut App) -> (Vec<&'static str>, Vec<(&'static str, UntypedAssetId)>) {
        let mut pending = Vec::new();
        let ready = crate::home::picture_prepared(
            app.world_mut(),
            |_| true,
            |_| true,
            |_| true,
            &mut pending,
        );
        let missing = ready
            .into_iter()
            .filter_map(|(name, ready)| (!ready).then_some(name))
            .collect();
        (missing, pending)
    }

    #[test]
    fn only_a_mesh_named_as_a_hall_metal_takes_the_metal() {
        let mut app = metal_app();
        let plain = source(&mut app);
        let halls = [
            "Works | Bronze",
            "Works | Roof",
            "Works | Iron",
            "Works | Gold",
            "Works | Boiler",
            "Lantern | Bronze",
        ]
        .map(|name| mesh(&mut app, &plain, Some(name)));
        let others = [
            Some("Houses | Bronze"),
            Some("Orrery | Drawn bronze.002"),
            Some("Works | Room"),
            Some("Works | Hall stone"),
            None,
        ]
        .map(|name| mesh(&mut app, &plain, name));

        app.update();

        for hall in halls {
            assert!(metal_of(&app, hall).is_some());
            assert_eq!(plain_of(&app, hall), None, "one material per mesh");
        }
        for other in others {
            assert_eq!(metal_of(&app, other), None);
            assert_eq!(plain_of(&app, other), Some(plain.id()));
        }
    }

    #[test]
    fn the_metal_keeps_the_sources_maps_and_settings() {
        let mut app = metal_app();
        let plain = source(&mut app);
        let map: Handle<Image> = app.world().resource::<AssetServer>().load("bronze.png");
        {
            let mut materials = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
            let mut material = materials.get_mut(&plain).expect("the source");
            material.base_color_texture = Some(map.clone());
            material.metallic_roughness_texture = Some(map.clone());
            material.perceptual_roughness = 0.7;
        }
        let hall = mesh(&mut app, &plain, Some("Works | Bronze"));

        app.update();

        let base = &worn_metal(&app, hall).base;
        assert_eq!(base.base_color_texture, Some(map.clone()));
        assert_eq!(base.metallic_roughness_texture, Some(map));
        assert_eq!(base.metallic, 1.0);
        assert_eq!(base.perceptual_roughness, 0.7);
    }

    #[test]
    fn meshes_of_one_source_share_one_metal_and_a_gone_source_drops_it() {
        let mut app = metal_app();
        let bronze = source(&mut app);
        let gold = source(&mut app);
        let first = mesh(&mut app, &bronze, Some("Works | Bronze"));
        let second = mesh(&mut app, &bronze, Some("Works | Bronze"));
        let third = mesh(&mut app, &gold, Some("Works | Gold"));
        app.update();
        assert_eq!(metal_of(&app, first), metal_of(&app, second));
        assert_ne!(metal_of(&app, first), metal_of(&app, third));
        assert_eq!(app.world().resource::<Assets<MetalMaterial>>().len(), 2);

        app.world_mut().despawn(third);
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .remove(&gold);
        app.update();
        app.update();

        let kept = &app.world().resource::<Metals>().0;
        assert_eq!(kept.keys().collect::<Vec<_>>(), [&bronze.id()]);
        assert_eq!(app.world().resource::<Assets<MetalMaterial>>().len(), 1);
    }

    #[test]
    fn a_hall_mesh_waits_for_its_source_material() {
        let mut app = metal_app();
        let plain = source(&mut app);
        let late = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .remove(&plain)
            .expect("the source");
        let hall = mesh(&mut app, &plain, Some("Works | Iron"));
        app.update();
        assert_eq!(metal_of(&app, hall), None);
        assert!(pending(app.world()));

        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .insert(&plain, late)
            .expect("the handle is alive");
        app.update();

        assert!(metal_of(&app, hall).is_some());
        assert!(!pending(app.world()));
    }

    #[test]
    fn the_cover_waits_while_a_noted_hall_mesh_is_plain_and_knows_the_metal_after() {
        let mut app = metal_app();
        app.insert_resource(MetalShader(Handle::default()));
        let plain = source(&mut app);
        mesh(&mut app, &plain, Some("Houses | Bronze"));
        app.update();
        assert!(!pending(app.world()), "no hall metal to wait for");

        let hall = mesh(&mut app, &plain, Some("Works | Gold"));
        app.update();
        assert!(pending(app.world()), "while the shader loads");
        assert_eq!(metal_of(&app, hall), None);

        app.world_mut().remove_resource::<MetalShader>();
        app.update();

        assert!(metal_of(&app, hall).is_some());
        assert!(!pending(app.world()));
        assert_eq!(cover_misses(&mut app), (vec![], vec![]));
    }

    #[test]
    fn homes_cover_names_the_hall_metals_while_one_is_plain() {
        let scratch = Scratch::new("city-metal-cover");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        app.insert_resource(MetalShader(Handle::default()));
        let plain = source(&mut app);
        mesh(&mut app, &plain, Some("Works | Roof"));
        app.update();

        assert!(crate::home::picture_pending(app.world_mut()).contains(&"hall metals"));

        app.world_mut().remove_resource::<MetalShader>();
        app.update();

        assert!(!crate::home::picture_pending(app.world_mut()).contains(&"hall metals"));
    }

    #[test]
    fn the_city_says_once_how_many_meshes_mirror_the_sky() {
        for (case, names, line) in [
            (
                "city-metal-line-halls",
                &["Works | Bronze", "Works | Iron"][..],
                "City metals: 2 meshes mirror the sky",
            ),
            (
                "city-metal-line-none",
                &["Houses | Bronze"][..],
                "City metals: 0 meshes mirror the sky",
            ),
        ] {
            let scratch = Scratch::new(case);
            let mut app = metal_app();
            log_on_this_thread(&mut app);
            let plain = source(&mut app);
            for &name in names {
                mesh(&mut app, &plain, Some(name));
            }

            let log = logged_by(&scratch, || (0..3).for_each(|_| app.update()));

            assert_eq!(log.matches("City metals:").count(), 1, "{log}");
            assert!(log.contains(line), "{log}");
        }
    }

    #[test]
    fn a_broken_shader_puts_the_plain_materials_back_with_one_warning() {
        let scratch = Scratch::new("city-metal-broken-shader");
        let mut app = metal_app();
        log_on_this_thread(&mut app);
        let plain = source(&mut app);
        let hall = mesh(&mut app, &plain, Some("Works | Boiler"));
        app.update();
        assert!(metal_of(&app, hall).is_some());

        app.world()
            .resource::<ShaderWatch<Metal>>()
            .publish(ShaderReport::Failed("expected `;`".into()));
        let mut later = None;
        let log = logged_by(&scratch, || {
            app.update();
            later = Some(mesh(&mut app, &plain, Some("Works | Boiler")));
            app.update();
            app.update();
        });

        for mesh in [hall, later.expect("a later mesh")] {
            assert_eq!(plain_of(&app, mesh), Some(plain.id()));
            assert_eq!(metal_of(&app, mesh), None);
        }
        let warnings = log
            .lines()
            .filter(|line| line.contains("WARN") && line.contains("City metals:"))
            .count();
        assert_eq!(warnings, 1, "{log}");
        assert!(log.contains("expected `;`"), "{log}");
        assert!(!pending(app.world()));
        assert_eq!(cover_misses(&mut app), (vec![], vec![]));
        assert!(app.world().resource::<Metals>().0.is_empty());
    }

    #[test]
    fn a_shader_retried_past_the_limit_is_given_up_and_its_pipelines_stranded() {
        let mut app = metal_app();
        let frame = Duration::from_millis(100);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
        let backlog = PipelineBacklog::default();
        backlog.publish(2);
        app.insert_resource(backlog.clone());
        let plain = source(&mut app);
        let hall = mesh(&mut app, &plain, Some("Works | Bronze"));
        app.update();
        let watch = app.world().resource::<ShaderWatch<Metal>>().clone();
        watch.publish(ShaderReport::Retrying("an import is missing".into()));

        // Ten frames of a tenth of a second are a second.
        let short = (city::FLOW_SHADER_RETRY_LIMIT_S as u32 - 1) * 10;
        (0..short).for_each(|_| app.update());
        assert!(metal_of(&app, hall).is_some(), "still within the limit");
        (0..20).for_each(|_| app.update());

        assert_eq!(plain_of(&app, hall), Some(plain.id()));
        let stranded = *app.world().resource::<StrandedPipelines>();
        assert_eq!(stranded.still_compiling(backlog.pending()), 0);
    }

    fn hall_in(app: &mut App) -> Entity {
        let plain = source(app);
        mesh(app, &plain, Some("Works | Bronze"))
    }

    #[test]
    fn by_day_the_metal_mirrors_the_hours_sky_and_by_night_less_of_a_greyer_one() {
        let scratch = Scratch::new("city-metal-day-and-night");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        let hall = hall_in(&mut app);

        stand_the_clock_at(&mut app, NOON);
        let noon = mirrored_by(&app, hall);
        let day = home_daylight_at(NOON);
        assert_eq!(
            (noon.zenith, noon.horizon, noon.nadir),
            (day.sky.zenith, day.sky.horizon, day.sky.nadir)
        );
        assert_eq!(noon.strength, SHINE);
        assert_eq!(noon.sky_light_cd_m2, day.sky_light_cd_m2);

        stand_the_clock_at(&mut app, NIGHT);
        let night = mirrored_by(&app, hall);
        let sky = home_daylight_at(NIGHT).sky;
        assert!((night.strength - SHINE * NIGHT_SHINE).abs() < 1e-6);
        let blue = |colour: Vec3| colour.z - colour.x;
        assert!(blue(night.zenith) < blue(sky.zenith) / 2.0, "greyer");
        assert!(blue(night.zenith) > 0.0, "and still a blue night");
    }

    #[test]
    fn a_view_with_a_sky_of_its_own_adds_nothing() {
        let scratch = Scratch::new("city-metal-golden");
        store_the_golden_light(&scratch, "off");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        let hall = hall_in(&mut app);
        stand_the_clock_at(&mut app, NOON);
        assert_ne!(mirrored_by(&app, hall), Surroundings::default());

        app.world_mut().write_message(SetGameValue {
            key: HOME_LOOK_SETTING.to_owned(),
            value: "on".to_owned(),
        });
        for tick in [NOON, NIGHT] {
            stand_the_clock_at(&mut app, tick);
            assert_eq!(mirrored_by(&app, hall), Surroundings::default());
        }
    }

    #[test]
    fn rock_city_over_the_live_month_adds_nothing() {
        let scratch = Scratch::new("city-metal-preview");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        let hall = hall_in(&mut app);
        stand_the_clock_at(&mut app, NOON);
        assert_ne!(mirrored_by(&app, hall), Surroundings::default());

        app.insert_resource(HomeMode::Preview);
        app.update();

        assert_eq!(mirrored_by(&app, hall), Surroundings::default());
    }

    #[test]
    fn an_unchanged_hour_writes_no_material() {
        let scratch = Scratch::new("city-metal-still-hour");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        hall_in(&mut app);
        stand_the_clock_at(&mut app, NOON);
        app.update();
        let mut cursor = app
            .world()
            .resource::<Messages<AssetEvent<MetalMaterial>>>()
            .get_cursor_current();
        let mut writes = |app: &mut App| {
            app.update();
            let events = app
                .world()
                .resource::<Messages<AssetEvent<MetalMaterial>>>();
            cursor
                .read(events)
                .filter(|event| matches!(event, AssetEvent::Modified { .. }))
                .count()
        };

        assert_eq!((0..5).map(|_| writes(&mut app)).sum::<usize>(), 0);

        stand_the_clock_at(&mut app, NIGHT);
        assert!(writes(&mut app) > 0, "a new hour is written");
    }
}

//! The two banners on the front of the Weigh House: cloth that curls slowly, in one of three
//! designs, which the Month chooses.
//!
//! - **Which.** Every mesh whose model named its material [`CLOTH`]. Each banner is a mesh of its
//!   own, without its rod, and lies in its corners where it hangs in the city: the western one at a
//!   negative x. The material's colour picture holds the three designs side by side, in the
//!   order of [`Design`], and the mesh's UV runs over one of them; its other maps serve all three.
//! - **The curls** are `banner_cloth.wesl`'s, in the time of Home's moving air (`WeatherClock`):
//!   Pause, Settings and Reduce Motion hold them. The two banners never move in step ([`Side`]).
//! - **The design** follows from what the Month's Ledger holds ([`HANGS_WHILE`]), so the save needs
//!   nothing of its own. When it changes, the new cloth comes down over the old one behind one thick
//!   curl, on the eastern banner a little later. With Reduce Motion it fades in where it hangs. On
//!   entering Home, as after a load, the right one hangs already.
//! - **A broken shader** gives the banners their plain material back, with one warning.
//! - **`gt_*`.** None fits: the template has no cloth.

use std::time::Duration;

use af_home::ledger::{DiscoveryState, Ledger};
use bevy::{
    asset::{AssetEventSystems, LoadState},
    camera::{primitives::Aabb, visibility::NoAutoAabb},
    ecs::{query::QueryData, system::SystemParam},
    gltf::GltfMaterialName,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialPlugin, PbrPlugin},
    prelude::*,
    render::render_resource::{AsBindGroup, ShaderType},
    shader::ShaderRef,
};
use gt_gpu::PipelineBacklog;
use gt_settings::{ReduceMotion, settings_closed};

use super::{
    metal::still_plain,
    sky::WeatherClock,
    water::{ShaderWatch, WatchedShader},
};
use crate::{AppState, home::driver::HomeGame, pause::pause_closed};

pub(in crate::home) type BannerMaterial = ExtendedMaterial<StandardMaterial, Cloth>;

const SHADER_PATH: &str = "shaders/banner_cloth.wesl";
/// The name the model gives the banners' cloth.
const CLOTH: &str = "Weigh House | Banner cloth";

/// What a banner shows, in the order of the designs in its picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Design {
    /// Saffron, with the star over the scales.
    Saffron,
    /// Petrol, with the star, the scales and a line of small stars.
    Petrol,
    /// Wine red, with the sun ring.
    WineRed,
}

/// The design of ordinary days.
const ORDINARY: Design = Design::Saffron;
type TrueOfTheMonth = fn(&Ledger) -> bool;
/// What else hangs, and while what is true of the Month. The first that is true counts.
const HANGS_WHILE: [(Design, TrueOfTheMonth); 2] = [
    (Design::WineRed, a_weighing_is_undecided),
    (Design::Petrol, a_proved_finding_waits),
];

fn a_weighing_is_undecided(ledger: &Ledger) -> bool {
    ledger
        .weighing
        .as_ref()
        .is_some_and(|weighing| weighing.result.is_none())
}

/// From its proof until its Weighing is set, or until it is settled without one.
fn a_proved_finding_waits(ledger: &Ledger) -> bool {
    ledger
        .discoveries
        .values()
        .any(|state| matches!(state, DiscoveryState::Proved | DiscoveryState::Sealed))
}

fn design_of(ledger: &Ledger) -> Design {
    HANGS_WHILE
        .iter()
        .find(|(_, is_true)| is_true(ledger))
        .map_or(ORDINARY, |&(design, _)| design)
}

/// How long the long and the short waves take to run by, in seconds.
const WAVES_S: [f64; 2] = [9.0, 7.0];
/// How long the free end hangs straight and how far it then turns, in seconds and degrees. The
/// lengths are uneven, so that no beat shows; after the last the round starts again.
const TURNS: [(f64, f32); 4] = [(27.0, 35.0), (38.0, -28.0), (31.0, 22.0), (40.0, -35.0)];
/// How long the end takes to turn and come back.
const TURN_S: f64 = 12.0;

/// How long a new cloth takes to come down, and to fade in where motion is reduced.
const COMES_DOWN: Duration = Duration::from_secs(10);
const FADES_IN: Duration = Duration::from_millis(1_500);
/// How far over the upper edge and under the lowest point the curl is no longer seen.
const CURL_CLEAR_M: f32 = 5.0;

/// The shader's constants of the same names, for the bounds of the moving cloth.
const SWAY_M: f32 = 0.9;
const CURL_M: f32 = 0.8;

/// The banners seen from the front: what keeps them out of step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    West,
    East,
}

impl Side {
    fn of(middle_x: f32) -> Self {
        if middle_x < 0.0 {
            Self::West
        } else {
            Self::East
        }
    }

    /// Where the banner is in its own round after Home's air has moved for `air`.
    fn cloth_time(self, air: Duration) -> Duration {
        match self {
            Self::West => air,
            Self::East => air.mul_f64(0.94) + Duration::from_secs(61),
        }
    }

    /// How long after the event the new cloth sets out.
    fn waits(self) -> Duration {
        match self {
            Self::West => Duration::ZERO,
            Self::East => Duration::from_secs(2),
        }
    }
}

/// Bevy's standard surface on a cloth that moves and shows one of the designs.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub(in crate::home) struct Cloth {
    #[uniform(50)]
    banner: BannerUniform,
    #[texture(51)]
    #[sampler(52)]
    designs: Handle<Image>,
}

impl Cloth {
    pub(in crate::home) fn designs(&self) -> &Handle<Image> {
        &self.designs
    }
}

impl MaterialExtension for Cloth {
    fn vertex_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn deferred_vertex_shader() -> ShaderRef {
        SHADER_PATH.into()
    }
}

/// What `banner_cloth.wesl` reads, in its field order.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType, Reflect)]
struct BannerUniform {
    top: Vec3,
    length_m: f32,
    now: Vec4,
    before: Vec4,
    designs: Vec2,
    faded: f32,
}

/// How a new design takes the place of the old one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// Behind the curl.
    ComesDown,
    /// On the spot, for reduced motion.
    FadesIn,
}

impl Way {
    fn chosen_by(reduced: Option<&ReduceMotion>) -> Self {
        if reduced.is_some_and(ReduceMotion::on) {
            Self::FadesIn
        } else {
            Self::ComesDown
        }
    }

    fn lasts(self) -> Duration {
        match self {
            Self::ComesDown => COMES_DOWN,
            Self::FadesIn => FADES_IN,
        }
    }
}

/// A new design on its way. It ends in the way it set out, whatever the setting says meanwhile.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Change {
    to: Design,
    way: Way,
    /// Since the event. The new cloth sets out after [`Side::waits`].
    running: Duration,
}

/// The cloth of one banner on its mesh, and the way back to its plain material.
#[derive(Component)]
struct Banner {
    plain: Handle<StandardMaterial>,
    side: Side,
    /// None until [`hang_the_due_design`] has asked the Month.
    hanging: Option<Design>,
    change: Option<Change>,
}

/// How far a change shows on a cloth.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    upper: Design,
    lower: Design,
    /// How far down the curl is. It lies out of sight while nothing comes down.
    curl_m: f32,
    faded: f32,
}

impl Shown {
    fn only(design: Design) -> Self {
        Self {
            upper: design,
            lower: design,
            curl_m: -CURL_CLEAR_M,
            faded: 0.0,
        }
    }
}

impl Banner {
    /// Carries a change on by `step` and begins one, in the way `way`, when another design is due
    /// than hangs. One that has begun is brought to its end first.
    fn follow(&mut self, due: Design, step: Duration, way: Way) {
        if let Some(change) = &mut self.change {
            change.running += step;
            if change.running >= self.side.waits() + change.way.lasts() {
                self.hanging = Some(change.to);
                self.change = None;
            }
        } else if self.hanging.is_some_and(|hanging| hanging != due) {
            self.change = Some(Change {
                to: due,
                way,
                running: Duration::ZERO,
            });
        }
    }

    /// What of its change a cloth `length_m` long shows.
    fn shown(&self, length_m: f32) -> Shown {
        let hanging = self.hanging.unwrap_or(ORDINARY);
        let Some(Change { to, way, running }) = self.change else {
            return Shown::only(hanging);
        };
        let under_way = running.saturating_sub(self.side.waits());
        let share = under_way.div_duration_f32(way.lasts());
        let on_the_way = Shown {
            upper: to,
            ..Shown::only(hanging)
        };
        match way {
            Way::ComesDown => Shown {
                curl_m: gently(-CURL_CLEAR_M, length_m + CURL_CLEAR_M, share),
                ..on_the_way
            },
            Way::FadesIn => Shown {
                faded: gently(0.0, 1.0, share),
                ..on_the_way
            },
        }
    }
}

/// From `from` to `to`, setting out and arriving at rest.
fn gently(from: f32, to: f32, share: f32) -> f32 {
    EasingCurve::new(from, to, EaseFunction::SmoothStep).sample_clamped(share)
}

/// How far the two waves have run after `time`, in waves, and the turn of the free end in radians.
/// Wrapped in double precision before the shader's single precision sees it.
fn curls_after(time: Duration) -> Vec3 {
    let seconds = time.as_secs_f64();
    let [long, short] = WAVES_S.map(|wave_s| (seconds / wave_s).fract() as f32);
    Vec3::new(long, short, turn_after(seconds))
}

fn turn_after(seconds: f64) -> f32 {
    let round_s: f64 = TURNS
        .iter()
        .map(|(straight_s, _)| straight_s + TURN_S)
        .sum();
    let mut into_s = seconds % round_s;
    for (straight_s, turn_deg) in TURNS {
        if into_s < straight_s + TURN_S {
            let share = ((into_s - straight_s) / TURN_S).max(0.0);
            let there_and_back = (share * std::f64::consts::PI).sin().powi(2);
            return turn_deg.to_radians() * there_and_back as f32;
        }
        into_s -= straight_s + TURN_S;
    }
    0.0
}

/// The banners' cloth, as far as its shader's pipelines are watched.
struct Curling;

impl WatchedShader for Curling {
    const PATH: &'static str = SHADER_PATH;
}

/// Meshes that took a plain material and may be a banner's cloth, not looked at yet.
#[derive(Resource, Default)]
struct Arrivals(Vec<Entity>);

#[derive(Resource)]
struct BannerShader(Handle<Shader>);

/// The shader cannot be built, so the banners keep their plain material.
#[derive(Resource)]
struct BannersUnavailable;

pub(in crate::home) fn add(app: &mut App) {
    if app.is_plugin_added::<PbrPlugin>() {
        app.add_plugins(MaterialPlugin::<BannerMaterial>::default());
        let shader = app.world().resource::<AssetServer>().load(SHADER_PATH);
        app.insert_resource(BannerShader(shader));
    } else {
        app.init_asset::<BannerMaterial>();
    }
    ShaderWatch::<Curling>::add_to(app);
    app.init_resource::<Arrivals>()
        .add_observer(note_arrival)
        .add_systems(OnEnter(AppState::Home), forget_what_hangs)
        .add_systems(
            Update,
            follow_the_month
                .run_if(in_state(AppState::Home))
                .run_if(resource_exists::<HomeGame>)
                .run_if(pause_closed)
                .run_if(settings_closed()),
        )
        .add_systems(
            PostUpdate,
            (
                give_up_on_a_broken_shader,
                dress_the_banners.run_if(resource_exists::<Assets<StandardMaterial>>),
                (hang_the_due_design, move_the_cloth)
                    .chain()
                    .run_if(in_state(AppState::Home))
                    .run_if(resource_exists::<HomeGame>),
            )
                .chain()
                .run_if(not(resource_exists::<BannersUnavailable>))
                .before(AssetEventSystems),
        );
}

/// Every mesh that takes a plain material, so that no frame has to scan them. Its model's name for
/// the material is looked at later: it may not be there yet.
fn note_arrival(
    inserted: On<Insert<MeshMaterial3d<StandardMaterial>>>,
    unavailable: Option<Res<BannersUnavailable>>,
    mut arrivals: ResMut<Arrivals>,
) {
    if unavailable.is_none() {
        arrivals.0.push(inserted.entity);
    }
}

/// Whether a noted banner still wears its plain cloth: what Home's cover waits for.
pub(in crate::home) fn pending(world: &World) -> bool {
    world
        .get_resource::<Arrivals>()
        .is_some_and(|arrivals| still_plain(world, &arrivals.0, |_, name| name == Some(CLOTH)))
}

/// What the app knows of the banners' shader. A headless app loads no file.
#[derive(SystemParam)]
struct ShaderFile<'w> {
    shader: Option<Res<'w, BannerShader>>,
    server: Option<Res<'w, AssetServer>>,
    watch: Res<'w, ShaderWatch<Curling>>,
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
    banners: Query<(Entity, &Banner, Has<MeshMaterial3d<StandardMaterial>>)>,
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
    warn!("City banners: the shader cannot be built, the banners keep their plain cloth: {reason}");
    // Before the plain materials return, so that their arrival is not noted again.
    commands.insert_resource(BannersUnavailable);
    arrivals.0.clear();
    for (mesh, banner, was_replaced) in &banners {
        let mut mesh = commands.entity(mesh);
        mesh.remove::<(MeshMaterial3d<BannerMaterial>, Banner)>();
        if !was_replaced {
            mesh.insert(MeshMaterial3d(banner.plain.clone()));
        }
    }
}

/// The plain cloth with its designs handed to the banners' shader. None without them.
fn cloth(plain: &StandardMaterial, rest: &Aabb) -> Option<BannerMaterial> {
    let mut base = plain.clone();
    let designs = base.base_color_texture.take()?;
    let still = Vec3::ZERO.extend(-CURL_CLEAR_M);
    Some(ExtendedMaterial {
        base,
        extension: Cloth {
            banner: BannerUniform {
                top: Vec3::from(rest.center) + Vec3::Y * rest.half_extents.y,
                length_m: 2.0 * rest.half_extents.y,
                now: still,
                before: still,
                designs: Vec2::ZERO,
                faded: 0.0,
            },
            designs,
        },
    })
}

/// The box that holds a cloth of `rest` however it moves.
fn moving_bounds(rest: &Aabb) -> Aabb {
    let widest_turn = TURNS
        .iter()
        .map(|(_, turn_deg)| turn_deg.abs().to_radians().sin())
        .fold(0.0, f32::max);
    let mut bounds = *rest;
    bounds.half_extents.z += SWAY_M + CURL_M + rest.half_extents.x * widest_turn;
    bounds
}

/// A noted mesh in its plain material. Its box comes with the mesh's corners.
#[derive(QueryData)]
struct PlainMesh {
    material: &'static MeshMaterial3d<StandardMaterial>,
    name: &'static GltfMaterialName,
    rest: Option<&'static Aabb>,
}

/// Gives each noted banner its moving cloth. Until the shader, the mesh's box and the plain
/// material are there the meshes stay noted.
fn dress_the_banners(
    mut commands: Commands,
    file: ShaderFile,
    server: Res<AssetServer>,
    mut arrivals: ResMut<Arrivals>,
    meshes: Query<PlainMesh, With<Mesh3d>>,
    plain: Res<Assets<StandardMaterial>>,
    mut materials: ResMut<Assets<BannerMaterial>>,
) {
    if file.not_loaded_yet() {
        return;
    }
    let mut noted = std::mem::take(&mut arrivals.0);
    noted.sort_unstable();
    noted.dedup();
    for mesh in noted {
        let Ok(noted) = meshes.get(mesh) else {
            continue;
        };
        if noted.name.0 != CLOTH {
            continue;
        }
        let source = &noted.material.0;
        let Some(material) = plain.get(source) else {
            if server.load_state(source).is_failed() {
                warn!(
                    "City banners: a banner's material cannot be loaded, it gets no moving cloth"
                );
            } else {
                arrivals.0.push(mesh);
            }
            continue;
        };
        let Some(rest) = noted.rest else {
            arrivals.0.push(mesh);
            continue;
        };
        let Some(moving) = cloth(material, rest) else {
            warn!("City banners: a banner without a picture keeps its plain cloth");
            continue;
        };
        let banner = Banner {
            plain: source.clone(),
            side: Side::of(rest.center.x),
            hanging: None,
            change: None,
        };
        commands
            .entity(mesh)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert((
                MeshMaterial3d(materials.add(moving)),
                moving_bounds(rest),
                NoAutoAabb,
                banner,
            ));
    }
}

/// Another Month may have been loaded: what is due there hangs without a change.
fn forget_what_hangs(mut banners: Query<&mut Banner>) {
    for mut banner in &mut banners {
        banner.hanging = None;
        banner.change = None;
    }
}

/// Also while a menu is open: a banner may arrive under it.
fn hang_the_due_design(game: Res<HomeGame>, mut banners: Query<&mut Banner>) {
    for mut banner in &mut banners {
        if banner.hanging.is_none() {
            banner.hanging = Some(design_of(game.sim.ledger()));
        }
    }
}

fn follow_the_month(
    time: Res<Time<Virtual>>,
    reduced: Option<Res<ReduceMotion>>,
    game: Res<HomeGame>,
    mut banners: Query<&mut Banner>,
) {
    let due = design_of(game.sim.ledger());
    let way = Way::chosen_by(reduced.as_deref());
    for mut banner in &mut banners {
        banner.follow(due, time.delta(), way);
    }
}

/// Hangs every cloth where its clock and its change have it. A material is written only when that
/// changed, so a cloth held still prepares nothing again.
fn move_the_cloth(
    air: Res<WeatherClock>,
    banners: Query<(&Banner, &MeshMaterial3d<BannerMaterial>)>,
    mut materials: ResMut<Assets<BannerMaterial>>,
) {
    for (banner, MeshMaterial3d(material)) in &banners {
        let Some(drawn) = materials
            .get(material)
            .map(|material| material.extension.banner)
        else {
            continue;
        };
        let shown = banner.shown(drawn.length_m);
        let now = curls_after(banner.side.cloth_time(air.elapsed())).extend(shown.curl_m);
        let next = BannerUniform {
            now,
            before: drawn.now,
            designs: Vec2::new(shown.upper as u8 as f32, shown.lower as u8 as f32),
            faded: shown.faded,
            ..drawn
        };
        if next != drawn
            && let Some(mut material) = materials.get_mut(material)
        {
            material.extension.banner = next;
        }
    }
}

#[cfg(test)]
pub(in crate::home) fn test_banner_material(designs: Handle<Image>) -> BannerMaterial {
    let plain = StandardMaterial {
        base_color_texture: Some(designs),
        ..default()
    };
    cloth(&plain, &Aabb::default()).expect("a cloth with its designs")
}

#[cfg(test)]
mod tests {
    use af_cards::use_row::Area;
    use af_home::{
        command::{HomeAction, Prompt},
        ids::BenchId,
        jobs::JobChoice,
        rate::HomeSpeed,
        sim::HomeSim,
        testkit::{self, Staged},
        time::{Day, dusk_of},
    };
    use af_sim::ids::Faction;
    use bevy::{
        asset::AssetPath,
        reflect::{TypeInfo, Typed},
        time::TimeUpdateStrategy,
    };
    use gt_settings::SettingsOpen;

    use super::{
        super::water::{ShaderReport, shader_build},
        *,
    };
    use crate::{
        home::{driver::ChosenMonth, live_home_app, tests::add_headless_visibility},
        pause::MatchPhase,
        tests::Scratch,
    };

    const FRAME: Duration = Duration::from_millis(100);
    const SHADER: &str = include_str!("../../../../../assets/shaders/banner_cloth.wesl");
    const LENGTH_M: f32 = 39.0;

    /// A banner on which saffron hangs.
    fn banner(side: Side) -> Banner {
        Banner {
            plain: Handle::default(),
            side,
            hanging: Some(Design::Saffron),
            change: None,
        }
    }

    /// Lets `banner` follow `due` for `span`, frame by frame.
    fn follow_for(banner: &mut Banner, due: Design, span: Duration) {
        for _ in 0..span.div_duration_f32(FRAME).round() as u32 {
            banner.follow(due, FRAME, Way::ComesDown);
        }
    }

    /// Who names the use of the Month's first finding.
    #[derive(Clone, Copy, Debug)]
    enum Filing {
        ThePlayerAtOnce,
        TheKeepers,
    }

    /// What answers the state of `sim`: every card, and the second research on the day after the
    /// Weighing.
    fn answer(sim: &HomeSim, filing: Filing) -> Option<HomeAction> {
        let ledger = sim.ledger();
        let second = JobChoice::Research {
            discovery: "PLA-2d".to_owned(),
        };
        let to_a_card = ledger.prompts.iter().find_map(|prompt| match prompt {
            Prompt::Tender => match filing {
                Filing::ThePlayerAtOnce => Some(HomeAction::FileTender { area: Area::People }),
                Filing::TheKeepers => None,
            },
            Prompt::Call => Some(HomeAction::GoToWeighing),
            Prompt::AwaitResult => {
                let report = testkit::carried(Faction::Tidewardens);
                Some(HomeAction::RecordWeighing(report))
            }
            Prompt::Say => Some(HomeAction::Dismiss(Prompt::Say)),
            Prompt::QuietSay { .. } => Some(HomeAction::NameQuietArea { area: Area::War }),
            Prompt::Event { .. } => testkit::quiet_answer(sim),
            Prompt::Close => Some(HomeAction::CloseMonth),
            _ => None,
        });
        to_a_card.or_else(|| {
            let is_due = ledger.day == 16 && sim.offers(BenchId(0)).contains(&second);
            is_due.then_some(HomeAction::Assign {
                bench: BenchId(0),
                job: second,
            })
        })
    }

    /// Plays a whole Month with two findings: each cloth with the day it first hangs on.
    fn cloths_of_a_month(filing: Filing) -> Vec<(Day, Design)> {
        let mut sim = testkit::home();
        testkit::start_day1(&mut sim);
        let mut cloths: Vec<(Day, Design)> = Vec::new();
        while !sim.ledger().closed {
            let design = design_of(sim.ledger());
            if cloths.last().is_none_or(|&(_, hangs)| hangs != design) {
                cloths.push((sim.ledger().day, design));
            }
            match answer(&sim, filing) {
                Some(action) => testkit::act_accepted(&mut sim, action),
                None => sim.step(&[]),
            }
        }
        cloths
    }

    #[test]
    fn each_cloth_hangs_on_its_days_of_the_month_whoever_files() {
        for filing in [Filing::ThePlayerAtOnce, Filing::TheKeepers] {
            assert_eq!(
                cloths_of_a_month(filing),
                [
                    (1, Design::Saffron),
                    // The first finding is proved at dusk, and its Weighing is set at dawn.
                    (10, Design::Petrol),
                    (11, Design::WineRed),
                    // The result is in, and the second research begins.
                    (16, Design::Saffron),
                    (25, Design::Petrol),
                    (26, Design::Saffron),
                ],
                "{filing:?}"
            );
        }
    }

    #[test]
    fn petrol_hangs_on_after_the_player_has_filed() {
        let mut sim = with_a_proved_finding();
        assert_eq!(design_of(sim.ledger()), Design::Petrol);

        testkit::act_accepted(&mut sim, HomeAction::FileTender { area: Area::People });

        assert!(sim.ledger().weighing.is_none());
        assert_eq!(design_of(sim.ledger()), Design::Petrol);
    }

    /// The dusk of day 10: Long Count is proved and no Weighing is set yet.
    fn with_a_proved_finding() -> HomeSim {
        let mut sim = testkit::home();
        testkit::start_day1(&mut sim);
        testkit::run_to_tick(&mut sim, dusk_of(10) + 1);
        sim
    }

    #[test]
    fn an_undecided_weighing_goes_before_a_waiting_finding() {
        let said = testkit::staged(Staged::SayPeople);
        let mut ledger = said.ledger().clone();
        *ledger.discoveries.values_mut().next().expect("a topic") = DiscoveryState::Proved;
        let weighing = ledger.weighing.as_mut().expect("a Weighing");
        assert!(weighing.result.is_some(), "the stage has it decided");

        weighing.result = None;
        assert_eq!(design_of(&ledger), Design::WineRed);

        ledger.weighing = said.ledger().weighing.clone();
        assert_eq!(design_of(&ledger), Design::Petrol);
    }

    #[test]
    fn a_new_cloth_comes_down_from_the_rod_to_past_the_point() {
        let mut banner = banner(Side::West);
        banner.follow(Design::Petrol, FRAME, Way::ComesDown);
        let mut before = banner.shown(LENGTH_M);
        assert_eq!(
            (before.upper, before.lower),
            (Design::Petrol, Design::Saffron)
        );
        assert_eq!(before.curl_m, -CURL_CLEAR_M);

        while banner.change.is_some() {
            let now = banner.shown(LENGTH_M);
            assert!(now.curl_m >= before.curl_m, "the curl goes back up");
            assert!(now.curl_m - before.curl_m < 0.8, "the curl jumps");
            assert_eq!(now.faded, 0.0);
            before = now;
            banner.follow(Design::Petrol, FRAME, Way::ComesDown);
        }

        assert!(before.curl_m > LENGTH_M + CURL_CLEAR_M - 0.1, "{before:?}");
        assert_eq!(banner.shown(LENGTH_M), Shown::only(Design::Petrol));
    }

    #[test]
    fn the_eastern_cloth_sets_out_two_seconds_later() {
        let [mut west, mut east] = [Side::West, Side::East].map(banner);
        for banner in [&mut west, &mut east] {
            follow_for(banner, Design::WineRed, Duration::from_secs(2));
        }

        assert!(west.shown(LENGTH_M).curl_m > -CURL_CLEAR_M);
        assert_eq!(east.shown(LENGTH_M).curl_m, -CURL_CLEAR_M);
    }

    #[test]
    fn a_running_change_ends_before_the_newest_design_comes() {
        let mut banner = banner(Side::West);
        follow_for(&mut banner, Design::Petrol, Duration::from_secs(3));
        follow_for(&mut banner, Design::Saffron, Duration::from_secs(1));
        assert_eq!(banner.shown(LENGTH_M).upper, Design::Petrol);

        follow_for(&mut banner, Design::WineRed, COMES_DOWN);

        assert_eq!(banner.hanging, Some(Design::Petrol));
        assert_eq!(banner.shown(LENGTH_M).upper, Design::WineRed);
    }

    #[test]
    fn with_reduced_motion_the_new_design_fades_in_and_nothing_comes_down() {
        let mut banner = banner(Side::West);
        for _ in 0..6 {
            banner.follow(Design::Petrol, FRAME, Way::FadesIn);
        }

        let half = banner.shown(LENGTH_M);

        assert_eq!(half.curl_m, -CURL_CLEAR_M);
        assert!(half.faded > 0.1 && half.faded < 0.9, "{half:?}");
        for _ in 0..12 {
            banner.follow(Design::Petrol, FRAME, Way::FadesIn);
        }
        assert_eq!(banner.shown(LENGTH_M), Shown::only(Design::Petrol));
    }

    #[test]
    fn a_change_ends_in_the_way_it_set_out() {
        for way in [Way::ComesDown, Way::FadesIn] {
            let other = [Way::ComesDown, Way::FadesIn]
                .into_iter()
                .find(|other| *other != way);
            let mut banner = banner(Side::West);
            for _ in 0..6 {
                banner.follow(Design::Petrol, FRAME, way);
            }
            let before = banner.shown(LENGTH_M);

            banner.follow(Design::Petrol, FRAME, other.expect("two ways"));

            let now = banner.shown(LENGTH_M);
            assert!((now.curl_m - before.curl_m).abs() < 0.8, "{way:?}: {now:?}");
            assert!((now.faded - before.faded).abs() < 0.2, "{way:?}: {now:?}");
        }
    }

    #[test]
    fn the_free_end_hangs_still_for_40_seconds_at_most_and_never_jerks() {
        const STEP: Duration = Duration::from_millis(50);
        // The widest turn, there and back, is fastest a quarter of the way in.
        let steepest = 35_f32.to_radians() * std::f32::consts::PI / TURN_S as f32;
        let turns: Vec<f32> = (0..20 * 600)
            .map(|step| curls_after(STEP * step).z)
            .collect();

        for two in turns.windows(2) {
            assert!((two[1] - two[0]).abs() <= steepest * STEP.as_secs_f32() * 1.01);
        }
        let widest = turns
            .iter()
            .fold(0.0_f32, |widest, turn| widest.max(turn.abs()));
        assert!((widest.to_degrees() - 35.0).abs() < 0.1, "{widest}");
        for still in turns.chunk_by(|a, b| (*a == 0.0) == (*b == 0.0)) {
            assert!(still.len() <= 41 * 20, "{} steps alike", still.len());
        }
    }

    #[test]
    fn the_waves_stay_exact_after_a_long_game() {
        let late = Duration::from_secs(40 * 3_600);

        let step = curls_after(late + FRAME) - curls_after(late);

        let [long, short] = WAVES_S.map(|wave_s| (FRAME.as_secs_f64() / wave_s) as f32);
        assert!((step.x.rem_euclid(1.0) - long).abs() < 1.0e-5, "{step}");
        assert!((step.y.rem_euclid(1.0) - short).abs() < 1.0e-5, "{step}");
    }

    #[test]
    fn the_two_banners_are_never_in_step() {
        for second in 0..1_200 {
            let air = Duration::from_secs(second);
            let [west, east] =
                [Side::West, Side::East].map(|side| curls_after(side.cloth_time(air)));
            assert_ne!(west, east, "after {second} s");
        }
    }

    /// The number the shader gives `name`.
    fn shader_const(name: &str) -> f32 {
        SHADER
            .lines()
            .find_map(|line| line.strip_prefix(&format!("const {name}: f32 = ")))
            .and_then(|value| value.strip_suffix(';'))
            .and_then(|value| value.parse().ok())
            .unwrap_or_else(|| panic!("no number {name}"))
    }

    /// Half the cloth's width `share` of the way down, as the model is cut: straight sides, the
    /// point, the tassel.
    fn half_width_m(share: f32) -> f32 {
        const SHOULDER: f32 = 0.80;
        const POINT: f32 = 0.94;
        if share > POINT {
            0.75
        } else {
            4.25 * (1.0 - (share - SHOULDER) / (POINT - SHOULDER)).clamp(0.18, 1.0)
        }
    }

    #[test]
    fn the_cloth_never_reaches_the_wall_behind_it() {
        // Measured on the Weigh House, from the cloth's middle surface.
        const ROOM_M: f32 = 3.4;
        const FOLDS_M: f32 = 0.2;
        let [from, to] = ["TURNS_FROM", "TURNS_TO"].map(shader_const);
        let widest = TURNS
            .iter()
            .fold(0.0_f32, |widest, (_, turn)| widest.max(turn.abs()));

        for step in 0..=200 {
            let share = step as f32 / 200.0;
            let into = ((share - from) / (to - from)).clamp(0.0, 1.0);
            let turn = widest.to_radians() * into * into * (3.0 - 2.0 * into);
            let behind = half_width_m(share) * turn.sin() + SWAY_M * share.powf(1.5) + FOLDS_M;
            assert!(behind < ROOM_M, "{behind} m behind at {share}");
        }
    }

    #[test]
    fn the_shader_reads_the_uniform_in_order_and_moves_as_far_as_the_bounds_say() {
        let TypeInfo::Struct(uniform) = BannerUniform::type_info() else {
            panic!("a struct");
        };
        assert_eq!(
            shader_build::wgsl_fields(SHADER, "BannerUniform"),
            uniform.field_names()
        );

        assert_eq!(shader_const("SWAY_M"), SWAY_M);
        assert_eq!(shader_const("CURL_M"), CURL_M);
        assert_eq!(shader_const("DESIGNS"), 1.0 + Design::WineRed as u8 as f32);
        // The curl is out of sight at both ends of a change.
        let [half_m, soft_m] = ["CURL_HALF_M", "HEM_SOFT_M"].map(shader_const);
        assert!(CURL_CLEAR_M > 3.0 * half_m + soft_m);
    }

    #[test]
    fn the_shader_builds_in_the_picture_in_every_prepass_and_in_both_shadow_passes() {
        const MESH: &[&str] = &[
            "VERTEX_POSITIONS",
            "VERTEX_NORMALS",
            "VERTEX_UVS",
            "VERTEX_UVS_A",
            "VERTEX_OUTPUT_INSTANCE_INDEX",
        ];
        const CAMERA: &[&str] = &[
            "VIEW_PROJECTION_PERSPECTIVE",
            "SHADOW_FILTER_METHOD_GAUSSIAN",
        ];
        const DEPTH: &[&str] = &["PREPASS_PIPELINE", "DEPTH_PREPASS"];
        const MOTION: &[&str] = &[
            "PREPASS_PIPELINE",
            "DEPTH_PREPASS",
            "NORMAL_PREPASS",
            "NORMAL_PREPASS_OR_DEFERRED_PREPASS",
            "MOTION_VECTOR_PREPASS",
            "MOTION_VECTOR_PREPASS_OR_DEFERRED_PREPASS",
            "PREPASS_FRAGMENT",
        ];
        const SHADOW: &[&str] = &["PREPASS_PIPELINE", "VIEW_PROJECTION_ORTHOGRAPHIC"];
        const WITHOUT_UNCLIPPED_DEPTH: &[&str] =
            &["UNCLIPPED_DEPTH_ORTHO_EMULATION", "PREPASS_FRAGMENT"];
        let passes: [&[&[&str]]; 6] = [
            &[CAMERA, shader_build::PLAIN_VIEW],
            &[CAMERA, shader_build::CITY_LOOK],
            &[DEPTH],
            &[MOTION],
            &[SHADOW],
            &[SHADOW, WITHOUT_UNCLIPPED_DEPTH],
        ];
        let variants: [&[&str]; 3] = [&[], &["VERTEX_TANGENTS"], &["VISIBILITY_RANGE_DITHER"]];
        for pass in passes {
            for variant in variants {
                let flags = [&[MESH, variant][..], pass].concat();
                shader_build::compile(SHADER_PATH, SHADER, &flags, &[])
                    .unwrap_or_else(|error| panic!("{pass:?} {variant:?}: {error}"));
            }
        }
    }

    /// Live Home without a renderer.
    fn home(scratch: &Scratch) -> App {
        let mut app = live_home_app(scratch, |app| {
            add_headless_visibility(app);
            app.init_asset::<StandardMaterial>();
        });
        app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
        app
    }

    /// The model's cloth, with a picture or without.
    fn plain_cloth(app: &mut App, designs: Option<Handle<Image>>) -> Handle<StandardMaterial> {
        let path = AssetPath::from("weigh-house.glb#Material0/std");
        let handle = app.world().resource::<AssetServer>().load(path);
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .insert(
                &handle,
                StandardMaterial {
                    base_color_texture: designs,
                    ..default()
                },
            )
            .expect("the handle is alive");
        handle
    }

    /// A sheet of the size of the western or the eastern banner.
    fn hang(app: &mut App, plain: &Handle<StandardMaterial>, name: &str, middle_x: f32) -> Entity {
        let rest = Aabb::from_min_max(
            Vec3::new(middle_x - 4.2, 34.0, 7.84),
            Vec3::new(middle_x + 4.2, 73.0, 8.36),
        );
        app.world_mut()
            .spawn((
                Mesh3d::default(),
                rest,
                NoAutoAabb,
                MeshMaterial3d(plain.clone()),
                GltfMaterialName(name.to_owned()),
            ))
            .id()
    }

    fn worn(app: &App, mesh: Entity) -> Option<BannerUniform> {
        let worn = app.world().get::<MeshMaterial3d<BannerMaterial>>(mesh)?;
        let materials = app.world().resource::<Assets<BannerMaterial>>();
        Some(materials.get(&worn.0)?.extension.banner)
    }

    #[test]
    fn only_the_banners_cloth_is_dressed_and_the_cover_waits_for_it() {
        let scratch = Scratch::new("banner-dressed");
        let mut app = home(&scratch);
        let plain = plain_cloth(&mut app, Some(Handle::default()));
        let west = hang(&mut app, &plain, CLOTH, -49.0);
        let wall = hang(&mut app, &plain, "Houses | Travertine", 0.0);
        assert!(pending(app.world()));

        app.update();

        assert!(!pending(app.world()));
        assert!(worn(&app, wall).is_none());
        let cloth = worn(&app, west).expect("a moving cloth");
        assert!(cloth.top.abs_diff_eq(Vec3::new(-49.0, 73.0, 8.1), 1.0e-4));
        assert!((cloth.length_m - LENGTH_M).abs() < 1.0e-4);
        let bounds = app.world().get::<Aabb>(west).expect("bounds");
        let turned = 4.2 * 35_f32.to_radians().sin();
        assert!(bounds.half_extents.z > 0.25 + SWAY_M + CURL_M + turned);
    }

    #[test]
    fn a_banner_without_a_picture_keeps_its_plain_cloth_and_holds_no_cover() {
        let scratch = Scratch::new("banner-plain");
        let mut app = home(&scratch);
        let plain = plain_cloth(&mut app, None);
        let west = hang(&mut app, &plain, CLOTH, -49.0);

        app.update();

        assert!(worn(&app, west).is_none());
        assert!(!pending(app.world()));
    }

    #[test]
    fn the_cloth_moves_holds_in_the_pause_menu_and_then_leaves_no_motion_behind() {
        let scratch = Scratch::new("banner-moves");
        let mut app = home(&scratch);
        let plain = plain_cloth(&mut app, Some(Handle::default()));
        let west = hang(&mut app, &plain, CLOTH, -49.0);
        app.update();
        let first = worn(&app, west).expect("a moving cloth");
        app.update();
        let next = worn(&app, west).expect("a moving cloth");
        assert_ne!(next.now, first.now);
        assert_eq!(next.before, first.now);

        enter(&mut app, MatchPhase::PauseMenu);
        for _ in 0..2 {
            app.update();
        }

        let held = worn(&app, west).expect("a moving cloth");
        app.update();
        assert_eq!(worn(&app, west), Some(held));
        assert_eq!(held.before, held.now);
    }

    /// Puts the Month `sim` in the place of the open one, with its clock stopped.
    fn stage(app: &mut App, sim: HomeSim) {
        let mut game = app.world_mut().resource_mut::<HomeGame>();
        game.sim = sim;
        game.speed = HomeSpeed::Paused;
    }

    /// Live Home with the western banner in saffron.
    fn home_in_saffron(scratch: &Scratch) -> (App, Entity) {
        let mut app = home(scratch);
        app.world_mut().resource_mut::<HomeGame>().sim = testkit::home();
        let plain = plain_cloth(&mut app, Some(Handle::default()));
        let west = hang(&mut app, &plain, CLOTH, -49.0);
        app.update();
        assert_eq!(designs_of(&app, west), [Design::Saffron; 2]);
        (app, west)
    }

    /// The designs above the curl and below it.
    fn designs_of(app: &App, mesh: Entity) -> [Design; 2] {
        let drawn = worn(app, mesh).expect("a moving cloth").designs;
        drawn.to_array().map(|place| {
            [Design::Saffron, Design::Petrol, Design::WineRed]
                .into_iter()
                .find(|design| *design as u8 as f32 == place)
                .expect("one of the three")
        })
    }

    fn enter(app: &mut App, phase: MatchPhase) {
        app.world_mut()
            .resource_mut::<NextState<MatchPhase>>()
            .set(phase);
        app.update();
    }

    #[test]
    fn a_proof_brings_the_petrol_cloth_down_and_the_pause_menu_holds_it() {
        let scratch = Scratch::new("banner-proof");
        let (mut app, west) = home_in_saffron(&scratch);

        stage(&mut app, with_a_proved_finding());
        for _ in 0..20 {
            app.update();
        }
        assert_eq!(designs_of(&app, west), [Design::Petrol, Design::Saffron]);

        enter(&mut app, MatchPhase::PauseMenu);
        app.update();
        let held = worn(&app, west);
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(worn(&app, west), held);

        enter(&mut app, MatchPhase::Running);
        for _ in 0..100 {
            app.update();
        }
        assert_eq!(designs_of(&app, west), [Design::Petrol; 2]);
    }

    #[test]
    fn settings_hold_a_change_as_the_pause_menu_does() {
        let scratch = Scratch::new("banner-settings");
        let (mut app, west) = home_in_saffron(&scratch);
        stage(&mut app, with_a_proved_finding());
        for _ in 0..20 {
            app.update();
        }

        app.init_resource::<SettingsOpen>();
        for _ in 0..2 {
            app.update();
        }
        let held = worn(&app, west).expect("a moving cloth");
        for _ in 0..5 {
            app.update();
        }

        assert_eq!(worn(&app, west), Some(held));
        assert_eq!(designs_of(&app, west), [Design::Petrol, Design::Saffron]);
    }

    #[test]
    fn a_loaded_month_hangs_its_design_at_once() {
        let scratch = Scratch::new("banner-loaded");
        let (mut app, west) = home_in_saffron(&scratch);

        app.insert_resource(ChosenMonth::Read {
            sim: Box::new(with_a_proved_finding()),
            path: scratch.0.join("loaded.ron"),
        });
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Home);
        app.update();

        assert_eq!(designs_of(&app, west), [Design::Petrol; 2]);
    }

    #[test]
    fn a_banner_that_arrives_under_the_pause_menu_wears_the_due_design() {
        let scratch = Scratch::new("banner-late");
        let (mut app, _) = home_in_saffron(&scratch);
        stage(&mut app, with_a_proved_finding());
        enter(&mut app, MatchPhase::PauseMenu);
        let plain = plain_cloth(&mut app, Some(Handle::default()));

        let east = hang(&mut app, &plain, CLOTH, 49.0);
        app.update();

        assert_eq!(designs_of(&app, east), [Design::Petrol; 2]);
    }

    #[test]
    fn reduce_motion_holds_the_cloth_still() {
        let scratch = Scratch::new("banner-reduced");
        let (mut app, west) = home_in_saffron(&scratch);
        app.insert_resource(ReduceMotion {
            setting: true,
            forced: false,
        });
        app.update();
        app.update();

        let held = worn(&app, west);
        app.update();

        assert_eq!(worn(&app, west), held);
    }

    #[test]
    fn a_broken_shader_gives_the_plain_cloth_back() {
        let scratch = Scratch::new("banner-broken");
        let mut app = home(&scratch);
        let plain = plain_cloth(&mut app, Some(Handle::default()));
        let west = hang(&mut app, &plain, CLOTH, -49.0);
        app.update();
        assert!(worn(&app, west).is_some());

        app.world()
            .resource::<ShaderWatch<Curling>>()
            .publish(ShaderReport::Failed("expected `;`".into()));
        app.update();
        let east = hang(&mut app, &plain, CLOTH, 49.0);
        app.update();

        for banner in [west, east] {
            assert!(worn(&app, banner).is_none());
            let back = app.world().get::<MeshMaterial3d<StandardMaterial>>(banner);
            assert_eq!(back.map(|material| material.id()), Some(plain.id()));
        }
        assert!(!pending(app.world()));
    }
}

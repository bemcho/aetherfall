//! The city's tall windows. The part `tall-windows` holds a node for each: the stone surround, the
//! bronze and the pane, near in three kinds of chipped stone.
//!
//! - **The pane.** A mesh whose model named its material [`PANE`] wears `city_window.wesl`, which
//!   draws a room behind the glass. All panes share one material; what differs from window to window
//!   is in the mesh's [`MeshTag`]: its room and its lamp.
//! - **Its name.** A window's node, or one above it, is called `HOUSE.window-NN`. From that come its
//!   room and its evening ([`evening`]), so both stay the same whatever the camera does.
//! - **The hour.** [`clock_of`] and [`night_of`] alone say which clock the lamps follow. It steps
//!   four times a second, so the panes glide after it ([`glided`]) and stand still when it stands.
//! - **The way back.** A city without the rooms' pictures, or a shader that cannot be built, leaves
//!   the panes on their plain amber material.
//! - **The hall.** The glass of the Weigh House's gates wears the same material with another room
//!   behind it ([`hall`], [`Behind`]).
//! - **`gt_*`.** None fits: the template has no room behind a pane.

use std::collections::{BTreeMap, HashSet};

use af_home::time::{HomeTick, tick_of_day};
use bevy::{
    asset::{AssetEventSystems, AssetPath, LoadState},
    ecs::system::SystemParam,
    gltf::GltfMaterialName,
    mesh::{MeshTag, MeshVertexBufferLayoutRef},
    pbr::{
        ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
        MaterialPlugin, PbrPlugin,
    },
    prelude::*,
    render::render_resource::{
        AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    },
    shader::ShaderRef,
};
use gt_gpu::PipelineBacklog;

pub(super) use self::evening::Lamp;
use self::evening::{Hour, LAMPS, Night, NightPlan};
use super::{
    city::{self, NewCity},
    levels::{Family, Level},
    look::{HomeLookSetting, ViewDaylight, view_carries_the_look},
    metal::{self, Surroundings},
    water::{ShaderWatch, WatchedShader, release_held_map},
};
use crate::{
    AppState,
    home::{
        HomeMode,
        driver::HomeGame,
        light::{darkness, daylight_fraction, daylight_pm},
    },
};

mod evening;
mod hall;
mod round_wall;

/// The distances are a first choice: pictures decide both.
pub(super) const FAMILY: Family = Family {
    prefix: "tall-window-",
    meshes: &[
        ("near-a", Level::Near),
        ("near-b", Level::Near),
        ("near-c", Level::Near),
        ("middle", Level::Middle),
        ("far", Level::Far),
    ],
    middle_from_m: 45.0,
    far_from_m: 160.0,
};

pub(in crate::home) type PaneMaterial = ExtendedMaterial<StandardMaterial, Rooms>;

const SHADER_PATH: &str = "shaders/city_window.wesl";
/// The model's name for the glass of a tall window.
const PANE: &str = "Window | Glass";
/// Between a house's name and the number of its window.
const WINDOW_MARK: &str = ".window-";
const LIT_ROOMS: &str = "modules/maps/window-rooms-lit.ktx2";
const DAY_ROOMS: &str = "modules/maps/window-rooms-day.ktx2";

/// What a picture value of 1 shines with, in cd/m²: a room by its lamp, and by the day's light.
const LIT_CD_M2: f32 = 960.0;
const DAY_CD_M2: f32 = 312.0;
/// How much faster than the street a room grows dark: at tick 190, half of the day's light outside,
/// 0.28 of it is left in the room.
const ROOM_DUSK_POWER: f32 = 1.84;

/// How long the panes take to follow the clock: one tick at 1x.
const GLIDE_S: f32 = 0.25;
/// A clock this many ticks ahead was set, not run: the panes go there at once.
const JUMP_TICKS: f32 = 8.0;
/// Nearer than this the panes are there, and nothing is written any more.
const ARRIVED_TICKS: f32 = 0.01;

/// The shares of four lamps go into one vector of the shader's table.
const LAMP_VECTORS: usize = LAMPS / 4;

/// What stands behind a pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::home) enum Behind {
    /// One of the four rooms of the tall windows.
    Room,
    /// The Weigh House's hall.
    Hall,
}

impl Behind {
    /// What the glass shows that a model calls `material`, if that is a pane.
    fn of_glass(material: &str) -> Option<Self> {
        match material {
            PANE => Some(Self::Room),
            hall::GLASS => Some(Self::Hall),
            _ => None,
        }
    }

    /// The city's paths of its drawings: by the lamps, and by day.
    fn drawings(self) -> [&'static str; 2] {
        match self {
            Self::Room => [LIT_ROOMS, DAY_ROOMS],
            Self::Hall => [hall::LIT, hall::DAY],
        }
    }

    /// The tag of the pane under a node of this name, if the node says so much.
    fn tag_of_node(self, name: &str) -> Option<MeshTag> {
        match self {
            Self::Room => WindowTag::of_node(name).map(|WindowTag(tag)| MeshTag::new(tag)),
            Self::Hall => hall::tag_of_node(name),
        }
    }

    /// The glass itself, as the model's `material` has it.
    fn glass(self, material: &StandardMaterial) -> StandardMaterial {
        match self {
            Self::Room => material.clone(),
            Self::Hall => hall::clear_glass(material),
        }
    }

    /// Lets the pane's pipeline draw what is behind it.
    fn define(self, descriptor: &mut RenderPipelineDescriptor) {
        if self == Self::Hall
            && let Some(fragment) = &mut descriptor.fragment
        {
            fragment.shader_defs.push(hall::SHADER_DEF.into());
        }
    }

    fn lamps_at(self, hour: Hour, night: Night) -> Lamps {
        match self {
            Self::Room => Lamps::at(hour, night),
            Self::Hall => hall::lamps_at(hour),
        }
    }
}

impl From<&Rooms> for Behind {
    fn from(rooms: &Rooms) -> Self {
        rooms.behind
    }
}

/// Bevy's standard surface with a room behind it.
#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
#[bind_group_data(Behind)]
pub(in crate::home) struct Rooms {
    #[uniform(50)]
    surroundings: Surroundings,
    #[uniform(51)]
    lamps: Lamps,
    #[texture(52)]
    #[sampler(53)]
    lit: Handle<Image>,
    #[texture(54)]
    day: Handle<Image>,
    behind: Behind,
}

impl Rooms {
    /// The rooms at midnight, mirroring nothing, until the hour is known.
    fn new(behind: Behind, [lit, day]: [Handle<Image>; 2]) -> Self {
        Self {
            surroundings: Surroundings::default(),
            lamps: behind.lamps_at(Hour(0.0), Night::at(0)),
            lit,
            day,
            behind,
        }
    }

    /// By the lamp, and by day.
    pub(in crate::home) fn pictures(&self) -> [&Handle<Image>; 2] {
        [&self.lit, &self.day]
    }
}

impl MaterialExtension for Rooms {
    fn fragment_shader() -> ShaderRef {
        SHADER_PATH.into()
    }

    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        key.bind_group_data.define(descriptor);
        Ok(())
    }
}

/// What `room_box.wesl` reads of the hour, in its field order.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
struct Lamps {
    shares: [Vec4; LAMP_VECTORS],
    lit_cd_m2: f32,
    day_cd_m2: f32,
}

impl Lamps {
    fn at(hour: Hour, night: Night) -> Self {
        Self::from_shares(hour, &evening::shares(hour, night))
    }

    fn from_shares(hour: Hour, shares: &[f32; LAMPS]) -> Self {
        Self {
            shares: std::array::from_fn(|at| Vec4::from_slice(&shares[at * 4..])),
            lit_cd_m2: LIT_CD_M2,
            day_cd_m2: DAY_CD_M2 * daylight_in_rooms(hour),
        }
    }
}

/// How much of the day's light is left in a room at `hour`, from 0 to 1.
fn daylight_in_rooms(hour: Hour) -> f32 {
    daylight_at(hour).powf(ROOM_DUSK_POWER)
}

/// How far it is day at `hour`, from 0 to 1, between the ticks too.
fn daylight_at(hour: Hour) -> f32 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "an hour is within the day"
    )]
    let tick = hour.0 as HomeTick;
    let at = |tick| daylight_fraction(daylight_pm(tick_of_day(tick)));
    at(tick).lerp(at(tick + 1), hour.0.fract())
}

/// With [`night_of`] the one place that says which clock the lamps follow.
fn clock_of(game: &HomeGame) -> Hour {
    let tick = u16::try_from(tick_of_day(game.sim.tick())).expect("a tick of the day");
    Hour(f32::from(tick))
}

fn night_of(game: &HomeGame) -> Night {
    Night::at(game.sim.tick())
}

/// Where the panes are `elapsed_s` after they were at `shown`, on their way to the `clock`.
fn glided(shown: Hour, clock: Hour, elapsed_s: f32) -> Hour {
    let behind = clock.since(shown.0);
    if !(ARRIVED_TICKS..JUMP_TICKS).contains(&behind) {
        return clock;
    }
    let way = (elapsed_s / GLIDE_S).min(1.0);
    Hour((shown.0 + behind * way) % evening::day())
}

/// What a pane's mesh tells the shader: which of the four rooms stands behind it, whether that one
/// is mirrored, and which lamp burns there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WindowTag(u32);

impl WindowTag {
    const ROOMS: usize = 4;
    const MIRRORED_BIT: usize = 4;
    const LAMP_SHIFT: usize = 3;

    /// Neighbours of one house have different rooms, and the same room comes back mirrored.
    fn of_window(house: &str, number: usize) -> Self {
        let look = evening::scattered(house) / 4096 + number;
        let room = look % Self::ROOMS;
        let mirrored = (look / Self::ROOMS % 2) * Self::MIRRORED_BIT;
        let lamp = Lamp::of_window(house, number).index() << Self::LAMP_SHIFT;
        let tag = lamp | mirrored | room;
        Self(u32::try_from(tag).expect("a lamp's number and three bits"))
    }

    /// The tag of the window a node of this name holds, if it holds one.
    fn of_node(name: &str) -> Option<Self> {
        let (house, number) = name.rsplit_once(WINDOW_MARK)?;
        Some(Self::of_window(house, number.parse().ok()?))
    }
}

struct Pane;

impl WatchedShader for Pane {
    const PATH: &'static str = SHADER_PATH;
}

/// Meshes that took a plain material and may be a pane, not looked at yet.
#[derive(Resource, Default)]
struct Arrivals(Vec<Entity>);

/// The one pane material of each plain source material.
#[derive(Resource, Default)]
struct Panes(BTreeMap<AssetId<StandardMaterial>, Handle<PaneMaterial>>);

/// The plain material a mesh wore before it took the pane's: the way back.
#[derive(Component)]
struct PlainSource(Handle<StandardMaterial>);

#[derive(Resource)]
struct PaneShader(Handle<Shader>);

/// There are no rooms to draw, so the panes keep their plain material.
#[derive(Resource)]
struct RoomsUnavailable;

pub(in crate::home) fn add(app: &mut App) {
    if app.is_plugin_added::<PbrPlugin>() {
        app.add_plugins(MaterialPlugin::<PaneMaterial>::default());
        let shader = app.world().resource::<AssetServer>().load(SHADER_PATH);
        app.insert_resource(PaneShader(shader));
    } else {
        app.init_asset::<PaneMaterial>();
    }
    ShaderWatch::<Pane>::add_to(app);
    app.init_resource::<Arrivals>()
        .init_resource::<Panes>()
        .init_resource::<ShownHour>()
        .insert_resource(BurningLamps([0.0; LAMPS]))
        .add_observer(note_arrival);
    let available = || not(resource_exists::<RoomsUnavailable>);
    app.add_systems(
        PostUpdate,
        (
            give_up_on_a_broken_shader.run_if(available()),
            drop_panes_without_a_source,
            swap_in_panes.run_if(available()),
            release_the_rooms.run_if(city::drawn),
            (
                glide_to_the_clock,
                burn_the_lamps.in_set(BurnLamps),
                follow_the_hour,
            )
                .chain()
                .run_if(in_state(AppState::Home))
                .run_if(resource_exists::<HomeGame>),
        )
            .chain()
            .before(AssetEventSystems),
    );
}

/// Every mesh that takes a plain material, whenever it arrives, so that no frame has to scan them.
fn note_arrival(
    inserted: On<Insert<MeshMaterial3d<StandardMaterial>>>,
    unavailable: Option<Res<RoomsUnavailable>>,
    mut arrivals: ResMut<Arrivals>,
) {
    if unavailable.is_none() {
        arrivals.0.push(inserted.entity);
    }
}

/// Whether a noted pane still wears its plain material. Without rooms to draw none is noted.
pub(in crate::home) fn pending(world: &World) -> bool {
    world.get_resource::<Arrivals>().is_some_and(|arrivals| {
        metal::still_plain(world, &arrivals.0, |_, name| {
            name.and_then(Behind::of_glass).is_some()
        })
    })
}

/// What the app knows of the pane shader's file. A headless app loads none.
#[derive(SystemParam)]
struct ShaderFile<'w> {
    shader: Option<Res<'w, PaneShader>>,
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

/// Every mesh that wears a pane or is noted for one, and the pane materials in use.
#[derive(SystemParam)]
struct Glazing<'w, 's> {
    wearing: Query<
        'w,
        's,
        (
            Entity,
            &'static PlainSource,
            Has<MeshMaterial3d<StandardMaterial>>,
        ),
    >,
    panes: ResMut<'w, Panes>,
    arrivals: ResMut<'w, Arrivals>,
}

impl Glazing<'_, '_> {
    /// Gives every mesh its own material back. A plain material that other code put on a mesh
    /// meanwhile wins.
    fn restore_plain(&mut self, commands: &mut Commands) {
        for (mesh, plain, replaced) in &self.wearing {
            let mut mesh = commands.entity(mesh);
            mesh.remove::<(MeshMaterial3d<PaneMaterial>, PlainSource, MeshTag)>();
            if !replaced {
                mesh.insert(MeshMaterial3d(plain.0.clone()));
            }
        }
        self.panes.0.clear();
        self.arrivals.0.clear();
    }
}

fn give_up_on_a_broken_shader(
    mut commands: Commands,
    file: ShaderFile,
    watch: Res<ShaderWatch<Pane>>,
    time: Res<Time<Real>>,
    mut retried_s: Local<f32>,
    backlog: Option<Res<PipelineBacklog>>,
    mut glazing: Glazing,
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
    warn!("Tall windows: the shader cannot be built, all panes stay plain glass: {reason}");
    // Before the plain materials return, so that their arrival is not noted again.
    commands.insert_resource(RoomsUnavailable);
    glazing.restore_plain(&mut commands);
}

/// A source that is gone takes its pane material with it.
fn drop_panes_without_a_source(mut panes: ResMut<Panes>, plain: Res<Assets<StandardMaterial>>) {
    panes.0.retain(|source, _| plain.contains(*source));
}

/// The two pictures of what is `behind` a pane, if the city lists both: by the lamps, and by day.
fn pictures_of(behind: Behind, city: Option<&NewCity>) -> Option<[Handle<Image>; 2]> {
    let city = city?;
    let picture = |path| city.shared_map(&AssetPath::from(path).with_source(city::SOURCE));
    let [lit, day] = behind.drawings();
    Some([picture(lit)?, picture(day)?])
}

/// What a noted mesh wears, and the name its model gave that.
type NamedMeshes<'w, 's> = Query<
    'w,
    's,
    (
        &'static MeshMaterial3d<StandardMaterial>,
        &'static GltfMaterialName,
    ),
    With<Mesh3d>,
>;

/// The city, its meshes, what they wear, and the named nodes above them.
#[derive(SystemParam)]
struct Models<'w, 's> {
    city: Option<Res<'w, NewCity>>,
    meshes: NamedMeshes<'w, 's>,
    materials: Res<'w, Assets<StandardMaterial>>,
    parents: Query<'w, 's, &'static ChildOf>,
    names: Query<'w, 's, &'static Name>,
}

impl Models<'_, '_> {
    fn tag_of(&self, mesh: Entity, behind: Behind) -> Option<MeshTag> {
        self.parents
            .iter_ancestors(mesh)
            .filter_map(|node| self.names.get(node).ok())
            .find_map(|name| behind.tag_of_node(name))
    }
}

/// Gives each noted pane the room behind it. Until the shader has loaded the meshes stay noted: a
/// pane's pipeline would only wait for it.
fn swap_in_panes(
    mut commands: Commands,
    mut arrivals: ResMut<Arrivals>,
    mut panes: ResMut<Panes>,
    models: Models,
    mut materials: ResMut<Assets<PaneMaterial>>,
    file: ShaderFile,
    mut warned: Local<HashSet<(Behind, &'static str)>>,
) {
    let mut warn_once_of = |behind: Behind, why: &'static str| {
        if warned.insert((behind, why)) {
            warn!("Panes: the glass of a {behind:?} stays plain, {why}");
        }
    };
    if arrivals.0.is_empty() || file.not_loaded_yet() {
        return;
    }
    for mesh in std::mem::take(&mut arrivals.0) {
        let Ok((MeshMaterial3d(source), name)) = models.meshes.get(mesh) else {
            continue;
        };
        let Some(behind) = Behind::of_glass(&name.0) else {
            continue;
        };
        let Some(material) = models.materials.get(source) else {
            arrivals.0.push(mesh);
            continue;
        };
        let Some(pictures) = pictures_of(behind, models.city.as_deref()) else {
            warn_once_of(behind, "the city lists no pictures of it");
            continue;
        };
        let Some(tag) = models.tag_of(mesh, behind) else {
            warn_once_of(behind, "no node says which pane it is");
            continue;
        };
        let pane = panes.0.entry(source.id()).or_insert_with(|| {
            materials.add(PaneMaterial {
                base: behind.glass(material),
                extension: Rooms::new(behind, pictures),
            })
        });
        commands
            .entity(mesh)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert((
                MeshMaterial3d(pane.clone()),
                tag,
                PlainSource(source.clone()),
            ));
    }
}

/// No model binds the pictures of the rooms, so nobody else sends them to the graphics card. As the
/// stone's own maps they go once the city draws, when every model's maps are on their way.
fn release_the_rooms(
    panes: Res<Panes>,
    materials: Res<Assets<PaneMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    for pane in panes.0.values().filter_map(|pane| materials.get(pane)) {
        for picture in pane.extension.pictures() {
            release_held_map(picture, &mut images);
        }
    }
}

/// The hour the panes show, on its way to the clock's; none before the first.
#[derive(Resource, Default, PartialEq)]
pub(in crate::home) struct ShownHour(Option<Hour>);

impl ShownHour {
    /// How much of the day's light is left in a room at this hour, from 0 to 1.
    pub(in crate::home) fn daylight_in_rooms(&self) -> Option<f32> {
        self.0.map(daylight_in_rooms)
    }

    #[cfg(test)]
    pub(in crate::home) fn at(tick: f32) -> Self {
        Self(Some(Hour(tick)))
    }
}

fn glide_to_the_clock(game: Res<HomeGame>, time: Res<Time>, mut shown: ResMut<ShownHour>) {
    let clock = clock_of(&game);
    let hour = shown
        .0
        .map_or(clock, |shown| glided(shown, clock, time.delta_secs()));
    shown.set_if_neq(ShownHour(Some(hour)));
}

/// When [`BurningLamps`] takes the hour of this picture.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct BurnLamps;

/// How far each lamp burns at the shown hour, for what glows without being a pane.
#[derive(Resource, PartialEq)]
pub(super) struct BurningLamps([f32; LAMPS]);

impl BurningLamps {
    pub(super) fn share(&self, lamp: Lamp) -> f32 {
        self.0[lamp.index()]
    }

    #[cfg(test)]
    pub(super) fn all_at(share: f32) -> Self {
        Self([share; LAMPS])
    }

    #[cfg(test)]
    pub(super) fn set(&mut self, lamp: Lamp, share: f32) {
        self.0[lamp.index()] = share;
    }
}

fn burn_the_lamps(
    game: Res<HomeGame>,
    shown: Res<ShownHour>,
    mut lamps: ResMut<BurningLamps>,
    mut plan: Local<Option<NightPlan>>,
) {
    let Some(hour) = shown.0 else {
        return;
    };
    let night = night_of(&game);
    let plan = match &mut *plan {
        Some(held) if held.night == night => {
            if !shown.is_changed() && !lamps.is_added() {
                return;
            }
            held
        }
        _ => plan.insert(NightPlan::new(night)),
    };
    lamps.set_if_neq(BurningLamps(plan.shares(hour)));
}

#[derive(bevy::ecs::system::SystemParam)]
struct WindowLight<'w> {
    shown: Res<'w, ShownHour>,
    burning: Res<'w, BurningLamps>,
}

impl WindowLight<'_> {
    fn rooms_and_hall(&self) -> Option<(Lamps, Lamps)> {
        let hour = self.shown.0?;
        Some((
            Lamps::from_shares(hour, &self.burning.0),
            hall::lamps_at(hour),
        ))
    }
}

/// Keeps the lamps, the day in the rooms and the mirrored sky at the hour. A material is written
/// only when one of them changed, so a still hour prepares nothing again.
fn follow_the_hour(
    view: ViewDaylight,
    mode: Res<HomeMode>,
    golden: Res<HomeLookSetting>,
    game: Res<HomeGame>,
    light: WindowLight,
    panes: Res<Panes>,
    mut materials: ResMut<Assets<PaneMaterial>>,
) {
    if panes.0.is_empty() {
        return;
    }
    let Some((of_rooms, of_hall)) = light.rooms_and_hall() else {
        return;
    };
    // The golden look brings a sky of its own.
    let surroundings = if view_carries_the_look(*mode, *golden) {
        Surroundings::default()
    } else {
        Surroundings::of_the_hour(view.now(), darkness(&game))
    };
    let lamps = |behind| match behind {
        Behind::Room => of_rooms,
        Behind::Hall => of_hall,
    };
    for pane in panes.0.values() {
        let is_stale = materials.get(pane).is_some_and(|material| {
            let rooms = &material.extension;
            rooms.surroundings != surroundings || rooms.lamps != lamps(rooms.behind)
        });
        if is_stale && let Some(mut material) = materials.get_mut(pane) {
            material.extension.surroundings = surroundings;
            material.extension.lamps = lamps(material.extension.behind);
        }
    }
}

/// As long as the table in `room_box.wesl`.
const _: () = assert!(LAMPS == 4 * LAMP_VECTORS && LAMP_VECTORS == 101);

#[cfg(test)]
pub(in crate::home) fn test_pane_material(lit: Handle<Image>, day: Handle<Image>) -> PaneMaterial {
    PaneMaterial {
        base: StandardMaterial::default(),
        extension: Rooms::new(Behind::Room, [lit, day]),
    }
}

#[cfg(test)]
mod tests;

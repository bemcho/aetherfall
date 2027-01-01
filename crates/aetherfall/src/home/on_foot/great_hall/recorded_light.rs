//! The great hall's own light all round, as it was recorded in the hall by day and in the evening.
//!
//! - **Two probes in one box.** A reflection probe lights only what stands in its box. The two
//!   share a surface by weight and Bevy divides the sum by the weights (`environment_map.wesl`), so
//!   each carries twice its strength.
//! - **The box's top follows the eye.** The box alone is not enough to leave the city its sky: the
//!   house's drum wall and rock stand in it, all above 102.4 units. Indoors and within 8 m of the
//!   gateway it is whole, so that the hall is seen lit through the gate from the start. From 11 m on
//!   its top stands at 101, below that wall: from there the gateway and the lobby hide what lies
//!   higher. In between it moves evenly, so that nothing jumps. The owner judges this in the game;
//!   the three numbers are in `great_hall_light.ron`.
//! - **Both or none.** One probe alone would keep its doubled strength, so they hang only when all
//!   four pictures are there.
//! - **Gone, not dark.** A probe of strength 0 still takes the sky's place. So the probes hang only
//!   while the house is open, and only beside a sky map: a view's first environment map changes the
//!   pipelines of every mesh (`MeshPipelineKey::ENVIRONMENT_MAP`), and plants vanish while those
//!   compile. Nothing here puts a map on the camera.
//! - **Checked before the graphics card.** A picture stays in main memory until it has shown to be
//!   a whole half-float cube: any other would stop the game on its way to the card.
//! - **`gt_*`.** None fits: the template has no light probe.

use std::{fmt, sync::Arc};

use bevy::{
    asset::{AssetLoadError, LoadState, RenderAssetUsages},
    ecs::system::SystemParam,
    image::ImageLoaderSettings,
    light::{EnvironmentMapLight, LightProbe, ParallaxCorrection},
    prelude::*,
    render::render_resource::{TextureFormat, TextureViewDimension},
};
use gt_camera::OrbitCamera;
use serde::Deserialize;

use super::strengths::{DayNight, HallStrengths};
use crate::home::{
    HomeScene,
    art::windows::ShownHour,
    city_scale::CityScale,
    driver::HomeLook,
    on_foot::{
        OnFoot, OnFootSystems,
        gate::GATEWAY,
        rooms::{self, House},
        stone::Stone,
        walking,
    },
};

/// The box the pictures were recorded for, in city units from the city's root.
const MIDDLE: Vec3 = Vec3::new(1.6, 90.5, -108.);
const SIZE: Vec3 = Vec3::new(80., 69., 80.);
const BOTTOM: f32 = MIDDLE.y - SIZE.y / 2.;
const TOP: f32 = MIDDLE.y + SIZE.y / 2.;
/// The share of the box, along each axis, over which the light ends.
const FALLOFF: f32 = 0.02;

const BYTES_A_TEXEL: usize = 8;
const FACES: u32 = 6;

/// How low the box's top goes, and between which distances of the eye from the gate.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct BoxTop {
    /// Its height over the city's root, in city units.
    pub(super) low: f32,
    /// Real metres from the middle of the gateway.
    pub(super) whole_within_m: f32,
    pub(super) low_beyond_m: f32,
}

impl BoxTop {
    /// Whether the low top leaves a box, and none higher than the recorded one.
    pub(super) fn is_inside_the_box(self) -> bool {
        self.low > BOTTOM && self.low <= TOP
    }

    /// The top of the box for an eye outdoors, `from_gate_m` real metres from the gateway.
    fn seen_from(self, from_gate_m: f32) -> f32 {
        let way = self.low_beyond_m - self.whole_within_m;
        let lowered = ((from_gate_m - self.whole_within_m) / way).clamp(0., 1.);
        TOP.lerp(self.low, lowered)
    }
}

/// The box with its top at `top`; its floor and sides stay. The pictures are laid out for the whole
/// box, so under a lower top they are read a little off. `ParallaxCorrection::Custom` cannot mend
/// that: its half extents lie around the probe's own middle, which has moved down.
fn box_up_to(top: f32, root_m: f32) -> Transform {
    let size = SIZE.with_y(top - BOTTOM);
    let middle = MIDDLE.with_y(BOTTOM + size.y / 2.) + Vec3::Y * root_m;
    Transform::from_translation(middle).with_scale(size)
}

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Recorded {
    Day,
    Evening,
}

impl Recorded {
    const BOTH: [Self; 2] = [Self::Day, Self::Evening];

    fn name(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Evening => "evening",
        }
    }

    /// The strength of this probe while `daylight` of the day's light is left, from 0 to 1.
    fn strength(self, recorded: DayNight, daylight: f32) -> f32 {
        2. * match self {
            Self::Day => recorded.day * daylight,
            Self::Evening => recorded.night * (1. - daylight),
        }
    }
}

/// Why a picture cannot light the hall.
#[derive(Debug)]
enum PictureError {
    NotLoaded(Arc<AssetLoadError>),
    NotAHalfFloatCube,
}

impl fmt::Display for PictureError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NotLoaded(error) => write!(formatter, "{error}"),
            Self::NotAHalfFloatCube => formatter.write_str("it is not a whole half-float cube"),
        }
    }
}

impl std::error::Error for PictureError {}

/// One picture on its way from the disk.
struct Picture {
    path: String,
    handle: Handle<Image>,
    is_reported: bool,
}

impl Picture {
    fn request(server: &AssetServer, kind: Recorded, part: &str) -> Self {
        let path = format!("{}://hall-{}-{part}.ktx2", rooms::SOURCE, kind.name());
        let handle = server
            .load_builder()
            .with_settings(|settings: &mut ImageLoaderSettings| {
                settings.asset_usage = RenderAssetUsages::MAIN_WORLD;
            })
            .load(path.clone());
        Self {
            path,
            handle,
            is_reported: false,
        }
    }

    /// Whether it has arrived and can be shown.
    fn arrived(&self, server: &AssetServer, images: &Assets<Image>) -> Result<bool, PictureError> {
        if let Some(image) = images.get(&self.handle) {
            return check_the_cube(image).map(|()| true);
        }
        match server.get_load_state(&self.handle) {
            Some(LoadState::Failed(error)) => Err(PictureError::NotLoaded(error)),
            _ => Ok(false),
        }
    }

    /// As [`Self::arrived`], with one warning for a picture that will never do.
    fn is_ready(&mut self, server: &AssetServer, images: &Assets<Image>) -> bool {
        self.arrived(server, images).unwrap_or_else(|error| {
            if !std::mem::replace(&mut self.is_reported, true) {
                warn!(
                    "Walk on foot: the great hall goes without its recorded light, {}: {error}",
                    self.path
                );
            }
            false
        })
    }
}

fn check_the_cube(image: &Image) -> Result<(), PictureError> {
    let texture = &image.texture_descriptor;
    let is_seen_as_a_cube = image
        .texture_view_descriptor
        .as_ref()
        .is_some_and(|view| view.dimension == Some(TextureViewDimension::Cube));
    let is_a_cube = is_seen_as_a_cube
        && texture.size.depth_or_array_layers == FACES
        && texture.size.width == texture.size.height;
    let is_whole = image.data.as_ref().map(Vec::len)
        == Some(cube_bytes(texture.size.width, texture.mip_level_count));
    if is_a_cube && is_whole && texture.format == TextureFormat::Rgba16Float {
        Ok(())
    } else {
        Err(PictureError::NotAHalfFloatCube)
    }
}

/// What a half-float cube with faces of `face_px` and so many levels holds.
fn cube_bytes(face_px: u32, levels: u32) -> usize {
    (0..levels)
        .map(|level| {
            let side = face_px.checked_shr(level).unwrap_or(0).max(1) as usize;
            side * side * BYTES_A_TEXEL * FACES as usize
        })
        .sum()
}

/// The two pictures of one probe.
struct Cubes {
    diffuse: Picture,
    specular: Picture,
}

impl Cubes {
    fn request(server: &AssetServer, kind: Recorded) -> Self {
        Self {
            diffuse: Picture::request(server, kind, "diffuse"),
            specular: Picture::request(server, kind, "specular"),
        }
    }
}

/// The pictures of the walk that goes on.
#[derive(Resource)]
struct RecordedPictures {
    day: Cubes,
    evening: Cubes,
}

impl RecordedPictures {
    fn request(server: &AssetServer) -> Self {
        Self {
            day: Cubes::request(server, Recorded::Day),
            evening: Cubes::request(server, Recorded::Evening),
        }
    }

    fn of(&self, kind: Recorded) -> &Cubes {
        match kind {
            Recorded::Day => &self.day,
            Recorded::Evening => &self.evening,
        }
    }

    fn all(&mut self) -> [&mut Picture; 4] {
        [
            &mut self.day.diffuse,
            &mut self.day.specular,
            &mut self.evening.diffuse,
            &mut self.evening.specular,
        ]
    }

    /// Looks at every picture, so that each one that is lost gets its warning.
    fn are_complete(&mut self, server: &AssetServer, images: &Assets<Image>) -> bool {
        self.all()
            .map(|picture| picture.is_ready(server, images))
            .into_iter()
            .all(|is_ready| is_ready)
    }

    /// Whether any picture is sent only now. Bevy passes a probe by until its pictures are on the
    /// card, and they get there at the end of the frame that sends them. It would take longer under
    /// a limit of bytes a frame (`RenderAssetBytesPerFrame`), which the game does not set.
    fn send_to_the_graphics_card(&mut self, images: &mut Assets<Image>) -> bool {
        let mut is_sending = false;
        for picture in self.all() {
            if let Some(mut image) = images.get_mut(&picture.handle)
                && image.asset_usage != RenderAssetUsages::default()
            {
                image.asset_usage = RenderAssetUsages::default();
                is_sending = true;
            }
        }
        is_sending
    }
}

/// When the probes come and go. The hall's other lights follow in the same frame.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct HangOrDrop;

pub(super) fn add(app: &mut App) {
    if !app.world().contains_resource::<Assets<Image>>() {
        return;
    }
    app.add_systems(
        Update,
        (
            (
                request_the_pictures.run_if(resource_added::<OnFoot>),
                (keep_the_probes, follow_the_hour)
                    .chain()
                    .in_set(HangOrDrop)
                    .after(rooms::swing)
                    .run_if(walking),
            )
                .chain()
                .in_set(OnFootSystems::Pose),
            // Not in the walk's sets, which close when Home is left in the middle of a walk: Bevy
            // still asks a closed system's own condition, and that would use the removal up.
            // After them all the same: asked before `Read` has had its sync point, the condition
            // would still see a walk that ends in this frame, and the probes would light the city
            // for one picture.
            take_down
                .run_if(resource_removed::<OnFoot>)
                .after(OnFootSystems::Pose),
        ),
    )
    .add_systems(
        PostUpdate,
        set_the_top
            .run_if(walking)
            .after(rooms::look_in)
            .before(TransformSystems::Propagate),
    );
}

fn request_the_pictures(mut commands: Commands, server: Res<AssetServer>, stone: Res<Stone>) {
    if stone.has_rooms() {
        commands.insert_resource(RecordedPictures::request(&server));
    }
}

/// What has to be so in the walk, beside the pictures, for the probes to hang.
#[derive(SystemParam)]
struct ViewOfTheHall<'w, 's> {
    house: Res<'w, House>,
    sky_maps: Query<'w, 's, (), (With<OrbitCamera>, With<EnvironmentMapLight>)>,
}

impl ViewOfTheHall<'_, '_> {
    fn takes_the_probes(&self) -> bool {
        self.house.is_open() && !self.sky_maps.is_empty()
    }
}

fn keep_the_probes(
    mut commands: Commands,
    view: ViewOfTheHall,
    probes: Query<Entity, With<Recorded>>,
    pictures: Option<ResMut<RecordedPictures>>,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    look: Res<HomeLook>,
) {
    let Some(mut pictures) = pictures else {
        return;
    };
    let is_wanted = pictures.are_complete(&server, &images) && view.takes_the_probes();
    if !is_wanted {
        for probe in &probes {
            commands.entity(probe).try_despawn();
        }
    } else if probes.is_empty() {
        let is_still_on_its_way = pictures.send_to_the_graphics_card(&mut images);
        if !is_still_on_its_way {
            let whole = box_up_to(TOP, look.table.root_height_m());
            for kind in Recorded::BOTH {
                commands.spawn(probe(kind, pictures.of(kind), whole));
            }
        }
    }
}

/// A probe, dark until [`follow_the_hour`] has run, later in the same frame.
fn probe(kind: Recorded, cubes: &Cubes, place: Transform) -> impl Bundle + use<> {
    (
        HomeScene,
        kind,
        LightProbe {
            falloff: Vec3::splat(FALLOFF),
        },
        // Bevy would add it itself, but maybe only after the probe's first frame.
        ParallaxCorrection::Auto,
        EnvironmentMapLight {
            diffuse_map: cubes.diffuse.handle.clone(),
            specular_map: cubes.specular.handle.clone(),
            intensity: 0.,
            ..default()
        },
        place,
    )
}

fn set_the_top(
    house: Res<House>,
    eye: Single<&Transform, (With<OrbitCamera>, Without<Recorded>)>,
    strengths: Res<HallStrengths>,
    look: Res<HomeLook>,
    scale: Res<CityScale>,
    mut probes: Query<&mut Transform, With<Recorded>>,
) {
    let root_m = look.table.root_height_m();
    let top = if house.eye_is_indoors() {
        TOP
    } else {
        let gate = GATEWAY.center() + Vec3::Y * root_m;
        let from_gate_m = scale.real(eye.translation.distance(gate));
        strengths.box_top.seen_from(from_gate_m)
    };
    let wanted = box_up_to(top, root_m);
    for mut place in &mut probes {
        place.set_if_neq(wanted);
    }
}

fn follow_the_hour(
    hour: Option<Res<ShownHour>>,
    strengths: Res<HallStrengths>,
    mut probes: Query<(&Recorded, &mut EnvironmentMapLight)>,
) {
    let Some(daylight) = hour.and_then(|hour| hour.daylight_in_rooms()) else {
        return;
    };
    for (kind, mut light) in &mut probes {
        let wanted = kind.strength(strengths.recorded, daylight);
        if light.intensity != wanted {
            light.intensity = wanted;
        }
    }
}

fn take_down(mut commands: Commands, probes: Query<Entity, With<Recorded>>) {
    for probe in &probes {
        commands.entity(probe).try_despawn();
    }
    commands.remove_resource::<RecordedPictures>();
}

#[cfg(test)]
mod tests {
    use std::{
        path::Path,
        time::{Duration, Instant},
    };

    use bevy::{
        asset::io::{
            AssetSourceBuilder,
            memory::{Dir, MemoryAssetReader},
        },
        image::{CompressedImageFormats, ImageLoader},
        state::app::StatesPlugin,
    };

    use super::super::{
        HallLight, add as add_the_hall,
        strengths::{BUILT_IN_STRENGTHS, ChangedStrengths},
    };
    use super::*;
    use crate::{
        AppState,
        home::{
            layout::builtin_table,
            on_foot::{
                SavedView, Trial, exit, eye, house_lamps,
                solid::{Extent, Square},
                walker::{Steering, WalkRules, Walker},
            },
            text::HomeText,
        },
        tests::Scratch,
    };

    const MIDNIGHT: f32 = 0.;
    const NOON: f32 = 120.;
    const FILES: [&str; 4] = [
        "hall-day-diffuse.ktx2",
        "hall-day-specular.ktx2",
        "hall-evening-diffuse.ktx2",
        "hall-evening-specular.ktx2",
    ];

    /// A whole KTX 2.0 file of a half-float cube, black, without supercompression.
    fn ktx2_cube(face_px: u32, levels: u32) -> Vec<u8> {
        const RGBA16_SFLOAT: u32 = 97;
        const HEADER_BYTES: u32 = 80;
        const LEVEL_ENTRY_BYTES: u32 = 24;
        /// A data format descriptor that holds its own length and nothing else.
        const DESCRIPTOR_BYTES: u32 = 4;
        let descriptor_at = HEADER_BYTES + LEVEL_ENTRY_BYTES * levels;
        let mut file = b"\xabKTX 20\xbb\r\n\x1a\n".to_vec();
        let header = [RGBA16_SFLOAT, 2, face_px, face_px, 0, 0, FACES, levels, 0];
        let index = [descriptor_at, DESCRIPTOR_BYTES, 0, 0];
        for field in header.into_iter().chain(index) {
            file.extend(field.to_le_bytes());
        }
        file.extend([0; 16]);
        let mut at = u64::from(descriptor_at + DESCRIPTOR_BYTES);
        for level in 0..levels {
            let side = u64::from((face_px >> level).max(1));
            let bytes = side * side * 8 * 6;
            for field in [at, bytes, bytes] {
                file.extend(field.to_le_bytes());
            }
            at += bytes;
        }
        file.extend(DESCRIPTOR_BYTES.to_le_bytes());
        file.resize(at as usize, 0);
        file
    }

    fn with_images(mut app: App) -> App {
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .register_asset_loader(ImageLoader::new(CompressedImageFormats::NONE));
        app
    }

    fn all_four() -> Dir {
        let folder = Dir::default();
        for file in FILES {
            folder.insert_asset(Path::new(file), ktx2_cube(4, 3));
        }
        folder
    }

    fn root_m(app: &App) -> f32 {
        app.world().resource::<HomeLook>().table.root_height_m()
    }

    /// Stands the eye on the square, `from_gate_m` real metres from the middle of the gateway.
    fn put_the_eye(app: &mut App, camera: Entity, from_gate_m: f32) {
        let gate = GATEWAY.center() + Vec3::Y * root_m(app);
        let way = Vec3::Z * CityScale::default().metres(from_gate_m);
        app.world_mut()
            .entity_mut(camera)
            .insert(Transform::from_translation(gate + way));
    }

    /// Home at noon before the open gate, with `folder` as the house's files.
    fn before_the_house(folder: Dir) -> App {
        let mut app = App::new();
        app.register_asset_source(
            rooms::SOURCE,
            AssetSourceBuilder::new(move || {
                Box::new(MemoryAssetReader {
                    root: folder.clone(),
                })
            }),
        );
        let mut app = with_images(app);
        app.insert_resource(HomeLook {
            table: builtin_table(),
            text: HomeText::builtin().expect("Home's words"),
        })
        .insert_resource(ShownHour::at(NOON))
        .insert_resource(House::open_to_the_square())
        .init_resource::<CityScale>();
        app
    }

    /// A camera at the gate, without a sky map.
    fn camera_at_the_gate(app: &mut App) -> Entity {
        let camera = app.world_mut().spawn(OrbitCamera::default()).id();
        put_the_eye(app, camera, 0.);
        camera
    }

    /// A walk that has begun, its probes' systems alone.
    fn walk(folder: Dir) -> (App, Entity) {
        let mut app = before_the_house(folder);
        app.insert_resource(HallStrengths::built_in())
            .add_systems(Update, (keep_the_probes, follow_the_hour).chain())
            .add_systems(PostUpdate, set_the_top);
        let server = app.world().resource::<AssetServer>();
        let pictures = RecordedPictures::request(server);
        app.insert_resource(pictures);
        let camera = camera_at_the_gate(&mut app);
        (app, camera)
    }

    /// A walk in which the probes hang.
    fn walk_with_probes() -> (App, Entity) {
        let (mut app, camera) = walk(all_four());
        settle(&mut app);
        give_a_sky_map(&mut app, camera);
        (app, camera)
    }

    /// The top of each probe's box, over the city's root.
    fn tops(app: &mut App) -> Vec<f32> {
        let root_m = root_m(app);
        let world = app.world_mut();
        world
            .query_filtered::<&Transform, With<Recorded>>()
            .iter(world)
            .map(|place| place.translation.y + place.scale.y / 2. - root_m)
            .collect()
    }

    fn assert_tops(app: &mut App, wanted: f32) {
        let tops = tops(app);
        assert_eq!(tops.len(), 2);
        for top in tops {
            assert!((top - wanted).abs() < 1e-3, "{top} is not {wanted}");
        }
    }

    /// Whether every probe's box holds a point given in city units from the root.
    fn every_box_holds(app: &mut App, point: Vec3) -> bool {
        let at = point + Vec3::Y * root_m(app);
        let world = app.world_mut();
        let mut boxes = world.query_filtered::<&Transform, With<Recorded>>();
        assert_eq!(boxes.iter(world).count(), 2);
        boxes
            .iter(world)
            .all(|place| ((at - place.translation) / place.scale).abs().max_element() < 0.5)
    }

    fn maps(app: &mut App) -> Vec<(Handle<Image>, Handle<Image>)> {
        let world = app.world_mut();
        let mut maps: Vec<_> = world
            .query_filtered::<(&Recorded, &EnvironmentMapLight), With<LightProbe>>()
            .iter(world)
            .map(|(&kind, light)| (kind, light.diffuse_map.clone(), light.specular_map.clone()))
            .collect();
        maps.sort_by_key(|&(kind, ..)| kind == Recorded::Evening);
        maps.into_iter()
            .map(|(_, diffuse, specular)| (diffuse, specular))
            .collect()
    }

    fn each_picture(pictures: &RecordedPictures) -> impl Iterator<Item = &Picture> {
        [&pictures.day, &pictures.evening]
            .into_iter()
            .flat_map(|cubes| [&cubes.diffuse, &cubes.specular])
    }

    /// Runs frames until every picture has arrived or failed, and one more.
    fn settle(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            app.update();
            let world = app.world();
            let server = world.resource::<AssetServer>();
            let images = world.resource::<Assets<Image>>();
            let pictures = world.resource::<RecordedPictures>();
            let is_settled = each_picture(pictures)
                .all(|picture| !matches!(picture.arrived(server, images), Ok(false)));
            if is_settled {
                app.update();
                return;
            }
            std::thread::park_timeout(Duration::from_millis(1));
        }
        panic!("the pictures neither arrived nor failed");
    }

    /// Two frames: pictures that are not on the graphics card yet are sent in the first.
    fn give_a_sky_map(app: &mut App, camera: Entity) {
        app.world_mut()
            .entity_mut(camera)
            .insert(EnvironmentMapLight::default());
        app.update();
        app.update();
    }

    fn probes(app: &mut App) -> Vec<(Recorded, f32)> {
        let world = app.world_mut();
        let mut probes: Vec<_> = world
            .query::<(&Recorded, &EnvironmentMapLight)>()
            .iter(world)
            .map(|(&kind, light)| (kind, light.intensity))
            .collect();
        probes.sort_by_key(|&(kind, _)| kind == Recorded::Evening);
        probes
    }

    /// Fails if a probe loses its double strength, or takes the other one's share or number.
    #[test]
    fn each_probe_carries_twice_its_share_of_the_hour() {
        let recorded = DayNight {
            day: 1000.,
            night: 600.,
        };
        for (daylight, day, evening) in [(1., 2000., 0.), (0., 0., 1200.), (0.25, 500., 900.)] {
            assert_eq!(Recorded::Day.strength(recorded, daylight), day);
            assert_eq!(Recorded::Evening.strength(recorded, daylight), evening);
        }
    }

    /// Fails if the probes hang before there is a sky map, stay when it goes, or start without
    /// parallax correction.
    #[test]
    fn the_probes_hang_only_beside_a_sky_map() {
        let (mut app, camera) = walk(all_four());
        settle(&mut app);
        assert!(probes(&mut app).is_empty());
        give_a_sky_map(&mut app, camera);
        let day = 2. * HallStrengths::built_in().recorded.day;
        let noon = [(Recorded::Day, day), (Recorded::Evening, 0.)];
        let hung = probes(&mut app);
        assert_eq!(hung.len(), noon.len());
        let world = app.world_mut();
        let mut corrections = world.query_filtered::<&ParallaxCorrection, With<Recorded>>();
        let automatic = corrections
            .iter(world)
            .filter(|correction| matches!(correction, ParallaxCorrection::Auto));
        assert_eq!(automatic.count(), noon.len());
        for ((kind, strength), (wanted_kind, wanted)) in hung.into_iter().zip(noon) {
            assert_eq!(kind, wanted_kind);
            assert!(
                (strength - wanted).abs() < 0.1,
                "{kind:?} burns at {strength}"
            );
        }
        assert!(
            app.world()
                .get::<EnvironmentMapLight>(camera)
                .is_some_and(|sky| sky.diffuse_map == Handle::default()),
            "the camera's own map is left alone"
        );
        app.world_mut()
            .entity_mut(camera)
            .remove::<EnvironmentMapLight>();
        app.update();
        assert!(probes(&mut app).is_empty());
    }

    /// Fails if a probe hangs beside a shut house, stays when the gate shuts, or comes back only
    /// with pictures asked for anew.
    #[test]
    fn the_probes_hang_only_while_the_house_is_open() {
        let (mut app, camera) = walk(all_four());
        app.insert_resource(House::ready());
        settle(&mut app);
        give_a_sky_map(&mut app, camera);
        assert!(probes(&mut app).is_empty());
        app.insert_resource(House::open_to_the_square());
        app.update();
        app.update();
        let first = maps(&mut app);
        assert_eq!(first.len(), 2);
        app.insert_resource(House::ready());
        app.update();
        assert!(probes(&mut app).is_empty());
        app.insert_resource(House::open_to_the_square());
        app.update();
        assert_eq!(maps(&mut app), first);
    }

    /// Fails if the top stays up over the drum wall for an eye far off, comes down near the gate or
    /// indoors, or the distance is not counted in real metres.
    #[test]
    fn the_top_of_the_box_follows_the_eye() {
        let (mut app, camera) = walk_with_probes();
        for (from_gate_m, top) in [
            (50., 101.),
            (11., 101.),
            (9.5, 113.),
            (8., 125.),
            (0., 125.),
        ] {
            put_the_eye(&mut app, camera, from_gate_m);
            app.update();
            assert_tops(&mut app, top);
        }
        put_the_eye(&mut app, camera, 50.);
        app.insert_resource(House::seen_from_inside());
        app.update();
        assert_tops(&mut app, 125.);
    }

    /// Fails if the top jumps anywhere on the way to the gate, or sinks on it.
    #[test]
    fn the_top_rises_evenly_on_the_way_to_the_gate() {
        let top = HallStrengths::built_in().box_top;
        let mut last = top.seen_from(12.);
        for step in 1..=50_u8 {
            let next = top.seen_from(12. - f32::from(step) * 0.1);
            assert!((0. ..=0.801).contains(&(next - last)), "{last} to {next}");
            last = next;
        }
        assert_eq!(last, TOP);
    }

    /// Fails if the low box reaches the drum wall, or loses the hall's floor or lower wall.
    #[test]
    fn the_low_box_holds_the_floor_and_the_lower_wall_and_nothing_above_them() {
        let (mut app, camera) = walk_with_probes();
        put_the_eye(&mut app, camera, 50.);
        app.update();
        for point in [
            Vec3::new(1.6, 57.1, -108.),
            Vec3::new(40.5, 80., -108.),
            Vec3::new(1.6, 100.5, -146.9),
        ] {
            assert!(every_box_holds(&mut app, point), "the hall's {point}");
        }
        for height in [101.01, 102.4, 124.] {
            let point = Vec3::new(1.6, height, -108.);
            assert!(!every_box_holds(&mut app, point), "above, {point}");
        }
    }

    /// Fails if a walk past the gate marks the house changed, which would have the city's stone
    /// looked through on every frame.
    #[test]
    fn an_eye_that_only_moves_leaves_the_house_unchanged() {
        #[derive(Resource, Default)]
        struct Changes(usize);
        let (mut app, camera) = walk_with_probes();
        app.init_resource::<Changes>()
            .add_systems(PostUpdate, rooms::look_in.before(set_the_top))
            .add_systems(Last, |house: Res<House>, mut changes: ResMut<Changes>| {
                changes.0 += usize::from(house.is_changed());
            });
        app.update();
        let before = app.world().resource::<Changes>().0;
        for from_gate_m in [9., 10., 30.] {
            put_the_eye(&mut app, camera, from_gate_m);
            app.update();
        }
        assert_tops(&mut app, 101.);
        assert_eq!(app.world().resource::<Changes>().0, before);
    }

    /// Fails if a box whose top stays put is written again, which would mark it changed.
    #[test]
    fn a_top_that_stays_put_rewrites_no_transform() {
        #[derive(Resource, Default)]
        struct Written(usize);
        let (mut app, camera) = walk_with_probes();
        app.init_resource::<Written>().add_systems(
            Last,
            |probes: Query<(), (With<Recorded>, Changed<Transform>)>,
             mut written: ResMut<Written>| written.0 += probes.iter().count(),
        );
        put_the_eye(&mut app, camera, 20.);
        app.update();
        let written = app.world().resource::<Written>().0;
        app.update();
        put_the_eye(&mut app, camera, 30.);
        app.update();
        assert_eq!(app.world().resource::<Written>().0, written);
        put_the_eye(&mut app, camera, 9.5);
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Written>().0, written + 2);
    }

    /// Fails if a sky map on anything but the walk's camera counts.
    #[test]
    fn a_sky_map_on_something_else_hangs_nothing() {
        let (mut app, _) = walk(all_four());
        app.world_mut().spawn(EnvironmentMapLight::default());
        settle(&mut app);
        assert!(probes(&mut app).is_empty());
    }

    /// Fails if one probe can hang with a picture short, or if a bad file is let through.
    #[test]
    fn a_missing_or_damaged_picture_hangs_no_probe() {
        let flat = {
            let mut file = ktx2_cube(4, 3);
            // The number of faces, after the magic and six other fields.
            file[36] = 1;
            file
        };
        let cut = ktx2_cube(4, 3)[..200].to_vec();
        let too_small_for_its_face = {
            let mut file = ktx2_cube(4, 1);
            file[20] = 8;
            file[24] = 8;
            file
        };
        for bad in [None, Some(cut), Some(flat), Some(too_small_for_its_face)] {
            let folder = all_four();
            folder.remove_asset(Path::new(FILES[3]));
            if let Some(bytes) = bad {
                folder.insert_asset(Path::new(FILES[3]), bytes);
            }
            let (mut app, camera) = walk(folder);
            give_a_sky_map(&mut app, camera);
            settle(&mut app);
            assert!(probes(&mut app).is_empty());
            let pictures = app.world().resource::<RecordedPictures>();
            assert!(pictures.evening.specular.is_reported);
            assert!(!pictures.day.diffuse.is_reported);
        }
    }

    /// Fails if a probe hangs in the frame that sends its pictures to the graphics card, where
    /// Bevy would pass it by, if a picture is left behind, or if one is sent before it is wanted.
    #[test]
    fn the_probes_hang_a_frame_after_their_pictures_are_sent_to_the_graphics_card() {
        let (mut app, camera) = walk(all_four());
        settle(&mut app);
        assert_eq!(usages(&app), [RenderAssetUsages::MAIN_WORLD; 4]);
        app.world_mut()
            .entity_mut(camera)
            .insert(EnvironmentMapLight::default());
        app.update();
        assert_eq!(usages(&app), [RenderAssetUsages::default(); 4]);
        assert!(probes(&mut app).is_empty());
        app.update();
        assert_eq!(probes(&mut app).len(), 2);
    }

    fn usages(app: &App) -> Vec<RenderAssetUsages> {
        let images = app.world().resource::<Assets<Image>>();
        each_picture(app.world().resource::<RecordedPictures>())
            .map(|picture| {
                let image = images.get(&picture.handle).expect(&picture.path);
                image.asset_usage
            })
            .collect()
    }

    /// Fails if a still hour writes the probes again, which would mark them changed.
    #[test]
    fn a_still_hour_writes_no_probe() {
        #[derive(Resource, Default)]
        struct Written(usize);
        let (mut app, camera) = walk(all_four());
        app.init_resource::<Written>().add_systems(
            PostUpdate,
            |probes: Query<(), (With<Recorded>, Changed<EnvironmentMapLight>)>,
             mut written: ResMut<Written>| written.0 += probes.iter().count(),
        );
        settle(&mut app);
        give_a_sky_map(&mut app, camera);
        let written = app.world().resource::<Written>().0;
        assert!(written > 0);
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Written>().0, written);
        app.insert_resource(ShownHour::at(MIDNIGHT));
        app.update();
        assert_eq!(app.world().resource::<Written>().0, written + 2);
    }

    /// Fails if the box moves or shrinks off the hall, or grows out to the front or the square.
    #[test]
    fn the_box_holds_the_hall_and_leaves_out_the_front_and_the_square() {
        let (mut app, _) = walk_with_probes();
        let world = app.world_mut();
        let mut probes = world.query_filtered::<&LightProbe, With<Recorded>>();
        for probe in probes.iter(world) {
            assert_eq!(probe.falloff, Vec3::splat(0.02));
        }
        for point in [
            Vec3::new(1.6, 57.1, -108.),
            Vec3::new(40.5, 80., -108.),
            Vec3::new(1.6, 80., -146.9),
            Vec3::new(1.6, 124., -108.),
        ] {
            assert!(every_box_holds(&mut app, point), "the hall's {point}");
        }
        for point in [Vec3::new(2., 58., -12.), Vec3::new(3., 60., 100.)] {
            assert!(!every_box_holds(&mut app, point), "outside, {point}");
        }
    }

    /// A walk as far as the hall's light asks about it.
    fn a_walk() -> OnFoot {
        OnFoot {
            walker: Walker::default(),
            rules: WalkRules::default(),
            saved: SavedView {
                orbit: OrbitCamera::default().0,
                transform: Transform::IDENTITY,
                grab_cursor: false,
            },
            figure: Entity::PLACEHOLDER,
            eye: eye::Eye::default(),
            steering: Steering::default(),
            active: false,
            moving: false,
            leave: false,
        }
    }

    /// Asks [`end_the_walk_when_asked`] to end the walk in the next frame.
    #[derive(Resource)]
    struct EndOfTheWalk;

    /// Ends the walk as `choose_start` does: from `Read`, by a command.
    fn end_the_walk_when_asked(mut commands: Commands, asked: Option<Res<EndOfTheWalk>>) {
        if asked.is_some() {
            commands.remove_resource::<EndOfTheWalk>();
            commands.remove_resource::<OnFoot>();
        }
    }

    /// Home with the hall as `great_hall::add` wires it, beside a sky map, before any walk. The
    /// walk's sets are configured as `on_foot::add` does it.
    fn home_with_the_hall() -> (App, Entity) {
        let mut app = before_the_house(all_four());
        let mut square = Square::flat(Vec3::ZERO);
        square.rooms = Some(Extent {
            low: Vec3::ZERO,
            high: Vec3::ONE,
        });
        app.add_plugins(StatesPlugin)
            .insert_state(AppState::Home)
            .configure_sets(
                Update,
                (
                    OnFootSystems::Read,
                    OnFootSystems::Step,
                    OnFootSystems::Pose,
                )
                    .chain()
                    .run_if(in_state(AppState::Home)),
            )
            .init_resource::<Trial>()
            .insert_resource(Stone::Square(square))
            .add_systems(OnExit(AppState::Home), exit)
            .add_systems(Update, end_the_walk_when_asked.in_set(OnFootSystems::Read));
        add_the_hall(&mut app);
        app.insert_resource(ChangedStrengths::Nowhere);
        let camera = camera_at_the_gate(&mut app);
        app.world_mut()
            .entity_mut(camera)
            .insert(EnvironmentMapLight::default());
        (app, camera)
    }

    /// The lights before the windows, the probes, and whether the pictures are held.
    fn what_hangs(app: &mut App) -> (usize, usize, bool) {
        let world = app.world_mut();
        let lights = world
            .query_filtered::<(), (With<HallLight>, With<HomeScene>)>()
            .iter(world)
            .count();
        let probes = world
            .query_filtered::<(), (With<Recorded>, With<HomeScene>)>()
            .iter(world)
            .count();
        (
            lights,
            probes,
            world.contains_resource::<RecordedPictures>(),
        )
    }

    fn assert_windows_at(app: &mut App, lumens: f32) {
        let world = app.world_mut();
        let mut lights = world.query_filtered::<&PointLight, With<HallLight>>();
        for light in lights.iter(world) {
            assert!(
                (light.intensity - lumens).abs() < 1.,
                "{} is not {lumens}",
                light.intensity
            );
        }
    }

    fn end_the_walk(app: &mut App) {
        app.world_mut().insert_resource(EndOfTheWalk);
    }

    fn leave_home(app: &mut App) {
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::Match);
    }

    /// Fails if `great_hall::add` loses `request_the_pictures`, one of the two `take_down`s, its
    /// order after the walk's sets or the windows' order after the probes, or if anything stays
    /// when Home is left during a walk.
    #[test]
    fn a_walk_brings_the_halls_light_and_its_end_or_leaving_home_takes_it_away() {
        let (mut app, camera) = home_with_the_hall();
        let windows = HallStrengths::built_in().windows;
        let ways_out: [fn(&mut App); 2] = [end_the_walk, leave_home];
        for way_out in ways_out {
            app.world_mut().insert_resource(a_walk());
            app.update();
            assert_eq!(what_hangs(&mut app), (5, 0, true), "a walk begins");
            settle(&mut app);
            assert_eq!(what_hangs(&mut app), (5, 2, true));
            assert_windows_at(&mut app, windows.beside_the_record.day);
            app.world_mut()
                .entity_mut(camera)
                .remove::<EnvironmentMapLight>();
            app.update();
            assert_eq!(what_hangs(&mut app), (5, 0, true));
            assert_windows_at(&mut app, windows.alone.day);
            app.world_mut()
                .entity_mut(camera)
                .insert(EnvironmentMapLight::default());
            app.update();
            assert_windows_at(&mut app, windows.beside_the_record.day);
            way_out(&mut app);
            app.update();
            assert_eq!(what_hangs(&mut app), (0, 0, false), "the walk is over");
            // The assets are dropped at the start of the frame after their last handle.
            app.update();
            assert!(app.world().resource::<Assets<Image>>().is_empty());
        }
    }

    fn hangs_a_light_of(app: &mut App, lumens: f32) -> bool {
        let world = app.world_mut();
        let mut lights = world.query::<&PointLight>();
        lights.iter(world).any(|light| light.intensity == lumens)
    }

    /// Fails if the lamps are hung before the changed file is read, or the next walk keeps the
    /// numbers of the one before it.
    #[test]
    fn the_halls_lamps_hang_with_the_numbers_of_the_changed_file() {
        let scratch = Scratch::new("hall-light-hung");
        let file = scratch.0.join("great_hall_light.ron");
        let (mut app, _) = home_with_the_hall();
        house_lamps::add(&mut app);
        let lamps = "wall_lamps: 250000.0";
        assert!(BUILT_IN_STRENGTHS.contains(lamps), "{lamps}");
        app.insert_resource(ChangedStrengths::Named(file.clone()));
        let built_in = HallStrengths::built_in().wall_lamps();
        for (number, lumens) in [("1234.0", 1234.), ("5678.0", 5678.)] {
            let text = BUILT_IN_STRENGTHS.replace(lamps, &format!("wall_lamps: {number}"));
            std::fs::write(&file, text).expect("a changed file");
            app.world_mut().insert_resource(a_walk());
            app.update();
            assert!(hangs_a_light_of(&mut app, lumens), "{lumens} lumens");
            assert!(!hangs_a_light_of(&mut app, built_in));
            end_the_walk(&mut app);
            app.update();
            assert!(!hangs_a_light_of(&mut app, lumens), "the walk is over");
        }
    }

    /// Fails if the recorded pictures are not cubes of the sizes the probes were made for.
    #[test]
    #[ignore = "reads the four recorded pictures in AETHERFALL_HOUSE_DIR"]
    fn the_recorded_pictures_load_as_cubes() {
        assert!(
            std::env::var_os("AETHERFALL_HOUSE_DIR").is_some(),
            "AETHERFALL_HOUSE_DIR names the folder of the pictures"
        );
        let mut app = App::new();
        rooms::register_source(&mut app);
        let mut app = with_images(app);
        let pictures = RecordedPictures::request(app.world().resource::<AssetServer>());
        app.insert_resource(pictures);
        settle(&mut app);
        let pictures = app.world().resource::<RecordedPictures>();
        let images = app.world().resource::<Assets<Image>>();
        for kind in Recorded::BOTH {
            let cubes = pictures.of(kind);
            for (picture, face_px, levels) in [(&cubes.diffuse, 32, 1), (&cubes.specular, 256, 9)] {
                let image = images.get(&picture.handle).expect(&picture.path);
                check_the_cube(image).expect(&picture.path);
                let texture = &image.texture_descriptor;
                assert_eq!(texture.size.width, face_px, "{}", picture.path);
                assert_eq!(texture.mip_level_count, levels, "{}", picture.path);
            }
        }
    }
}

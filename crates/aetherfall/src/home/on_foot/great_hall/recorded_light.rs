//! The great hall's own light all round, as it was recorded in the hall by day and in the evening.
//!
//! - **Two probes in one box.** A reflection probe lights only what stands in its box, so the city
//!   outside keeps its sky. The two share a surface by weight and Bevy divides the sum by the
//!   weights (`environment_map.wesl`), so each carries twice its strength.
//! - **Both or none.** One probe alone would keep its doubled strength, so they hang only when all
//!   four pictures are there.
//! - **Only beside a sky map.** A view's first environment map changes the pipelines of every mesh
//!   (`MeshPipelineKey::ENVIRONMENT_MAP`), and plants vanish while those compile. So the probes hang
//!   only while the camera has a map of its own, and nothing here puts one on it.
//! - **Checked before the graphics card.** A picture stays in main memory until it has shown to be
//!   a whole half-float cube: any other would stop the game on its way to the card.
//! - **`gt_*`.** None fits: the template has no light probe.

use std::{fmt, sync::Arc};

use bevy::{
    asset::{AssetLoadError, LoadState, RenderAssetUsages},
    image::ImageLoaderSettings,
    light::{EnvironmentMapLight, LightProbe},
    prelude::*,
    render::render_resource::{TextureFormat, TextureViewDimension},
};
use gt_camera::OrbitCamera;

use super::{DayNight, HallStrengths};
use crate::home::{
    HomeScene,
    art::windows::ShownHour,
    driver::HomeLook,
    on_foot::{OnFoot, OnFootSystems, Square, rooms, walking},
};

/// The box the pictures were recorded for, in city units from the city's root.
const MIDDLE: Vec3 = Vec3::new(1.6, 90.5, -108.);
const SIZE: Vec3 = Vec3::new(80., 69., 80.);
/// The share of the box, along each axis, over which the light ends.
const FALLOFF: f32 = 0.02;

const BYTES_A_TEXEL: usize = 8;
const FACES: u32 = 6;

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

    fn send_to_the_graphics_card(&mut self, images: &mut Assets<Image>) {
        for picture in self.all() {
            if let Some(mut image) = images.get_mut(&picture.handle)
                && image.asset_usage != RenderAssetUsages::default()
            {
                image.asset_usage = RenderAssetUsages::default();
            }
        }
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
            request_the_pictures.run_if(resource_added::<OnFoot>),
            (keep_the_probes, follow_the_hour)
                .chain()
                .in_set(HangOrDrop)
                .run_if(walking),
            take_down.run_if(resource_removed::<OnFoot>),
        )
            .chain()
            .in_set(OnFootSystems::Pose),
    );
}

fn request_the_pictures(mut commands: Commands, server: Res<AssetServer>, square: Res<Square>) {
    if square.rooms.is_some() {
        commands.insert_resource(RecordedPictures::request(&server));
    }
}

fn keep_the_probes(
    mut commands: Commands,
    sky_maps: Query<(), (With<OrbitCamera>, With<EnvironmentMapLight>)>,
    probes: Query<Entity, With<Recorded>>,
    pictures: Option<ResMut<RecordedPictures>>,
    server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    look: Res<HomeLook>,
) {
    let Some(mut pictures) = pictures else {
        return;
    };
    let is_wanted = pictures.are_complete(&server, &images) && !sky_maps.is_empty();
    if !is_wanted {
        for probe in &probes {
            commands.entity(probe).try_despawn();
        }
    } else if probes.is_empty() {
        pictures.send_to_the_graphics_card(&mut images);
        let middle = MIDDLE + Vec3::Y * look.table.root_height_m();
        for kind in Recorded::BOTH {
            commands.spawn(probe(kind, pictures.of(kind), middle));
        }
    }
}

/// A probe, dark until the hour is known.
fn probe(kind: Recorded, cubes: &Cubes, middle: Vec3) -> impl Bundle + use<> {
    (
        HomeScene,
        kind,
        LightProbe {
            falloff: Vec3::splat(FALLOFF),
        },
        EnvironmentMapLight {
            diffuse_map: cubes.diffuse.handle.clone(),
            specular_map: cubes.specular.handle.clone(),
            intensity: 0.,
            ..default()
        },
        Transform::from_translation(middle).with_scale(SIZE),
    )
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
        ecs::system::RunSystemOnce,
        image::{CompressedImageFormats, ImageLoader},
    };

    use super::*;
    use crate::home::{layout::builtin_table, text::HomeText};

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

    /// A walk that has begun, with `folder` as the house's files and a camera without a sky map.
    fn walk(folder: Dir) -> (App, Entity) {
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
        app.insert_resource(HallStrengths::built_in())
            .insert_resource(HomeLook {
                table: builtin_table(),
                text: HomeText::builtin().expect("Home's words"),
            })
            .insert_resource(ShownHour::at(NOON))
            .add_systems(Update, (keep_the_probes, follow_the_hour).chain());
        let server = app.world().resource::<AssetServer>();
        let pictures = RecordedPictures::request(server);
        app.insert_resource(pictures);
        let camera = app.world_mut().spawn(OrbitCamera::default()).id();
        (app, camera)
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
            let is_settled = [&pictures.day, &pictures.evening]
                .into_iter()
                .flat_map(|cubes| [&cubes.diffuse, &cubes.specular])
                .all(|picture| !matches!(picture.arrived(server, images), Ok(false)));
            if is_settled {
                app.update();
                return;
            }
            std::thread::park_timeout(Duration::from_millis(1));
        }
        panic!("the pictures neither arrived nor failed");
    }

    fn give_a_sky_map(app: &mut App, camera: Entity) {
        app.world_mut()
            .entity_mut(camera)
            .insert(EnvironmentMapLight::default());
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

    /// Fails if the probes hang before there is a sky map, or stay when it goes.
    #[test]
    fn the_probes_hang_only_beside_a_sky_map() {
        let (mut app, camera) = walk(all_four());
        settle(&mut app);
        assert!(probes(&mut app).is_empty());
        give_a_sky_map(&mut app, camera);
        let noon = [(Recorded::Day, 2000.), (Recorded::Evening, 0.)];
        let hung = probes(&mut app);
        assert_eq!(hung.len(), noon.len());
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

    /// Fails if an unchecked picture is bound for the graphics card, or a checked one is not.
    #[test]
    fn a_picture_goes_to_the_graphics_card_only_with_its_probe() {
        let (mut app, camera) = walk(all_four());
        settle(&mut app);
        let usage = |app: &App| {
            let pictures = app.world().resource::<RecordedPictures>();
            let images = app.world().resource::<Assets<Image>>();
            images
                .get(&pictures.day.specular.handle)
                .expect("the day's picture")
                .asset_usage
        };
        assert_eq!(usage(&app), RenderAssetUsages::MAIN_WORLD);
        give_a_sky_map(&mut app, camera);
        assert_eq!(usage(&app), RenderAssetUsages::default());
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
        let (mut app, camera) = walk(all_four());
        settle(&mut app);
        give_a_sky_map(&mut app, camera);
        let root = app.world().resource::<HomeLook>().table.root_height_m();
        let world = app.world_mut();
        let mut boxes = world.query_filtered::<(&Transform, &LightProbe), With<Recorded>>();
        assert_eq!(boxes.iter(world).count(), 2);
        for (place, probe) in boxes.iter(world) {
            assert_eq!(probe.falloff, Vec3::splat(0.02));
            let holds = |point: Vec3| {
                let inside = (point + Vec3::Y * root - place.translation) / place.scale;
                inside.abs().max_element() < 0.5
            };
            let hall = [
                Vec3::new(1.6, 57.1, -108.),
                Vec3::new(40.5, 80., -108.),
                Vec3::new(1.6, 80., -146.9),
                Vec3::new(1.6, 124., -108.),
            ];
            for point in hall {
                assert!(holds(point), "the hall's {point}");
            }
            for point in [Vec3::new(2., 58., -12.), Vec3::new(3., 60., 100.)] {
                assert!(!holds(point), "outside, {point}");
            }
        }
    }

    /// Fails if a probe or a picture outlives the walk.
    #[test]
    fn the_probes_and_their_pictures_go_with_the_walk() {
        let (mut app, camera) = walk(all_four());
        settle(&mut app);
        give_a_sky_map(&mut app, camera);
        let world = app.world_mut();
        let mut scene = world.query_filtered::<(), (With<Recorded>, With<HomeScene>)>();
        assert_eq!(scene.iter(world).count(), 2);
        world.run_system_once(take_down).expect("the walk ends");
        assert_eq!(scene.iter(world).count(), 0);
        assert!(!world.contains_resource::<RecordedPictures>());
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

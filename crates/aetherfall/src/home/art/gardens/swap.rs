//! The gardens' hand in the city: the modules they take out or replace, and the one frame in which
//! the originals go and the replacements and the plants come.
//!
//! No module is ever unloaded: the city treats a missing part as fatal. The originals are hidden,
//! and the replacements hang from the city root beside them, hidden until every file the gardens
//! draw has arrived, every flowering cover is there and the plants' render pipelines are made
//! (`Fitted`; `warming.rs`). Until then, and whenever the gardens go, the city stands as it was.
//!
//! A close mesh is given up instead, and so is a middle form. While Ultra is chosen each close mesh
//! is read against its line and then loaded; when either fails, its species loses it and the gardens
//! are fitted without it. The maps the close meshes share are read against their lines too, all of
//! them before any close mesh is asked for; when one fails, every species loses its close mesh.
//!
//! A middle form is asked for together with its species' close mesh, so that no plant is ranged
//! for a form that is not asked for. The release check has read its file; one that then does not
//! load is given up, and the gardens are planted anew without it.
//!
//! What has not ended long enough after every other file is late, not lost. The gardens are planted
//! without it and open, while its handles and reads are kept aside (`LateSpecies`) and seen to as
//! before. Once all of it has settled, the gardens are planted anew with what has come: the shown
//! bed stays (`OutgoingBed`) and goes in the frame in which the new one is `Fitted`.
//!
//! A bed that goes is out of the picture at once (`Uprooted`) and then removed a portion a picture,
//! but on leaving Home, where all of it goes at once.

use std::{
    collections::{BTreeMap, BTreeSet},
    mem,
    path::Path,
    task::Poll,
    thread::{self, JoinHandle},
};

use bevy::{
    asset::{AssetPath, UntypedAssetId, VisitAssetDependencies},
    ecs::{error::warn, system::SystemParam},
    gltf::{DefaultGltfImageSampler, GltfAssetLabel, GltfLoaderSettings, GltfMaterialName},
    image::ImageSamplerDescriptor,
    platform::collections::{HashMap, HashSet},
    prelude::*,
    shader::Shader,
    world_serialization::{WorldInstance, WorldInstanceReady, WorldInstanceSpawner},
};

use super::{
    CloseWaitLimit, GardenBed, GardenChoice, GardenFolder, GardenRow, GardenState, Portion,
    ReleaseCheck, StartupGraphics,
    far::FarGreen,
    give_up_close, give_up_middle,
    layout::{
        GardenError, GardenRelease, Tier, check_close_file, check_close_maps, close_maps_folder,
        species_file,
    },
    planting::{
        BedBeingPlanted, BedRanging, GardenChunk, GardenRoot, GardenSpecies, MeshRequests,
        SpeciesMeshes, species_compression,
    },
    refused,
    subtractions::{LoadedModule, ModuleAction, plan_subtractions},
    tiers::ViewLines,
    warming::SampledSpecies,
    wind::{GardenMaterial, GardenShader, Plants, WindClock},
};
use crate::home::art::{
    city::{
        CityModule, CityRoot, GARDENS_SOURCE, GardenReplacement, HeldForFirstPicture,
        HiddenByGardens, MemoryMoment, ModuleDigest, map_sampler,
    },
    water::{ShaderReport, ShaderWatch, StoneMaterial},
};

/// The most waiting for close meshes that one frame may count: a long frame must not stand in for
/// the frames in which they would have arrived.
const MOST_WAIT_PER_FRAME_S: f32 = 0.1;
/// How long late files are awaited before the log says which.
const LONG_LATE_WAIT_S: f32 = 60.0;
/// The most files that the line about a long wait names.
const MOST_FILES_NAMED: usize = 10;

/// The replacement modules' scenes by module name, held while the gardens are wanted.
#[derive(Resource, Default)]
pub(super) struct GardenScenes(pub(super) HashMap<String, Handle<WorldAsset>>);

/// On a city module the planted gardens take out or replace.
#[derive(Component)]
pub(super) struct Superseded;

/// On the garden root once everything it draws has arrived and can be drawn with the camera's
/// present look.
#[derive(Component)]
pub(in crate::home::art) struct Fitted {
    /// Only this layout includes every plant in the precomputed sun maps.
    pub(in crate::home::art) full_ultra: bool,
}

/// On the bed that stays shown while the next one is planted with the late meshes. It is no longer
/// a `GardenRoot`, so whatever plants into the gardens plants into the next one.
#[derive(Component)]
pub(super) struct OutgoingBed {
    /// How many species the next bed has late meshes of.
    late_species: usize,
}

/// The close meshes and middle forms that are late, as far as they have been asked for.
#[derive(Resource, Default)]
pub(super) struct LateSpecies(pub(super) GardenSpecies);

/// Has what was late waited for like the rest again, with its handles and reads kept.
pub(super) fn wait_for_the_late_again(
    release: &mut ReleaseCheck,
    species: &mut ResMut<GardenSpecies>,
    late: &mut ResMut<LateSpecies>,
) {
    if let ReleaseCheck::Ready(release) = release {
        release.end_lateness();
    }
    // Only a change is to be marked as one.
    if !late.0.is_empty() {
        species.take_all(&mut late.0);
    }
}

/// The bytes of the meshes and textures the gardens hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct GardenBytes {
    pub(super) meshes: u64,
    pub(super) textures: u64,
}

/// The resident city modules.
type Modules<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static CityModule,
        &'static ModuleDigest,
        &'static Transform,
    ),
    Without<GardenReplacement>,
>;

/// The modules the gardens supersede, hidden or not.
type Originals<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Visibility,
        Option<&'static HiddenByGardens>,
    ),
    With<Superseded>,
>;

/// The beds, those on their way out too.
type EveryBed = Or<(With<GardenBed>, With<Uprooted>)>;

/// On a bed on its way out: it is not shown, no system takes it for a bed, and its plants are
/// removed a portion a picture.
#[derive(Component)]
pub(super) struct Uprooted;

/// What taking over the city loads with.
#[derive(SystemParam)]
pub(super) struct Loader<'w> {
    server: Res<'w, AssetServer>,
    sampler: Option<Res<'w, DefaultGltfImageSampler>>,
    scenes: ResMut<'w, GardenScenes>,
}

impl Loader<'_> {
    /// The scene that replaces `module`, loaded from `file` of the gardens release and sampled
    /// like the city's own maps.
    fn replacement(&mut self, module: &str, file: &str) -> Handle<WorldAsset> {
        let sampler = map_sampler(
            self.sampler
                .as_ref()
                .map_or_else(ImageSamplerDescriptor::linear, |sampler| sampler.get()),
        );
        let server = &self.server;
        self.scenes
            .0
            .entry(module.to_owned())
            .or_insert_with(|| {
                let path = AssetPath::from(file.to_owned()).with_source(GARDENS_SOURCE);
                server
                    .load_builder()
                    .with_settings(move |settings: &mut GltfLoaderSettings| {
                        settings.default_sampler = Some(sampler.clone());
                    })
                    .load(GltfAssetLabel::Scene(0).from_asset(path))
            })
            .clone()
    }
}

/// Marks the modules the release takes out or replaces and spawns the replacements, hidden. A
/// city the release was not fitted to refuses the gardens.
///
/// The game draws the city's detail modules alone, so the detail subtractions are the ones applied
/// at every quality.
pub(super) fn take_over_the_city(
    mut commands: Commands,
    mut state: ResMut<GardenState>,
    mut loader: Loader,
    cities: Query<Entity, With<CityRoot>>,
    modules: Modules,
) {
    let (ReleaseCheck::Ready(release), Ok(city)) = (&state.release, cities.single()) else {
        return;
    };
    let loaded: Vec<LoadedModule> = modules
        .iter()
        .map(|(_, module, digest, _)| LoadedModule {
            name: &module.0,
            sha256: &digest.0,
        })
        .collect();
    let plan = match plan_subtractions(&release.subtractions.detail, &release.flowering, &loaded) {
        Ok(plan) => plan,
        Err(error) => {
            state.release = refused(GardenError::Plan(error));
            return;
        }
    };
    for (entity, module, _, transform) in &modules {
        match plan.get(&module.0) {
            Some(ModuleAction::Omit) => {
                commands.entity(entity).insert(Superseded);
            }
            Some(ModuleAction::Replace {
                file,
                sha256,
                keep_covers,
            }) => {
                commands.entity(entity).insert(Superseded);
                commands
                    .spawn((
                        ChildOf(city),
                        module.clone(),
                        ModuleDigest(sha256.clone()),
                        GardenReplacement {
                            keep_covers: keep_covers.clone(),
                        },
                        WorldAssetRoot(loader.replacement(&module.0, file)),
                        *transform,
                        Visibility::Hidden,
                    ))
                    .observe(leave_to_the_hold);
            }
            Some(ModuleAction::Keep) | None => {}
        }
    }
}

/// Keeps Home's loading cover from waiting for what a replacement's scene draws: the city holds for
/// the gardens, and gives up in time when a file of theirs never arrives.
fn leave_to_the_hold(
    ready: On<WorldInstanceReady>,
    children: Query<&Children>,
    mut commands: Commands,
) {
    for part in children.iter_descendants(ready.entity) {
        commands.entity(part).try_insert(HeldForFirstPicture);
    }
}

/// The files the gardens draw with.
#[derive(SystemParam)]
pub(super) struct DrawnFiles<'w> {
    server: Res<'w, AssetServer>,
    meshes: Res<'w, Assets<Mesh>>,
    materials: Res<'w, Assets<StandardMaterial>>,
    stones: Option<Res<'w, Assets<StoneMaterial>>>,
    images: Res<'w, Assets<Image>>,
    scenes: Res<'w, Assets<WorldAsset>>,
    spawner: Option<Res<'w, WorldInstanceSpawner>>,
    shader: Option<Res<'w, GardenShader>>,
    shaders: Option<Res<'w, Assets<Shader>>>,
}

/// What the root of one replacement module carries.
type ReplacementRoot = (
    Entity,
    &'static CityModule,
    &'static GardenReplacement,
    &'static WorldAssetRoot,
    Option<&'static WorldInstance>,
);

/// The replacements and what their spawned scenes hold.
#[derive(SystemParam)]
pub(super) struct Replacements<'w, 's> {
    roots: Query<'w, 's, ReplacementRoot>,
    children: Query<'w, 's, &'static Children>,
    meshes: Query<'w, 's, &'static Mesh3d>,
    materials: Query<'w, 's, &'static MeshMaterial3d<StandardMaterial>>,
    /// What the weathered stone puts on a mesh in the place of its file's surface.
    stones: Query<'w, 's, &'static MeshMaterial3d<StoneMaterial>>,
    names: Query<'w, 's, &'static Name>,
    material_names: Query<'w, 's, &'static GltfMaterialName>,
    superseded: Query<'w, 's, (), With<Superseded>>,
}

/// What the files the gardens draw have come to this frame.
#[derive(Default)]
struct Arrivals {
    waiting: bool,
    lost: BTreeSet<String>,
    meshes: HashSet<AssetId<Mesh>>,
    images: HashSet<AssetId<Image>>,
}

impl Arrivals {
    /// Whether the asset is here; one that is not is still waited for, or lost.
    fn note<A: Asset>(&mut self, assets: &Assets<A>, server: &AssetServer, id: AssetId<A>) -> bool {
        if assets.contains(id) {
            return true;
        }
        let id = id.untyped();
        if server
            .get_load_state(id)
            .is_some_and(|state| state.is_failed())
        {
            self.lost.insert(file_of(server, id));
        } else {
            self.waiting = true;
        }
        false
    }

    /// The plants' shader: no sample may be drawn before it is here.
    fn note_shader(&mut self, files: &DrawnFiles) {
        if let (Some(shader), Some(shaders)) = (&files.shader, &files.shaders) {
            self.note(shaders, &files.server, shader.0.id());
        }
    }

    fn note_mesh(&mut self, files: &DrawnFiles, id: AssetId<Mesh>) {
        if self.note(&files.meshes, &files.server, id) {
            self.meshes.insert(id);
        }
    }

    /// A surface and every texture it binds. `standard` is the part of it that binds them: an
    /// extended material does not report its base's textures as its own dependencies.
    fn note_surface<M: Asset>(
        &mut self,
        files: &DrawnFiles,
        surfaces: &Assets<M>,
        id: AssetId<M>,
        standard: fn(&M) -> &StandardMaterial,
    ) {
        if !self.note(surfaces, &files.server, id) {
            return;
        }
        let Some(surface) = surfaces.get(id) else {
            return;
        };
        standard(surface).visit_dependencies(&mut |dependency| {
            if let Ok(image) = dependency.try_typed::<Image>()
                && self.note(&files.images, &files.server, image)
            {
                self.images.insert(image);
            }
        });
    }

    /// A map the weathered stone adds to a surface, the border's second one or the joints' relief:
    /// one of the city's shared maps, which the city loads and counts, and which leaves the main
    /// world once on the card. So it is waited for and not weighed, not even when the surface binds
    /// it like a map of its own.
    fn note_shared_map(&mut self, files: &DrawnFiles, map: &Handle<Image>) {
        self.images.remove(&map.id());
        let id = map.id().untyped();
        match files.server.get_load_state(id) {
            Some(state) if state.is_failed() => {
                self.lost.insert(file_of(&files.server, id));
            }
            Some(state) if !state.is_loaded() => self.waiting = true,
            _ => {}
        }
    }

    fn note_species(&mut self, files: &DrawnFiles, meshes: &SpeciesMeshes) {
        self.note_mesh(files, meshes.mesh.id());
        if let Some(surface) = &meshes.surface {
            self.note_surface(files, &files.materials, surface.id(), |plain| plain);
        } else if files.meshes.contains(&meshes.mesh) {
            // A mesh already resident when requested gets its surface next PreUpdate.
            self.waiting = true;
        }
    }

    /// Every mesh `choice` holds but those Ultra alone draws, which `note_close` notes.
    fn note_every_plants_meshes(
        &mut self,
        files: &DrawnFiles,
        species: &GardenSpecies,
        choice: GardenChoice,
        far: &FarGreen,
    ) {
        for mesh in far.meshes() {
            self.note_mesh(files, mesh.id());
        }
        for ((tier, _), meshes) in species.held_at(choice) {
            if !tier.is_ultras_alone() {
                self.note_species(files, meshes);
            }
        }
    }

    /// Notes the usable close mesh of each species, where `choice` holds them, and its middle
    /// form. One that is here counts with the other files; the failed and the awaited are
    /// returned. A close mesh that is not asked for yet, its file still being read, is awaited.
    fn note_close(
        &mut self,
        files: &DrawnFiles,
        release: &GardenRelease,
        species: &GardenSpecies,
        choice: GardenChoice,
    ) -> CloseMeshes {
        let mut close = CloseMeshes::default();
        if !choice.held_tiers().contains(&Tier::Close) {
            return close;
        }
        for name in release.species.keys() {
            if release.has_usable_close(name) {
                self.note_forms_of(files, name, species, &mut close);
            }
        }
        close
    }

    /// The late meshes, as `note_close` notes those waited for.
    fn note_the_late(
        &mut self,
        files: &DrawnFiles,
        release: &GardenRelease,
        late: &GardenSpecies,
    ) -> CloseMeshes {
        let mut absent = CloseMeshes::default();
        for name in release.late_close() {
            self.note_forms_of(files, name, late, &mut absent);
        }
        // A middle form that is late on its own stands beside a close mesh the gardens have.
        for name in release.late_middle().difference(release.late_close()) {
            if let Some(middle) = late.0.get(&(Tier::Middle, name.clone())) {
                self.note_ultra_mesh(files, (Tier::Middle, name), middle, &mut absent);
            }
        }
        absent
    }

    /// Notes the close mesh of `name` in `species` and its middle form. The middle form is judged
    /// only once the close mesh is here: a close mesh that cannot be had takes it along, and one
    /// that is late costs it nothing.
    fn note_forms_of(
        &mut self,
        files: &DrawnFiles,
        name: &str,
        species: &GardenSpecies,
        absent: &mut CloseMeshes,
    ) {
        let Some(meshes) = species.close_of(name) else {
            absent.awaited.push((Tier::Close, name.to_owned()));
            return;
        };
        if self.note_ultra_mesh(files, (Tier::Close, name), meshes, absent)
            && let Some(middle) = species.0.get(&(Tier::Middle, name.to_owned()))
        {
            self.note_ultra_mesh(files, (Tier::Middle, name), middle, absent);
        }
    }

    /// Notes one mesh that Ultra alone draws, and says whether it is here: then it counts with the
    /// other files, and else it goes to `absent`.
    fn note_ultra_mesh(
        &mut self,
        files: &DrawnFiles,
        (tier, species): (Tier, &str),
        meshes: &SpeciesMeshes,
        absent: &mut CloseMeshes,
    ) -> bool {
        let mut one = Self::default();
        one.note_species(files, meshes);
        let mesh = || (tier, species.to_owned());
        if let Some(why) = one.loss() {
            absent.failed.push((mesh(), why));
            false
        } else if one.waiting {
            absent.awaited.push(mesh());
            false
        } else {
            self.meshes.extend(one.meshes);
            self.images.extend(one.images);
            true
        }
    }

    /// Why the files noted cannot all be had, if any is lost.
    fn loss(&self) -> Option<GardenError> {
        self.lost.first().map(|first| GardenError::DoesNotLoad {
            first: first.clone(),
            count: self.lost.len(),
        })
    }

    /// A replacement's scene, and once it is spawned everything the scene draws.
    fn note_replacements(&mut self, files: &DrawnFiles, replacements: &Replacements) {
        for (root, _, _, scene, instance) in &replacements.roots {
            let spawned = instance.is_some_and(|instance| {
                files
                    .spawner
                    .as_ref()
                    .is_some_and(|spawner| spawner.instance_is_ready(**instance))
            });
            if !spawned {
                // A scene that is loaded and not yet spawned is waited for too.
                if self.note(&files.scenes, &files.server, scene.0.id()) {
                    self.waiting = true;
                }
                continue;
            }
            for part in replacements.children.iter_descendants(root) {
                if let Ok(mesh) = replacements.meshes.get(part) {
                    self.note_mesh(files, mesh.id());
                }
                if let Ok(material) = replacements.materials.get(part) {
                    self.note_surface(files, &files.materials, material.id(), |plain| plain);
                }
                if let Ok(stone) = replacements.stones.get(part)
                    && let Some(stones) = files.stones.as_deref()
                {
                    self.note_surface(files, stones, stone.id(), |stone| &stone.base);
                    if let Some(weathered) = stones.get(stone.id()) {
                        for map in weathered.extension.further_maps() {
                            self.note_shared_map(files, &map);
                        }
                    }
                }
            }
        }
    }

    /// The bytes of every mesh and of every texture noted.
    fn bytes(&self, files: &DrawnFiles) -> GardenBytes {
        let meshes = self
            .meshes
            .iter()
            .filter_map(|&id| files.meshes.get(id))
            .map(|mesh| {
                let indices = mesh.get_index_buffer_bytes().map_or(0, <[u8]>::len);
                (mesh.get_vertex_buffer_size() + indices) as u64
            })
            .sum();
        let textures = self
            .images
            .iter()
            .filter_map(|&id| files.images.get(id))
            .map(texture_bytes)
            .sum();
        GardenBytes { meshes, textures }
    }
}

/// A mesh that Ultra alone draws: its tier and species.
type UltraMesh = (Tier, String);

/// The close meshes and middle forms that are not here.
#[derive(Default)]
struct CloseMeshes {
    /// Those that cannot be had, each with why.
    failed: Vec<(UltraMesh, GardenError)>,
    /// Those that have yet to arrive.
    awaited: Vec<UltraMesh>,
}

impl CloseMeshes {
    /// Counts a frame in which only these meshes are waited for, and once the wait that `load`
    /// holds has reached `limit_s` takes the awaited ones out as late.
    fn take_the_late(
        &mut self,
        load: &mut CloseLoad,
        frame_s: f32,
        limit_s: f32,
    ) -> Vec<UltraMesh> {
        if self.awaited.is_empty() {
            return Vec::new();
        }
        load.waited_s += frame_s.min(MOST_WAIT_PER_FRAME_S);
        if load.waited_s < limit_s {
            return Vec::new();
        }
        load.late_wait = LateWait::default();
        mem::take(&mut self.awaited)
    }
}

/// Notes the `awaited` as late, so that the gardens are planted without them, and keeps what has
/// been asked for of them in `late`. A late close mesh takes its middle form with it.
fn set_aside(
    release: &mut GardenRelease,
    species: &mut GardenSpecies,
    late: &mut GardenSpecies,
    awaited: &[UltraMesh],
) {
    warn!(
        "Home gardens: {} close meshes are late, the gardens open without them",
        awaited.len()
    );
    for (tier, name) in awaited {
        let forms: &[Tier] = if *tier == Tier::Close {
            &[Tier::Close, Tier::Middle]
        } else {
            &[Tier::Middle]
        };
        for &form in forms {
            release.note_late(form, name);
            species.hand_over(form, name, late);
        }
    }
}

/// A close file, or the close meshes' maps, being read against the lines.
type CloseCheck = JoinHandle<Result<(), GardenError>>;

/// How far the reading of the close meshes' maps has come.
#[derive(Default)]
enum MapsRead {
    #[default]
    Unread,
    Reading(CloseCheck),
    Passed,
}

/// How long what is late has been awaited, and whether the log has said what that is.
#[derive(Default)]
struct LateWait {
    waited_s: f32,
    told: bool,
}

/// The line that names what is still awaited after [`LONG_LATE_WAIT_S`].
pub(super) fn long_wait_line(awaited: &[UltraMesh]) -> String {
    let named: Vec<String> = awaited
        .iter()
        .take(MOST_FILES_NAMED)
        .map(|(tier, species)| species_file(*tier, species))
        .collect();
    format!(
        "Home gardens: still waiting for {} close files after {LONG_LATE_WAIT_S} s: {}",
        awaited.len(),
        named.join(", ")
    )
}

/// The reading of the close files, and the wait for their meshes.
#[derive(Resource, Default)]
pub(super) struct CloseLoad {
    /// The reads of the files against their lines whose answers are not taken yet, by species.
    /// Each is kept across leaving Ultra and across the limit, so that no file has two at once.
    pub(super) checks: BTreeMap<String, CloseCheck>,
    /// The maps the close meshes share, read once for all of them.
    maps: MapsRead,
    /// How long the close meshes alone have kept the gardens from being fitted.
    waited_s: f32,
    late_wait: LateWait,
}

impl CloseLoad {
    /// Begin the map check alongside the required payload on a new Ultra layout.
    /// If the thread cannot start, the regular request will try again and report any failure.
    pub(super) fn start_maps(&mut self, folder: &Path, pins: &BTreeMap<String, String>) {
        if let Ok(check) = start_maps_check(folder, pins) {
            self.maps = MapsRead::Reading(check);
        }
    }

    /// Gives the close meshes the whole limit again, and has maps that passed read again before
    /// another close mesh is asked for.
    pub(super) fn restart_the_wait(&mut self) {
        self.waited_s = 0.0;
        self.late_wait = LateWait::default();
        if matches!(self.maps, MapsRead::Passed) {
            self.maps = MapsRead::Unread;
        }
    }

    /// Counts a frame in which what is late is still awaited, and says once, after a long wait,
    /// what that is. It goes on being awaited.
    fn tell_a_long_wait(&mut self, frame_s: f32, awaited: &[UltraMesh]) {
        let wait = &mut self.late_wait;
        wait.waited_s += frame_s.min(MOST_WAIT_PER_FRAME_S);
        if !wait.told && wait.waited_s >= LONG_LATE_WAIT_S {
            wait.told = true;
            warn!("{}", long_wait_line(awaited));
        }
    }

    /// Starts reading the close file of `species` against `sha256`, unless a read of it is kept.
    fn start(&mut self, folder: &Path, species: &str, sha256: &str) -> Result<(), GardenError> {
        if !self.checks.contains_key(species) {
            let check = start_file_check(folder, species, sha256)?;
            self.checks.insert(species.to_owned(), check);
        }
        Ok(())
    }

    /// What the kept read of the close file of `species` has found.
    fn answer(&mut self, species: &str) -> Poll<Result<(), GardenError>> {
        match self.checks.remove(species) {
            Some(running) if running.is_finished() => {
                Poll::Ready(found_by(running, || species_file(Tier::Close, species)))
            }
            Some(running) => {
                self.checks.insert(species.to_owned(), running);
                Poll::Pending
            }
            None => Poll::Pending,
        }
    }

    /// What reading the close meshes' maps against `pins` has found; starts the read where none
    /// is kept and none has passed.
    fn maps_checked(
        &mut self,
        folder: &Path,
        pins: &BTreeMap<String, String>,
    ) -> Poll<Result<(), GardenError>> {
        match mem::take(&mut self.maps) {
            MapsRead::Unread => match start_maps_check(folder, pins) {
                Ok(check) => {
                    self.maps = MapsRead::Reading(check);
                    Poll::Pending
                }
                Err(why) => Poll::Ready(Err(why)),
            },
            MapsRead::Reading(running) if running.is_finished() => {
                let found = found_by(running, close_maps_folder);
                if found.is_ok() {
                    self.maps = MapsRead::Passed;
                }
                Poll::Ready(found)
            }
            running @ MapsRead::Reading(_) => {
                self.maps = running;
                Poll::Pending
            }
            MapsRead::Passed => {
                self.maps = MapsRead::Passed;
                Poll::Ready(Ok(()))
            }
        }
    }
}

fn start_file_check(folder: &Path, species: &str, sha256: &str) -> Result<CloseCheck, GardenError> {
    let (folder, name, sha256) = (folder.to_owned(), species.to_owned(), sha256.to_owned());
    start_check(
        move || check_close_file(&folder, &name, &sha256),
        || species_file(Tier::Close, species),
    )
}

fn start_maps_check(
    folder: &Path,
    pins: &BTreeMap<String, String>,
) -> Result<CloseCheck, GardenError> {
    let (folder, pins) = (folder.to_owned(), pins.clone());
    start_check(move || check_close_maps(&folder, &pins), close_maps_folder)
}

/// Reads on a thread of its own: a read that never returns then holds no thread of a pool that
/// other work waits for. A dropped handle leaves the read to end by itself.
fn start_check(
    read: impl FnOnce() -> Result<(), GardenError> + Send + 'static,
    file: impl FnOnce() -> String,
) -> Result<CloseCheck, GardenError> {
    thread::Builder::new()
        .name("garden-close-check".to_owned())
        .spawn(read)
        .map_err(|error| unchecked(file(), &error.to_string()))
}

/// The answer of a read that has ended.
fn found_by(check: CloseCheck, file: impl FnOnce() -> String) -> Result<(), GardenError> {
    check
        .join()
        .unwrap_or_else(|_| Err(unchecked(file(), "its check stopped")))
}

fn unchecked(file: String, reason: &str) -> GardenError {
    GardenError::Unreadable {
        file,
        reason: reason.to_owned(),
    }
}

/// What loading the close files reads and writes, but for where the meshes are kept.
#[derive(SystemParam)]
pub(super) struct CloseFiles<'w> {
    graphics: Res<'w, StartupGraphics>,
    folder: Res<'w, GardenFolder>,
    row: Res<'w, GardenRow>,
    wind: Res<'w, WindClock>,
    server: Res<'w, AssetServer>,
    materials: ResMut<'w, Assets<GardenMaterial>>,
    load: ResMut<'w, CloseLoad>,
    time: Res<'w, Time<Real>>,
}

impl CloseFiles<'_> {
    /// Reads the close file of each of `unasked`, and the maps they share, against the lines. Once
    /// the maps pass, asks into `species` for the mesh of each file that matches; one that does not
    /// is given up, and so is every one when a map fails.
    fn ask_for(
        &mut self,
        release: &mut GardenRelease,
        species: &mut GardenSpecies,
        unasked: &[String],
    ) {
        let Ok(folder) = &self.folder.0 else {
            return;
        };
        // The files are read side by side with the maps.
        for name in unasked {
            if let Some(sha256) = release.close_pin(name)
                && let Err(why) = self.load.start(folder, name, sha256)
            {
                give_up_close(release, name, why);
            }
        }
        match self.load.maps_checked(folder, release.close_map_pins()) {
            Poll::Pending => return,
            Poll::Ready(Err(why)) => {
                for name in unasked {
                    give_up_close(release, name, why.clone());
                }
                return;
            }
            Poll::Ready(Ok(())) => {}
        }
        for name in unasked {
            match self.load.answer(name) {
                Poll::Pending => {}
                Poll::Ready(Ok(())) => {
                    let mut requests = MeshRequests {
                        release,
                        choice: self.row.0,
                        clock: &self.wind.buffer,
                        server: &self.server,
                        materials: &mut self.materials,
                        species,
                    };
                    let compression =
                        species_compression(Tier::Close, name, *self.graphics, release.profile);
                    requests.mesh(Tier::Close, name, compression);
                    requests.mesh(Tier::Middle, name, None);
                }
                Poll::Ready(Err(why)) => give_up_close(release, name, why),
            }
        }
    }
}

/// Reads and asks for each usable close mesh not asked for yet. Runs only before planting at Ultra.
pub(super) fn load_the_close_files(
    mut state: ResMut<GardenState>,
    mut files: CloseFiles,
    mut species: ResMut<GardenSpecies>,
) {
    let ReleaseCheck::Ready(release) = &mut state.release else {
        return;
    };
    let unasked: Vec<String> = release
        .species
        .keys()
        .filter(|name| release.has_usable_close(name) && species.close_of(name).is_none())
        .cloned()
        .collect();
    if !unasked.is_empty() {
        files.ask_for(release, &mut species, &unasked);
    }
}

/// The bed that is shown and that no other is on its way to replace.
type ShownBed<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static ChildOf),
    (With<GardenBed>, With<Fitted>, Without<OutgoingBed>),
>;

/// Goes on reading and asking for what is late, and gives up what cannot be had. Once all of it has
/// settled and the gardens are shown, plants them anew with what has come: the shown bed stays until
/// the new one is fitted.
pub(super) fn bring_in_the_late(
    mut commands: Commands,
    mut state: ResMut<GardenState>,
    mut files: CloseFiles,
    drawn: DrawnFiles,
    mut species: ResMut<GardenSpecies>,
    mut late: ResMut<LateSpecies>,
    shown: ShownBed,
) {
    let ReleaseCheck::Ready(release) = &mut state.release else {
        return;
    };
    if !release.has_late() {
        return;
    }
    let unasked: Vec<String> = release
        .late_close()
        .iter()
        .filter(|name| late.0.close_of(name).is_none())
        .cloned()
        .collect();
    if !unasked.is_empty() {
        files.ask_for(release, &mut late.0, &unasked);
    }
    let absent = Arrivals::default().note_the_late(&drawn, release, &late.0);
    give_up_lost(release, &mut late.0, absent.failed);
    if !absent.awaited.is_empty() {
        let frame_s = files.time.delta_secs();
        files.load.tell_a_long_wait(frame_s, &absent.awaited);
        return;
    }
    let Ok((bed, city)) = shown.single() else {
        return;
    };
    let late_species = late.0.species_count();
    release.end_lateness();
    species.take_all(&mut late.0);
    if late_species == 0 {
        return;
    }
    commands
        .entity(bed)
        .remove::<GardenRoot>()
        .insert(OutgoingBed { late_species });
    // The bed is spawned here and not by the planting, which would ask for every file again.
    commands.spawn((GardenBed(files.row.0), ChildOf(city.parent())));
}

/// A texture's bytes with every mip, from its description: its pixels may have left main memory
/// with the upload.
fn texture_bytes(image: &Image) -> u64 {
    let texture = &image.texture_descriptor;
    (0..texture.mip_level_count)
        .map(|mip| {
            let size = texture.size.mip_level_size(mip, texture.dimension);
            texture.format.theoretical_memory_footprint(size)
        })
        .sum()
}

/// The file an asset comes from, without the label of the part of it.
fn file_of(server: &AssetServer, id: UntypedAssetId) -> String {
    server
        .get_path(id)
        .map_or_else(|| id.to_string(), |path| path.without_label().to_string())
}

/// The first flowering cover a replacement must keep and does not show, by node or material name.
fn lost_cover(replacements: &Replacements) -> Option<GardenError> {
    replacements
        .roots
        .iter()
        .find_map(|(root, module, replacement, ..)| {
            let shown: BTreeSet<&str> = replacements
                .children
                .iter_descendants(root)
                .flat_map(|part| {
                    let node = replacements.names.get(part).ok().map(Name::as_str);
                    let material = replacements.material_names.get(part).ok();
                    node.into_iter()
                        .chain(material.map(|material| material.0.as_str()))
                })
                .collect();
            let cover = replacement
                .keep_covers
                .iter()
                .find(|cover| !shown.contains(cover.as_str()))?;
            Some(GardenError::LostCover {
                module: module.0.clone(),
                cover: cover.clone(),
            })
        })
}

type UnfittedBeds<'w, 's> = Query<
    'w,
    's,
    (Entity, Has<GardenRoot>, Has<BedBeingPlanted>),
    (With<GardenBed>, Without<Fitted>, Without<OutgoingBed>),
>;

/// Track arrivals and timeouts even before planting. Only a planted bed can be fitted.
#[derive(SystemParam)]
pub(super) struct Unfitted<'w, 's> {
    row: Res<'w, GardenRow>,
    roots: UnfittedBeds<'w, 's>,
    time: Res<'w, Time<Real>>,
    close_limit: Res<'w, CloseWaitLimit>,
    close: ResMut<'w, CloseLoad>,
    late: ResMut<'w, LateSpecies>,
    outgoing: Query<'w, 's, (Entity, &'static OutgoingBed)>,
}

/// Refuses the gardens when a pipeline of the plants' shader cannot be built. Bevy then draws
/// nothing for it and no longer counts it as compiling, so this runs before the quiet frames are
/// counted and the gardens are fitted. It also runs once they stand, for a pipeline first needed
/// then. A retry is no failure: Bevy retries until the shader's imports are in.
pub(super) fn refuse_a_broken_shader(
    watch: Res<ShaderWatch<Plants>>,
    mut state: ResMut<GardenState>,
) {
    if let ShaderReport::Failed(reason) = watch.report() {
        state.release = refused(GardenError::BrokenShader { reason });
    }
}

/// Marks the planted gardens `Fitted` once every file they draw has arrived, every flower is there
/// and the plants' pipelines are made, or refuses them when a file or a flower cannot be. A close
/// mesh that cannot be had refuses nothing: the release loses it. One that is late is set aside and
/// the gardens are planted without it. The bed that stayed shown meanwhile goes as this one is
/// fitted.
pub(super) fn fit_the_gardens(
    mut commands: Commands,
    mut state: ResMut<GardenState>,
    mut sampled: SampledSpecies,
    files: DrawnFiles,
    replacements: Replacements,
    mut unfitted: Unfitted,
) {
    let Ok((root, planted, being_planted)) = unfitted.roots.single() else {
        return;
    };
    let ReleaseCheck::Ready(release) = &mut state.release else {
        return;
    };
    let choice = unfitted.row.0;
    let plants = release.plants.len();
    let mut arrivals = Arrivals::default();
    arrivals.note_shader(&files);
    arrivals.note_every_plants_meshes(&files, &sampled.species, choice, &sampled.far);
    arrivals.note_replacements(&files, &replacements);
    // Before the close meshes: none is worth waiting for when the gardens are refused.
    if !arrivals.waiting
        && let Some(error) = arrivals.loss().or_else(|| lost_cover(&replacements))
    {
        state.release = refused(error);
        return;
    }
    let mut close = arrivals.note_close(&files, release, &sampled.species, choice);
    let late = if arrivals.waiting {
        Vec::new()
    } else {
        close.take_the_late(
            &mut unfitted.close,
            unfitted.time.delta_secs(),
            unfitted.close_limit.0,
        )
    };
    if !close.failed.is_empty() || !late.is_empty() {
        give_up_lost(release, &mut sampled.species, close.failed);
        if !late.is_empty() {
            set_aside(release, &mut sampled.species, &mut unfitted.late.0, &late);
        }
        // A planted tier must be replaced. An empty bed will use the survivors on its first try.
        if planted || being_planted {
            uproot(&mut commands, root);
        }
        return;
    }
    if !planted || arrivals.waiting || !close.awaited.is_empty() {
        return;
    }
    if !sampled.species.dressed_for(choice) || !sampled.warmed(&mut commands, choice) {
        return;
    }
    if state.weighed.is_none() {
        let replaced = replacements.roots.iter().len();
        let omitted = replacements
            .superseded
            .iter()
            .len()
            .saturating_sub(replaced);
        let bytes = arrivals.bytes(&files);
        info!(
            "Home gardens: fitted plants={plants} replaced={replaced} omitted={omitted} \
             mesh_bytes={} texture_bytes={}",
            bytes.meshes, bytes.textures
        );
        state.weighed = Some(bytes);
    }
    commands.entity(root).insert(Fitted {
        full_ultra: choice == GardenChoice::Ultra && state.profile == StartupGraphics::Full,
    });
    if let Ok((bed, outgoing)) = unfitted.outgoing.single() {
        // In the same frame as the new one shows: never none, never both.
        uproot(&mut commands, bed);
        info!(
            "Home gardens: the late close meshes are in, planted anew with {} species",
            outgoing.late_species
        );
        // The fit's close meshes and graphics memory are others now.
        state.told_fit = None;
    }
}

/// Gives up what of `species` cannot be had. A lost close mesh takes its middle form with it.
fn give_up_lost(
    release: &mut GardenRelease,
    species: &mut GardenSpecies,
    lost: Vec<(UltraMesh, GardenError)>,
) {
    for ((tier, name), why) in lost {
        if tier == Tier::Middle {
            species.0.remove(&(tier, name.clone()));
            give_up_middle(release, &name, &why);
        } else {
            species.drop_close_of(&name);
            give_up_close(release, &name, why);
        }
    }
}

/// Once for each choice whose gardens are fitted: says which close meshes Ultra draws, and marks
/// the graphics memory's moment.
pub(super) fn tell_the_fit(
    mut state: ResMut<GardenState>,
    files: DrawnFiles,
    species: Res<GardenSpecies>,
    far: Res<FarGreen>,
    lines: Res<ViewLines>,
    fitted: Query<&GardenRoot, With<Fitted>>,
    mut moments: MessageWriter<MemoryMoment>,
) {
    let Ok(garden) = fitted.single() else {
        return;
    };
    let choice = garden.choice;
    if state.told_fit == Some(choice) {
        return;
    }
    state.told_fit = Some(choice);
    if state.profile != StartupGraphics::Full {
        info!(
            "Home gardens: Auto fitted {} detail={} close={} far={}",
            state.profile,
            species
                .held_at(choice)
                .filter(|((tier, _), _)| *tier == Tier::Detail)
                .count(),
            garden.close.len(),
            far.meshes().count()
        );
    } else if choice == GardenChoice::Ultra
        && let ReleaseCheck::Ready(release) = &state.release
    {
        tell_what_ultra_draws(release, garden.close.len(), *lines);
    }
    moments.write(MemoryMoment::GardensFitted {
        quality: if state.profile == StartupGraphics::Full {
            choice.word()
        } else {
            super::AUTO
        },
        plant_bytes: plant_bytes(&files, &species, &far, choice),
    });
}

fn tell_what_ultra_draws(release: &GardenRelease, close_meshes: usize, lines: ViewLines) {
    if !release.has_close_tier() {
        info!("Home gardens: Ultra draws as High: this release has no close meshes");
    } else if close_meshes == 0 && release.has_late() {
        info!("Home gardens: Ultra holds no close mesh yet: the release's are late");
    } else if close_meshes == 0 {
        info!("Home gardens: Ultra holds no close mesh: none of the release's can be used");
    } else {
        info!(
            "Home gardens: Ultra draws the close meshes of {close_meshes} species, ranged for {} \
             lines",
            lines.count()
        );
    }
}

/// The bytes of the plants' own meshes and textures, without the replacement modules'.
fn plant_bytes(
    files: &DrawnFiles,
    species: &GardenSpecies,
    far: &FarGreen,
    choice: GardenChoice,
) -> u64 {
    let mut plants = Arrivals::default();
    for mesh in far.meshes() {
        plants.note_mesh(files, mesh.id());
    }
    for (_, meshes) in species.held_at(choice) {
        plants.note_species(files, meshes);
    }
    let bytes = plants.bytes(files);
    bytes.meshes + bytes.textures
}

/// The beds, fitted or not.
type Beds<'w, 's> =
    Query<'w, 's, (&'static mut Visibility, Has<Fitted>), (With<GardenBed>, Without<Superseded>)>;

/// The replacement modules.
type ReplacementModules<'w, 's> = Query<
    'w,
    's,
    &'static mut Visibility,
    (
        With<GardenReplacement>,
        Without<GardenBed>,
        Without<Superseded>,
    ),
>;

/// Shows the fitted gardens and their replacements and hides the modules they supersede, all in
/// one frame. Before they are fitted, the city stands as it was. A bed that is not fitted stays
/// hidden beside a shown one.
pub(super) fn show_the_gardens(
    mut commands: Commands,
    fitted: Query<(), With<Fitted>>,
    mut beds: Beds,
    mut replacements: ReplacementModules,
    mut originals: Originals,
) {
    let shown = !fitted.is_empty();
    for (mut visibility, is_fitted) in &mut beds {
        visibility.set_if_neq(shown_if(is_fitted));
    }
    for mut visibility in &mut replacements {
        visibility.set_if_neq(shown_if(shown));
    }
    for (entity, mut visibility, hidden) in &mut originals {
        match (shown, hidden) {
            (true, None) => {
                commands
                    .entity(entity)
                    .insert(HiddenByGardens { had: *visibility });
                visibility.set_if_neq(Visibility::Hidden);
            }
            (false, Some(hidden)) => show_again(&mut commands, entity, &mut visibility, hidden),
            (true, Some(_)) | (false, None) => {}
        }
    }
}

fn shown_if(shown: bool) -> Visibility {
    if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

fn show_again(
    commands: &mut Commands,
    original: Entity,
    visibility: &mut Visibility,
    hidden: &HiddenByGardens,
) {
    *visibility = hidden.had;
    commands.entity(original).try_remove::<HiddenByGardens>();
}

/// Takes `bed` out of the picture at once. Its plants stay, hidden, to be removed in portions
/// ([`remove_the_uprooted`]).
pub(super) fn uproot(commands: &mut Commands, bed: Entity) {
    commands.entity(bed).queue_handled(leave_the_gardens, warn);
}

/// From here on no system takes the bed, or a chunk of it, for one of the gardens'.
fn leave_the_gardens(mut bed: EntityWorldMut) {
    bed.remove::<(
        GardenBed,
        GardenRoot,
        Fitted,
        OutgoingBed,
        BedBeingPlanted,
        BedRanging,
    )>()
    .insert((Uprooted, Visibility::Hidden));
    let parts: Vec<Entity> = bed
        .get::<Children>()
        .map_or_else(Vec::new, |parts| parts.to_vec());
    bed.world_scope(|world| {
        for part in parts {
            world.entity_mut(part).remove::<GardenChunk>();
        }
    });
}

/// A city that has stopped is drawn no more, so a bed that is not whole would stay for ever.
pub(super) fn uproot_the_unfinished(
    mut commands: Commands,
    unfinished: Query<Entity, With<BedBeingPlanted>>,
) {
    for bed in &unfinished {
        uproot(&mut commands, bed);
    }
}

/// Removes the beds on their way out, as much as this picture's portion holds: each chunk with its
/// plants, from the end of the bed's list, where taking one costs no search, and the bed after the
/// last.
pub(super) fn remove_the_uprooted(
    mut commands: Commands,
    mut portion: ResMut<Portion>,
    beds: Query<(Entity, Option<&Children>), With<Uprooted>>,
    under: Query<&Children>,
) {
    for (bed, parts) in &beds {
        let parts = parts.map_or(&[][..], |parts| &parts[..]);
        for &part in parts.iter().rev() {
            // A far shape has nothing under it and counts as one.
            let meshes = under.get(part).map_or(1, |plants| plants.len());
            if !portion.take(meshes) {
                return;
            }
            commands.entity(part).despawn();
        }
        commands.entity(bed).despawn();
    }
}

/// Takes the gardens and their replacements out of the picture and gives the city back its own
/// modules.
pub(super) fn uproot_the_gardens(
    mut commands: Commands,
    beds: Query<Entity, With<GardenBed>>,
    replacements: Query<Entity, With<GardenReplacement>>,
    originals: Originals,
) {
    for bed in &beds {
        uproot(&mut commands, bed);
    }
    give_the_city_back(&mut commands, &replacements, originals);
}

/// On leaving Home: the gardens go at once, what was on its way out too.
pub(super) fn take_the_gardens_away(
    mut commands: Commands,
    beds: Query<Entity, EveryBed>,
    replacements: Query<Entity, With<GardenReplacement>>,
    originals: Originals,
) {
    for bed in &beds {
        commands.entity(bed).despawn();
    }
    give_the_city_back(&mut commands, &replacements, originals);
}

fn give_the_city_back(
    commands: &mut Commands,
    replacements: &Query<Entity, With<GardenReplacement>>,
    mut originals: Originals,
) {
    for replacement in replacements {
        commands.entity(replacement).despawn();
    }
    for (entity, mut visibility, hidden) in &mut originals {
        if let Some(hidden) = hidden {
            show_again(commands, entity, &mut visibility, hidden);
        }
        commands.entity(entity).try_remove::<Superseded>();
    }
}

//! The gardens' hand in the city: the modules they take out or replace, and the one frame in which
//! the originals go and the replacements and the plants come.
//!
//! No module is ever unloaded: the city treats a missing part as fatal. The originals are hidden,
//! and the replacements hang from the city root beside them, hidden until every file the gardens
//! draw has arrived, every flowering cover is there and the plants' render pipelines are made
//! (`Fitted`; `warming.rs`). Until then, and whenever the gardens go, the city stands as it was.

use std::collections::BTreeSet;

use bevy::{
    asset::{AssetPath, UntypedAssetId, VisitAssetDependencies},
    ecs::system::SystemParam,
    gltf::{DefaultGltfImageSampler, GltfAssetLabel, GltfLoaderSettings, GltfMaterialName},
    image::ImageSamplerDescriptor,
    platform::collections::{HashMap, HashSet},
    prelude::*,
    shader::Shader,
    world_serialization::{WorldInstance, WorldInstanceReady, WorldInstanceSpawner},
};

use super::{
    GardenChoice, GardenRow, GardenState, ReleaseCheck,
    layout::GardenError,
    planting::{GardenRoot, GardenSpecies},
    refused,
    subtractions::{LoadedModule, ModuleAction, plan_subtractions},
    warming::SampledSpecies,
    wind::GardenShader,
};
use crate::home::art::{
    city::{
        CityModule, CityRoot, GARDENS_SOURCE, GardenReplacement, HeldForFirstPicture,
        HiddenByGardens, MemoryMoment, ModuleDigest, map_sampler,
    },
    water::StoneMaterial,
};

/// The replacement modules' scenes by module name, held while the gardens are wanted.
#[derive(Resource, Default)]
pub(super) struct GardenScenes(pub(super) HashMap<String, Handle<WorldAsset>>);

/// On a city module the planted gardens take out or replace.
#[derive(Component)]
pub(super) struct Superseded;

/// On the garden root once everything it draws has arrived and can be drawn with the camera's
/// present look.
#[derive(Component)]
pub(super) struct Fitted;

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

/// What the gardens put into the city: their root and the replacement modules.
type Additions = Or<(With<GardenRoot>, With<GardenReplacement>)>;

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
            Some(ModuleAction::Replace { file, keep_covers }) => {
                commands.entity(entity).insert(Superseded);
                commands
                    .spawn((
                        ChildOf(city),
                        module.clone(),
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

    /// The border's second map of a weathered surface: one of the city's shared maps, which the
    /// city loads and counts, and which leaves the main world once on the card. So it is waited
    /// for and not weighed.
    fn note_second_map(&mut self, files: &DrawnFiles, map: &Handle<Image>) {
        let id = map.id().untyped();
        match files.server.get_load_state(id) {
            Some(state) if state.is_failed() => {
                self.lost.insert(file_of(&files.server, id));
            }
            Some(state) if !state.is_loaded() => self.waiting = true,
            _ => {}
        }
    }

    fn note_species(&mut self, files: &DrawnFiles, species: &GardenSpecies, choice: GardenChoice) {
        for (_, meshes) in species.held_at(choice) {
            self.note_mesh(files, meshes.mesh.id());
            self.note_surface(files, &files.materials, meshes.surface.id(), |plain| plain);
        }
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
                    let weathered = stones.get(stone.id());
                    if let Some(map) = weathered.and_then(|stone| stone.extension.second_map()) {
                        self.note_second_map(files, map);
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

/// Marks the planted gardens `Fitted` once every file they draw has arrived, every flower is there
/// and the plants' pipelines are made, or refuses them when a file or a flower cannot be.
pub(super) fn fit_the_gardens(
    mut commands: Commands,
    mut state: ResMut<GardenState>,
    row: Res<GardenRow>,
    mut sampled: SampledSpecies,
    files: DrawnFiles,
    replacements: Replacements,
    unfitted: Query<Entity, (With<GardenRoot>, Without<Fitted>)>,
) {
    let (ReleaseCheck::Ready(release), Ok(root)) = (&state.release, unfitted.single()) else {
        return;
    };
    let plants = release.plants.len();
    let mut arrivals = Arrivals::default();
    arrivals.note_shader(&files);
    arrivals.note_species(&files, &sampled.species, row.0);
    arrivals.note_replacements(&files, &replacements);
    if arrivals.waiting {
        return;
    }
    let lost = arrivals.lost.first().map(|first| GardenError::DoesNotLoad {
        first: first.clone(),
        count: arrivals.lost.len(),
    });
    if let Some(error) = lost.or_else(|| lost_cover(&replacements)) {
        state.release = refused(error);
        return;
    }
    if !sampled.species.dressed_for(row.0) || !sampled.warmed(&mut commands, row.0) {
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
    commands.entity(root).insert(Fitted);
}

/// Once for each choice whose gardens are fitted: says what Ultra holds that it does not draw, and
/// marks the graphics memory's moment.
pub(super) fn tell_the_fit(
    mut state: ResMut<GardenState>,
    files: DrawnFiles,
    species: Res<GardenSpecies>,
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
    if choice == GardenChoice::Ultra {
        tell_what_ultra_holds(species.close_count());
    }
    moments.write(MemoryMoment::GardensFitted {
        quality: choice.word(),
        plant_bytes: plant_bytes(&files, &species, choice),
    });
}

fn tell_what_ultra_holds(close_meshes: usize) {
    if close_meshes == 0 {
        info!("Home gardens: Ultra draws as High: this release has no close meshes");
    } else {
        info!(
            "Home gardens: Ultra holds the close meshes of {close_meshes} species, loaded and \
             not drawn yet"
        );
    }
}

/// The bytes of the plants' own meshes and textures, without the replacement modules'.
fn plant_bytes(files: &DrawnFiles, species: &GardenSpecies, choice: GardenChoice) -> u64 {
    let mut plants = Arrivals::default();
    plants.note_species(files, species, choice);
    let bytes = plants.bytes(files);
    bytes.meshes + bytes.textures
}

/// Shows the fitted gardens and their replacements and hides the modules they supersede, all in
/// one frame. Before they are fitted, the city stands as it was.
pub(super) fn show_the_gardens(
    mut commands: Commands,
    fitted: Query<(), With<Fitted>>,
    mut additions: Query<&mut Visibility, (Additions, Without<Superseded>)>,
    mut originals: Originals,
) {
    let shown = !fitted.is_empty();
    for mut visibility in &mut additions {
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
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

fn show_again(
    commands: &mut Commands,
    original: Entity,
    visibility: &mut Visibility,
    hidden: &HiddenByGardens,
) {
    *visibility = hidden.had;
    commands.entity(original).try_remove::<HiddenByGardens>();
}

/// Takes the gardens and their replacements away and gives the city back its own modules.
pub(super) fn uproot_the_gardens(
    mut commands: Commands,
    additions: Query<Entity, Additions>,
    mut originals: Originals,
) {
    for entity in &additions {
        commands.entity(entity).despawn();
    }
    for (entity, mut visibility, hidden) in &mut originals {
        if let Some(hidden) = hidden {
            show_again(&mut commands, entity, &mut visibility, hidden);
        }
        commands.entity(entity).try_remove::<Superseded>();
    }
}

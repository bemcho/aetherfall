//! The plants' render pipelines, made before the plants show.
//!
//! Bevy asks for a pipeline only when an entity is visible to a camera, compiles it in the
//! background and draws nothing until it is there. A swap made as soon as the files arrive would
//! take the old trees away some time before the new plants draw.
//!
//! One sample per species and tier stands for its plants: three corners of the same mesh, the same
//! material and a crossfading visibility range, so the same forward, prepass and shadow pipelines
//! are asked for through the same camera and light. The player cannot see it: at `SAMPLE_SCALE` it
//! is a tenth of a millimetre high and covers no pixel. It is still drawn, because Bevy's
//! visibility does not look at size, `NoFrustumCulling` keeps it in every view and `SAMPLE_END_M`
//! in every camera's range. The samples stay as long as the species they draw, in the picture and
//! in every shadow map of every frame: whole meshes there were 19 million triangles a pass.
//!
//! A species' sample has a child beside it that wears the twin of its material (`wind.rs`). So the
//! twin's pipelines are made with the others and it is on the card before a plant wears it, while
//! its shadow comes in or goes out (`casting.rs`). Far shapes never throw a shadow and have none.
//!
//! The gardens are fitted (`swap.rs`) only once no pipeline has been compiling for the city's own
//! quiet time. No sample is drawn before the city's own picture is complete, so a slow pipeline of
//! the gardens cannot keep that picture back. One that can never finish still would on the next
//! visit, as Bevy keeps it waiting for the whole launch: so no sample is drawn either before the
//! plants' shader has loaded. It imports only libraries built into the game. A pipeline that cannot
//! be built leaves the backlog and would pass for quiet: `swap.rs` refuses the gardens first. Later
//! in a visit:
//! - **Low to High** draws the detail samples. The old trees stand while the detail files load and
//!   their pipelines are made, then High swaps in in one frame.
//! - **High to Low** needs nothing new, so the Low plants swap in the frame they are planted.
//! - **To or from Ultra**, light through the leaves turns on or off in the species' materials,
//!   which picks other pipelines: their samples are drawn anew, and the old trees stand until
//!   those are quiet.
//! - **A new look of the camera** (F3, Clouds, or anything else that changes what a pipeline is
//!   made for) gives the city back, and swaps again once it is quiet. A look the launch has seen
//!   before is a short return of the old trees. The city is back in that very frame.

use std::{collections::BTreeSet, ops::Range};

use bevy::{
    asset::RenderAssetUsages,
    camera::{
        Hdr,
        visibility::{NoFrustumCulling, VisibilityRange},
    },
    core_pipeline::{
        prepass::{DepthPrepass, MotionVectorPrepass, NormalPrepass},
        tonemapping::Tonemapping,
    },
    ecs::system::SystemParam,
    light::EnvironmentMapLight,
    mesh::{Indices, VertexAttributeValues},
    pbr::{DistanceFog, ScreenSpaceAmbientOcclusion},
    prelude::*,
    render::{camera::TemporalJitter, view::Msaa},
};
use gt_gpu::{WarmUp, WarmUpRules};

use super::{
    GardenChoice,
    far::{FarGreen, FarPaint},
    layout::Tier,
    planting::GardenSpecies,
    swap::Fitted,
    wind::{GardenMaterial, thinned_twin},
};
use crate::{
    AppState,
    home::art::city::{self, HeldForFirstPicture, NewCity},
};

/// How small a sample stands: a metre of mesh is a tenth of a millimetre.
const SAMPLE_SCALE: f32 = 1e-4;
/// Farther than any camera gets, with a band at its end so the range crossfades as the plants' do.
const SAMPLE_END_M: Range<f32> = 1.0e6..2.0e6;
/// The most quiet one frame may count. A long frame must not stand in for the frames in which the
/// render world asks for the samples' pipelines and reports them. The quiet time has to last four
/// frames for that, and at this most it lasts just four: do not raise it.
const MOST_QUIET_PER_FRAME_S: f32 = 0.1;

/// What a sample stands for: a species in one tier, or the far shapes of one material.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum SampleOf {
    Species(Tier, String),
    Far(FarPaint),
}

impl SampleOf {
    fn throws_shadows(&self) -> bool {
        matches!(self, Self::Species(..))
    }

    fn name(&self) -> String {
        match self {
            Self::Species(tier, species) => format!("{species} {} sample", tier.name()),
            Self::Far(paint) => format!("far {paint:?} sample"),
        }
    }
}

/// A sample that is to be drawn.
struct Wanted {
    of: SampleOf,
    lets_light_through: bool,
    whole: Handle<Mesh>,
    material: Handle<GardenMaterial>,
}

/// The sample of one species in one tier or of one kind of far shape, as its surface was when the
/// sample was drawn.
#[derive(Component)]
pub(super) struct PipelineSample {
    of: SampleOf,
    lets_light_through: bool,
}

impl PipelineSample {
    pub(super) fn draws(&self, tier: Tier) -> bool {
        matches!(self.of, SampleOf::Species(of, _) if of == tier)
    }
}

/// On the child of a species' sample, which wears the twin of its material.
#[derive(Component)]
pub(super) struct TwinSample {
    /// The material whose twin it wears.
    pub(super) plain: AssetId<GardenMaterial>,
}

/// Whether the samples have been drawn through the camera's present look until no pipeline was
/// compiling.
#[derive(Resource, Default)]
pub(super) struct Warmth {
    look: Option<CameraLook>,
    quiet: WarmUp,
    warm: bool,
    /// The log has said that this wait is longer than the city's own would be.
    reported: bool,
}

impl Warmth {
    /// Whether the samples' pipelines are made, and so their materials are on the card.
    pub(super) fn is_warm(&self) -> bool {
        self.warm
    }

    #[cfg(test)]
    pub(super) fn already_warm() -> Self {
        Self {
            warm: true,
            ..Self::default()
        }
    }

    fn start_over(&mut self) {
        self.quiet = WarmUp::default();
        self.warm = false;
        self.reported = false;
    }

    /// Counts one frame of the wait. A backlog that never empties keeps the city as it is, and
    /// says so once.
    fn count(&mut self, delta_s: f32, compiling: bool) {
        if self.warm {
            return;
        }
        let rules = WarmUpRules::default();
        self.quiet
            .step(delta_s.min(MOST_QUIET_PER_FRAME_S), compiling, rules);
        self.warm = self.quiet.settled() >= rules.settle_s;
        if !self.warm && !self.reported && self.quiet.shown() >= rules.max_s {
            self.reported = true;
            warn!(
                "Home gardens: shader pipelines are still compiling after {} s; the city stays \
                 as it is until they are done",
                rules.max_s
            );
        }
    }
}

/// The species the gardens have asked for, the samples drawn of them and how warm those are.
#[derive(SystemParam)]
pub(super) struct SampledSpecies<'w, 's> {
    /// The fit takes the close meshes it gives up out of them (`swap.rs`).
    pub(super) species: ResMut<'w, GardenSpecies>,
    pub(super) far: Res<'w, FarGreen>,
    warmth: ResMut<'w, Warmth>,
    drawn: Query<'w, 's, (Entity, &'static PipelineSample)>,
    materials: ResMut<'w, Assets<GardenMaterial>>,
    meshes: Res<'w, Assets<Mesh>>,
    server: Res<'w, AssetServer>,
    city: Option<Res<'w, NewCity>>,
}

impl SampledSpecies<'_, '_> {
    /// Whether every species `choice` holds has its pipelines for the camera's look. Draws the
    /// samples that are missing, once the city's own picture is complete, which starts the quiet
    /// time again. The species' files must have arrived.
    pub(super) fn warmed(&mut self, commands: &mut Commands, choice: GardenChoice) -> bool {
        let missing = self.missing(choice);
        if missing.is_empty() {
            return self.warmth.warm;
        }
        if !city::own_picture_complete(self.city.as_ref().map(Res::clone)) {
            return false;
        }
        for wanted in missing {
            // A sample drawn of this mesh with its surface as it was stands for nothing now.
            for (stale, _) in self
                .drawn
                .iter()
                .filter(|(_, sample)| sample.of == wanted.of)
            {
                commands.entity(stale).despawn();
            }
            self.draw(commands, wanted);
        }
        self.warmth.start_over();
        false
    }

    /// The samples that `choice` needs and that are not drawn as they are to be.
    fn missing(&self, choice: GardenChoice) -> Vec<Wanted> {
        let drawn: BTreeSet<(&SampleOf, bool)> = self
            .drawn
            .iter()
            .map(|(_, sample)| (&sample.of, sample.lets_light_through))
            .collect();
        self.wanted(choice)
            .filter(|wanted| !drawn.contains(&(&wanted.of, wanted.lets_light_through)))
            .collect()
    }

    /// Spawns the sample of `wanted`, and beside it the twin's where its plants throw shadows.
    fn draw(&mut self, commands: &mut Commands, wanted: Wanted) {
        let mesh = sample_mesh(&wanted.whole, &self.meshes, &self.server);
        let name = wanted.of.name();
        let twin = wanted
            .of
            .throws_shadows()
            .then(|| self.add_twin(&wanted.material))
            .flatten();
        let plain = wanted.material.id();
        let sample = commands
            .spawn((
                PipelineSample {
                    of: wanted.of,
                    lets_light_through: wanted.lets_light_through,
                },
                unseen(name.clone(), mesh.clone(), wanted.material),
                Transform::from_scale(Vec3::splat(SAMPLE_SCALE)),
                DespawnOnExit(AppState::Home),
            ))
            .id();
        if let Some(twin) = twin {
            // As a child it goes when its sample does.
            commands.spawn((
                TwinSample { plain },
                ChildOf(sample),
                unseen(format!("{name} twin"), mesh, twin),
                Transform::IDENTITY,
            ));
        }
    }

    fn add_twin(&mut self, plain: &Handle<GardenMaterial>) -> Option<Handle<GardenMaterial>> {
        let Some(twin) = self.materials.get(plain).map(thinned_twin) else {
            warn!(
                "Home gardens: {plain:?} is gone and has no twin; its shadows come and go at once"
            );
            return None;
        };
        Some(self.materials.add(twin))
    }

    /// Every sample that `choice` needs.
    fn wanted(&self, choice: GardenChoice) -> impl Iterator<Item = Wanted> {
        let of_species = self
            .species
            .held_at(choice)
            .map(|((tier, species), meshes)| Wanted {
                of: SampleOf::Species(*tier, species.clone()),
                lets_light_through: meshes.lets_light_through(),
                whole: meshes.mesh.clone(),
                material: meshes.material.clone(),
            });
        let of_far_shapes = self.far.samples().map(|(paint, mesh, material)| Wanted {
            of: SampleOf::Far(paint.clone()),
            lets_light_through: self.far.lets_light_through(),
            whole: mesh.clone(),
            material: material.clone(),
        });
        of_species.chain(of_far_shapes)
    }
}

/// Three corners of `whole`, or `whole` itself where they cannot be taken: slower to draw, but it
/// asks for the same pipelines. The corners are drawn from the next frame on; `MOST_QUIET_PER_FRAME_S`
/// keeps the quiet time from being over before their pipelines are reported.
fn sample_mesh(whole: &Handle<Mesh>, meshes: &Assets<Mesh>, server: &AssetServer) -> Handle<Mesh> {
    if let Some(corners) = meshes.get(whole).and_then(three_corners) {
        server.add(corners)
    } else {
        warn!("Home gardens: a pipeline sample draws the whole of {whole:?}");
        whole.clone()
    }
}

/// The first three corners of `mesh` as a mesh of the same vertex layout. That and morph targets are
/// all of a mesh of loose triangles that picks its pipelines. `None` where it has morph targets,
/// fewer corners, an attribute of a format no plant has, or no corners left to read, as a mesh kept
/// for the card alone.
pub(in crate::home::art) fn three_corners(mesh: &Mesh) -> Option<Mesh> {
    if mesh.try_has_morph_targets().ok()? {
        return None;
    }
    let mut corners = Mesh::new(mesh.primitive_topology(), RenderAssetUsages::default());
    for (attribute, values) in mesh.try_attributes().ok()? {
        // The layout includes Bevy's compression flags as well as the formats.
        // Set them on the tiny sample before copying the actual packed vectors.
        if matches!(values, VertexAttributeValues::Snorm16x4(_)) {
            if attribute.id != Mesh::ATTRIBUTE_POSITION.id {
                return None;
            }
            // Far positions decode relative to the whole group's bounds.
            let bounds = mesh.final_aabb?;
            let low = bounds.min.to_array();
            corners.insert_attribute(
                Mesh::ATTRIBUTE_POSITION,
                vec![low, bounds.max.to_array(), low],
            );
            corners.compress_positions().ok()?;
        } else if matches!(values, VertexAttributeValues::Snorm16x2(_)) {
            if attribute.id == Mesh::ATTRIBUTE_NORMAL.id {
                corners.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0_f32, 1., 0.]; 3]);
                corners.compress_normals().ok()?;
            } else if attribute.id == Mesh::ATTRIBUTE_TANGENT.id {
                corners.insert_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[1.0_f32, 0., 0., 1.]; 3]);
                corners.compress_tangents().ok()?;
            } else {
                return None;
            }
        }
        corners.insert_attribute(*attribute, first_three(values)?);
    }
    Some(corners.with_inserted_indices(Indices::U32(vec![0, 1, 2])))
}

fn first_three(values: &VertexAttributeValues) -> Option<VertexAttributeValues> {
    use VertexAttributeValues::{
        Float16x2, Float16x4, Float32x2, Float32x3, Float32x4, Snorm16x2, Snorm16x4, Unorm16x4,
    };
    Some(match values {
        Float16x2(values) => Float16x2(values.get(..3)?.to_vec()),
        Float16x4(values) => Float16x4(values.get(..3)?.to_vec()),
        Snorm16x2(values) => Snorm16x2(values.get(..3)?.to_vec()),
        Snorm16x4(values) => Snorm16x4(values.get(..3)?.to_vec()),
        Unorm16x4(values) => Unorm16x4(values.get(..3)?.to_vec()),
        Float32x2(values) => Float32x2(values.get(..3)?.to_vec()),
        Float32x3(values) => Float32x3(values.get(..3)?.to_vec()),
        Float32x4(values) => Float32x4(values.get(..3)?.to_vec()),
        _ => return None,
    })
}

/// What draws a sample: where no one sees it, in every view and in every camera's range.
fn unseen(name: String, mesh: Handle<Mesh>, material: Handle<GardenMaterial>) -> impl Bundle {
    (
        Name::new(name),
        HeldForFirstPicture,
        Mesh3d(mesh),
        MeshMaterial3d(material),
        // Spawned after transform propagation: without it the sample is full size for a frame.
        GlobalTransform::from_scale(Vec3::splat(SAMPLE_SCALE)),
        Visibility::Visible,
        VisibilityRange {
            start_margin: 0.0..0.0,
            end_margin: SAMPLE_END_M,
            use_aabb: false,
        },
        NoFrustumCulling,
        Pickable::IGNORE,
    )
}

/// What of a camera picks the pipelines a mesh is drawn with: the parts of Bevy's view key that
/// this game's looks and settings change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CameraLook {
    msaa_samples: u32,
    hdr: bool,
    depth_prepass: bool,
    normal_prepass: bool,
    motion_vector_prepass: bool,
    temporal_jitter: bool,
    ssao: bool,
    sky_light: bool,
    fog: bool,
    tonemapping: Option<Tonemapping>,
}

#[derive(bevy::ecs::query::QueryData)]
pub(super) struct LookingCamera {
    camera: &'static Camera,
    msaa: Option<&'static Msaa>,
    hdr: Has<Hdr>,
    depth_prepass: Has<DepthPrepass>,
    normal_prepass: Has<NormalPrepass>,
    motion_vector_prepass: Has<MotionVectorPrepass>,
    temporal_jitter: Has<TemporalJitter>,
    ssao: Has<ScreenSpaceAmbientOcclusion>,
    sky_light: Has<EnvironmentMapLight>,
    fog: Has<DistanceFog>,
    tonemapping: Option<&'static Tonemapping>,
}

impl CameraLook {
    fn of(camera: &LookingCameraItem<'_, '_>) -> Self {
        Self {
            msaa_samples: camera.msaa.copied().unwrap_or_default().samples(),
            hdr: camera.hdr,
            depth_prepass: camera.depth_prepass,
            normal_prepass: camera.normal_prepass,
            motion_vector_prepass: camera.motion_vector_prepass,
            temporal_jitter: camera.temporal_jitter,
            ssao: camera.ssao,
            sky_light: camera.sky_light,
            fog: camera.fog,
            tonemapping: camera.tonemapping.copied(),
        }
    }
}

/// Watches the camera's look and, while it holds, counts the quiet frames of the samples drawn
/// through it. A new look needs new pipelines: the gardens are unfitted in the frame the look is
/// seen, which gives the city back until those are made.
pub(super) fn keep_warm(
    mut commands: Commands,
    mut warmth: ResMut<Warmth>,
    time: Res<Time<Real>>,
    shaders: city::CityShaders,
    cameras: Query<LookingCamera, With<Camera3d>>,
    samples: Query<(), With<PipelineSample>>,
    fitted: Query<Entity, With<Fitted>>,
) {
    let look = cameras
        .iter()
        .find(|camera| camera.camera.is_active)
        .map(|camera| CameraLook::of(&camera));
    if warmth.look != look {
        warmth.look = look;
        warmth.start_over();
        for root in &fitted {
            commands.entity(root).remove::<Fitted>();
        }
    } else if !samples.is_empty() {
        warmth.count(time.delta_secs(), shaders.pending() > 0);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use bevy::light::NotShadowCaster;
    use gt_settings::SetGameValue;

    use super::{
        super::{
            planting::GardenDecoration,
            swap_tests::{
                Source, choose, city_with_gardens, compiling, fit, release_with_models,
                samples_drawn,
            },
            tests::{INFILL_COVER, count},
            wind::{BREEZE, InShadowMaps, WindUniform, garden_material, thinned_twin},
        },
        *,
    };
    use crate::{
        home::{live_home_app, tests::add_headless_visibility},
        tests::Scratch,
    };

    fn gardens_with_samples(scratch: &Scratch) -> App {
        let folder = release_with_models(scratch, &[INFILL_COVER]);
        let (mut app, _source) = city_with_gardens(&folder, Source::default());
        compiling(&app, 1);
        samples_drawn(&mut app);
        app
    }

    /// The material each twin sample wears, by the plain material it is the twin of.
    fn twins(app: &mut App) -> BTreeMap<AssetId<GardenMaterial>, AssetId<GardenMaterial>> {
        app.world_mut()
            .query::<(&TwinSample, &MeshMaterial3d<GardenMaterial>)>()
            .iter(app.world())
            .map(|(sample, worn)| (sample.plain, worn.id()))
            .collect()
    }

    fn species_materials(app: &App) -> BTreeSet<AssetId<GardenMaterial>> {
        app.world()
            .resource::<GardenSpecies>()
            .held_at(GardenChoice::High)
            .map(|(_, meshes)| meshes.material.id())
            .collect()
    }

    #[test]
    fn every_species_in_every_tier_has_one_twin_drawn_before_the_gardens_fit() {
        let scratch = Scratch::new("gardens-twins-drawn");
        let mut app = gardens_with_samples(&scratch);
        assert_eq!(count::<Fitted>(&mut app), 0, "a pipeline still compiles");

        let twins = twins(&mut app);
        let plain: BTreeSet<_> = twins.keys().copied().collect();
        assert_eq!(plain, species_materials(&app));
        assert_eq!(count::<TwinSample>(&mut app), plain.len(), "one of each");
        let materials = app.world().resource::<Assets<GardenMaterial>>();
        for (&plain, &twin) in &twins {
            let (plain, twin) = (materials.get(plain).unwrap(), materials.get(twin).unwrap());
            assert_eq!(plain.extension.in_shadow_maps, InShadowMaps::Whole);
            assert_eq!(twin.extension.in_shadow_maps, InShadowMaps::Thinned);
            assert_eq!(twin.extension.wind, plain.extension.wind);
            assert_eq!(twin.base.base_color, plain.base.base_color);
        }
    }

    /// Bevy asks for the pipelines of what a view sees and a light draws.
    #[test]
    fn a_twin_is_drawn_as_its_sample_is_so_that_its_pipelines_are_made_too() {
        let scratch = Scratch::new("gardens-twins-pipelines");
        let mut app = gardens_with_samples(&scratch);
        let mut twins = app.world_mut().query_filtered::<(
            &ChildOf,
            &Mesh3d,
            &Visibility,
            &VisibilityRange,
            Has<NoFrustumCulling>,
            Has<NotShadowCaster>,
            Has<HeldForFirstPicture>,
        ), With<TwinSample>>();
        let drawn: Vec<_> = twins.iter(app.world()).collect();
        assert!(!drawn.is_empty());
        for (beside, mesh, visibility, range, unculled, shadowless, held) in drawn {
            let sample = app.world().entity(beside.parent());
            assert!(sample.contains::<PipelineSample>());
            assert_eq!(
                sample.get::<Mesh3d>().map(|mesh| mesh.id()),
                Some(mesh.id())
            );
            assert_eq!(*visibility, Visibility::Visible);
            assert!(!range.is_abrupt());
            assert!(unculled && held && !shadowless);
        }
    }

    /// The plants and stand-ins that wear a twin; the samples are neither.
    fn twins_worn(app: &mut App) -> usize {
        let twins: BTreeSet<_> = twins(app).into_values().collect();
        app.world_mut()
            .query_filtered::<&MeshMaterial3d<GardenMaterial>, Without<TwinSample>>()
            .iter(app.world())
            .filter(|worn| twins.contains(&worn.id()))
            .count()
    }

    fn materials_written(app: &mut App) -> usize {
        app.world_mut()
            .resource_mut::<Messages<AssetEvent<GardenMaterial>>>()
            .drain()
            .filter(|event| {
                matches!(
                    event,
                    AssetEvent::Added { .. } | AssetEvent::Modified { .. }
                )
            })
            .count()
    }

    /// The frames, with the swap tests' 100 ms each, that a shadow's way in or out has left after
    /// the one in which the camera moved.
    const FRAMES_LEFT_OF_A_FADE: usize = 6;

    #[test]
    fn a_camera_coming_and_going_leaves_no_twin_worn_and_writes_no_material() {
        let scratch = Scratch::new("gardens-twins-at-rest");
        let folder = release_with_models(&scratch, &[INFILL_COVER]);
        let (mut app, _source) = city_with_gardens(&folder, Source::default());
        let (near, far) = (Vec3::ZERO, Vec3::X * 5000.0);
        let camera = app
            .world_mut()
            .spawn((Camera3d::default(), GlobalTransform::from_translation(far)))
            .id();
        fit(&mut app);
        app.update();
        let plants = count::<GardenDecoration>(&mut app);
        assert!(plants > 0, "planted");
        materials_written(&mut app);

        for eye in [near, far] {
            *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
                GlobalTransform::from_translation(eye);
            app.update();
            assert!(twins_worn(&mut app) > 0, "on the way, seen from {eye}");
            for _ in 0..FRAMES_LEFT_OF_A_FADE {
                app.update();
                assert_eq!(materials_written(&mut app), 0, "seen from {eye}");
            }
            assert_eq!(twins_worn(&mut app), 0, "at rest, seen from {eye}");
        }
    }

    /// Each twin that a plant or a stand-in wears, with the plain material it is the twin of.
    fn worn_twins_and_their_plains(app: &mut App) -> Vec<(GardenMaterial, GardenMaterial)> {
        let plain_of: BTreeMap<_, _> = twins(app)
            .into_iter()
            .map(|(plain, twin)| (twin, plain))
            .collect();
        let worn: Vec<_> = app
            .world_mut()
            .query_filtered::<&MeshMaterial3d<GardenMaterial>, Without<TwinSample>>()
            .iter(app.world())
            .map(|worn| worn.id())
            .collect();
        let materials = app.world().resource::<Assets<GardenMaterial>>();
        let held = |id: AssetId<GardenMaterial>| materials.get(id).expect("a material").clone();
        worn.into_iter()
            .filter_map(|worn| plain_of.get(&worn).map(|&plain| (held(worn), held(plain))))
            .collect()
    }

    #[test]
    fn a_change_of_gardens_leaves_no_plant_in_a_twin_with_the_wind_of_before() {
        let scratch = Scratch::new("gardens-twins-wind");
        let folder = release_with_models(&scratch, &[INFILL_COVER]);
        let (mut app, _source) = city_with_gardens(&folder, Source::default());
        let (near, far) = (Vec3::ZERO, Vec3::X * 5000.0);
        let camera = app
            .world_mut()
            .spawn((Camera3d::default(), GlobalTransform::from_translation(far)))
            .id();
        let look_from = |app: &mut App, eye: Vec3| {
            *app.world_mut().get_mut::<GlobalTransform>(camera).unwrap() =
                GlobalTransform::from_translation(eye);
            app.update();
        };
        fit(&mut app);

        for choice in [GardenChoice::Low, GardenChoice::High] {
            choose(&mut app, choice);
            app.update();
            fit(&mut app);
            app.update();
            look_from(&mut app, near);

            let worn = worn_twins_and_their_plains(&mut app);
            assert!(!worn.is_empty(), "{choice:?}: no plant on its way");
            for (twin, plain) in worn {
                assert_eq!(plain.extension.wind.breeze, choice.breeze(), "{choice:?}");
                assert_eq!(twin.extension.wind, plain.extension.wind, "{choice:?}");
            }
            look_from(&mut app, far);
            for _ in 0..FRAMES_LEFT_OF_A_FADE {
                app.update();
            }
        }
    }

    fn edges(app: &App, materials: [&Handle<GardenMaterial>; 2]) -> [f32; 2] {
        let held = app.world().resource::<Assets<GardenMaterial>>();
        materials.map(|material| {
            let material = held.get(material).expect("a held material");
            material.extension.wind.leaf_shadow_softness
        })
    }

    fn choose_the_leaf_shadows(app: &mut App, value: &str) {
        app.world_mut().write_message(SetGameValue {
            key: "gfx_leaf_shadows".to_owned(),
            value: value.to_owned(),
        });
        app.update();
    }

    /// The row chosen Soft and then Fast in the running game, with one twin made before the first
    /// choice and one after it.
    #[test]
    fn the_leaf_shadows_row_reaches_a_twin_made_before_and_after_the_choice() {
        let scratch = Scratch::new("gardens-twins-leaf-shadows");
        std::fs::write(scratch.0.join("settings.txt"), "game.gardens = off\n")
            .expect("a settings file");
        let mut app = live_home_app(&scratch, add_headless_visibility);
        let wind = WindUniform::new(1.0, BREEZE);
        let surface = garden_material(default(), wind, Handle::default());
        let mut materials = app.world_mut().resource_mut::<Assets<GardenMaterial>>();
        let early_twin = materials.add(thinned_twin(&surface));
        let plain = materials.add(surface);
        app.world_mut().spawn(MeshMaterial3d(early_twin.clone()));
        app.update();

        choose_the_leaf_shadows(&mut app, "soft");
        assert_eq!(edges(&app, [&plain, &early_twin]), [1.0, 1.0]);

        let mut materials = app.world_mut().resource_mut::<Assets<GardenMaterial>>();
        let twin = materials.get(&plain).map(thinned_twin).expect("the plain");
        let late_twin = materials.add(twin);
        app.world_mut().spawn(MeshMaterial3d(late_twin.clone()));
        assert_eq!(edges(&app, [&plain, &late_twin]), [1.0, 1.0]);

        choose_the_leaf_shadows(&mut app, "fast");
        assert_eq!(edges(&app, [&plain, &early_twin]), [0.0, 0.0]);
        assert_eq!(edges(&app, [&plain, &late_twin]), [0.0, 0.0]);
    }
}

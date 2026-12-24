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
use gt_gpu::{PipelineBacklog, WarmUp, WarmUpRules};

use super::{
    GardenChoice,
    far::{FarGreen, FarPaint},
    layout::Tier,
    planting::GardenSpecies,
    swap::Fitted,
    wind::GardenMaterial,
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
    meshes: Res<'w, Assets<Mesh>>,
    server: Res<'w, AssetServer>,
    city: Option<Res<'w, NewCity>>,
}

impl SampledSpecies<'_, '_> {
    /// Whether every species `choice` holds has its pipelines for the camera's look. Draws the
    /// samples that are missing, once the city's own picture is complete, which starts the quiet
    /// time again. The species' files must have arrived.
    pub(super) fn warmed(&mut self, commands: &mut Commands, choice: GardenChoice) -> bool {
        let drawn: BTreeSet<(&SampleOf, bool)> = self
            .drawn
            .iter()
            .map(|(_, sample)| (&sample.of, sample.lets_light_through))
            .collect();
        let missing: Vec<Wanted> = self
            .wanted(choice)
            .filter(|wanted| !drawn.contains(&(&wanted.of, wanted.lets_light_through)))
            .collect();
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
            let mesh = sample_mesh(&wanted.whole, &self.meshes, &self.server);
            commands.spawn(sample(wanted, mesh));
        }
        self.warmth.start_over();
        false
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
        corners.insert_attribute(*attribute, first_three(values)?);
    }
    Some(corners.with_inserted_indices(Indices::U32(vec![0, 1, 2])))
}

fn first_three(values: &VertexAttributeValues) -> Option<VertexAttributeValues> {
    use VertexAttributeValues::{Float32x2, Float32x3, Float32x4};
    Some(match values {
        Float32x2(values) => Float32x2(values.get(..3)?.to_vec()),
        Float32x3(values) => Float32x3(values.get(..3)?.to_vec()),
        Float32x4(values) => Float32x4(values.get(..3)?.to_vec()),
        _ => return None,
    })
}

fn sample(wanted: Wanted, mesh: Handle<Mesh>) -> impl Bundle {
    let name = match &wanted.of {
        SampleOf::Species(tier, species) => format!("{species} {} sample", tier.name()),
        SampleOf::Far(paint) => format!("far {paint:?} sample"),
    };
    (
        Name::new(name),
        PipelineSample {
            of: wanted.of,
            lets_light_through: wanted.lets_light_through,
        },
        HeldForFirstPicture,
        Mesh3d(mesh),
        MeshMaterial3d(wanted.material),
        Transform::from_scale(Vec3::splat(SAMPLE_SCALE)),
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
        DespawnOnExit(AppState::Home),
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
    backlog: Res<PipelineBacklog>,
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
        warmth.count(time.delta_secs(), backlog.pending() > 0);
    }
}

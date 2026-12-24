//! Samples of the stone that shows more from close by, so that a mesh that comes near the camera or
//! leaves it never waits for a pipeline.
//!
//! Bevy asks for a pipeline only when an entity is visible to a camera, and draws nothing of the
//! entity until it is built. Which pipeline that is depends on the camera's look as well: the splash,
//! Home and every new antialiasing need their own. So each kind of stone ([`Kind`]) has three samples
//! under the city's root for as long as the joints or the grain are drawn, one in each of its
//! materials. No camera and no light ever leaves them out, so whatever look comes, the pipelines of
//! all three are asked for at once, with the city's own, and the loading cover waits for all but
//! those of pieces that it does not wait for either.
//!
//! The player cannot see a sample: at `SAMPLE_SCALE` it is smaller than a pixel.

use std::mem::{Discriminant, discriminant};

use bevy::{
    camera::visibility::NoFrustumCulling, ecs::system::SystemParam, pbr::StandardMaterialKey,
    platform::collections::HashSet, prelude::*,
};

use super::{
    Look, PlainMaterial, StoneMaterial,
    cells::KnownMeshes,
    city::{CityRoot, HeldForFirstPicture},
    joints::JointSheet,
    near::ReachMaterials,
};

/// How small a sample stands: the corners of a floor of 1 km are a millimetre apart.
const SAMPLE_SCALE: f32 = 1e-6;

/// What tells the samples of one kind from another's: what picks a piece's pipelines, apart from the
/// player's choices, and whether the cover waits for the piece.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Kind {
    /// The same ones for every mesh of one vertex layout.
    corners: Handle<Mesh>,
    surface: StandardMaterialKey,
    alpha: Discriminant<AlphaMode>,
    is_bordered: bool,
    sheet: Option<JointSheet>,
    has_grain_maps: bool,
    /// Home's cover waits for neither the piece nor its samples.
    is_held: bool,
}

impl Kind {
    fn of(corners: &Handle<Mesh>, stone: &StoneMaterial, is_held: bool) -> Self {
        let variation = &stone.extension;
        Self {
            corners: corners.clone(),
            surface: StandardMaterialKey::from(&stone.base),
            alpha: discriminant(&stone.base.alpha_mode),
            is_bordered: variation.seam.is_some(),
            sheet: variation.relief.as_ref().map(|relief| relief.sheet),
            has_grain_maps: variation.grain_maps.is_some(),
            is_held,
        }
    }
}

/// What a piece's kind is read from.
#[derive(SystemParam)]
pub(super) struct Kinds<'w> {
    known: Res<'w, KnownMeshes>,
    stones: Res<'w, Assets<StoneMaterial>>,
}

impl Kinds<'_> {
    /// The kind of a piece, or `None` while nothing is known of its mesh.
    fn of(&self, mesh: &Mesh3d, both: &ReachMaterials, is_held: bool) -> Option<Kind> {
        let mesh = self.known.of(mesh.0.id())?;
        let stone = self.stones.get(&both.far)?;
        Some(Kind::of(&mesh.corners, stone, is_held))
    }
}

/// One of the three samples of a kind.
#[derive(Component)]
pub(super) struct Sample {
    kind: Kind,
    #[expect(
        dead_code,
        reason = "held for as long as the sample is drawn: a change of look reaches only the stone \
                  of sources that are still there"
    )]
    source: Handle<StandardMaterial>,
}

/// The meshes that may be of a kind without samples.
type Newcomers<'w, 's> = Query<
    'w,
    's,
    (),
    (
        With<ReachMaterials>,
        Or<(Changed<ReachMaterials>, Changed<Mesh3d>)>,
    ),
>;

/// Keeps a sample of each kind of stone in each of its three materials while the joints or the grain
/// are drawn, and none while neither is.
pub(super) fn keep_drawn(
    mut commands: Commands,
    look: Look,
    root: Single<Entity, With<CityRoot>>,
    kinds: Kinds,
    newcomers: Newcomers,
    pieces: Query<(
        &ReachMaterials,
        &Mesh3d,
        &PlainMaterial,
        Has<HeldForFirstPicture>,
    )>,
    samples: Query<(Entity, &Sample)>,
) {
    if !look.close_detail_is_drawn() {
        for (sample, _) in &samples {
            commands.entity(sample).despawn();
        }
        return;
    }
    if newcomers.is_empty() && !look.close_detail_switched() {
        return;
    }
    let mut sampled: HashSet<Kind> = samples
        .iter()
        .map(|(_, sample)| sample.kind.clone())
        .collect();
    for (both, mesh, source, is_held) in &pieces {
        let Some(kind) = kinds.of(mesh, both, is_held) else {
            continue;
        };
        if sampled.insert(kind.clone()) {
            for material in [&both.near, &both.middle, &both.far] {
                let mut drawn = commands.spawn(sample(*root, kind.clone(), material, &source.0));
                if is_held {
                    drawn.insert(HeldForFirstPicture);
                }
            }
        }
    }
}

fn sample(
    root: Entity,
    kind: Kind,
    material: &Handle<StoneMaterial>,
    source: &Handle<StandardMaterial>,
) -> impl Bundle {
    let size = Vec3::splat(SAMPLE_SCALE);
    (
        Name::new("stone sample"),
        ChildOf(root),
        Mesh3d(kind.corners.clone()),
        MeshMaterial3d(material.clone()),
        Sample {
            kind,
            source: source.clone(),
        },
        Transform::from_scale(size),
        // Spawned after transform propagation: without it the sample is full size for a frame.
        GlobalTransform::from_scale(size),
        NoFrustumCulling,
        Pickable::IGNORE,
    )
}

#[cfg(test)]
mod tests {
    use std::any::TypeId;

    use bevy::{
        asset::RenderAssetUsages,
        camera::{Hdr, visibility::VisibleEntities},
        core_pipeline::prepass::DepthPrepass,
        light::NotShadowCaster,
        mesh::{MeshVertexBufferLayoutRef, MeshVertexBufferLayouts},
        render::view::Msaa,
    };
    use gt_surface::SurfaceDetail;

    use super::super::cells::tests::{mesh_of, patch};
    use super::super::near::tests::{
        camera_at, list_the_grain, near_app, piece, piece_of, set_joints,
    };
    use super::super::tests::switch;
    use super::super::{
        ShaderReport, ShaderWatch, Stone, StoneGrain, StoneKey, StoneStrength, joints,
        test_bordered_stone_material, test_stone_material,
    };
    use super::*;
    use crate::home::tests::add_headless_visibility;

    /// The stone on and one piece of the flags, the camera far off.
    fn sampled_app() -> (App, Entity) {
        let mut app = near_app();
        add_headless_visibility(&mut app);
        let piece = piece(&mut app, &[patch(0.0)]);
        camera_at(&mut app, Vec3::new(500.0, 0.0, 0.0));
        switch(&mut app, SurfaceDetail::Procedural);
        (app, piece)
    }

    fn samples(app: &mut App) -> Vec<Entity> {
        let mut drawn = app.world_mut().query_filtered::<Entity, With<Sample>>();
        drawn.iter(app.world()).collect()
    }

    fn stone_worn_by(app: &App, entity: Entity) -> Handle<StoneMaterial> {
        let worn = app.world().get::<MeshMaterial3d<StoneMaterial>>(entity);
        worn.expect("a stone material").0.clone()
    }

    fn stone<'a>(app: &'a App, handle: &Handle<StoneMaterial>) -> &'a StoneMaterial {
        let stones = app.world().resource::<Assets<StoneMaterial>>();
        stones.get(handle).expect("the stone material")
    }

    #[test]
    fn a_kind_has_one_sample_in_each_of_its_materials_however_many_pieces_it_has() {
        let (mut app, first) = sampled_app();
        piece(&mut app, &[patch(40.0)]);
        app.update();

        let drawn = samples(&mut app);
        assert_eq!(drawn.len(), 3);
        let worn: HashSet<_> = drawn.iter().map(|&one| stone_worn_by(&app, one)).collect();
        assert_eq!(worn, materials_of(&app, first));

        let usage = RenderAssetUsages::default();
        let coloured = mesh_of(&[patch(80.0)], usage)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0_f32; 4]; 3]);
        piece_of(&mut app, "flags", coloured);
        app.update();
        assert_eq!(samples(&mut app).len(), 6, "another vertex layout");

        piece_of(&mut app, "coping", mesh_of(&[patch(120.0)], usage));
        app.update();
        assert_eq!(samples(&mut app).len(), 9, "another sheet");
    }

    /// The materials that `piece` wears by turns.
    fn materials_of(app: &App, piece: Entity) -> HashSet<Handle<StoneMaterial>> {
        let both = app.world().get::<ReachMaterials>(piece).expect("materials");
        let ReachMaterials { near, middle, far } = both.clone();
        HashSet::from([near, middle, far])
    }

    fn layout_of(
        app: &App,
        entity: Entity,
        layouts: &mut MeshVertexBufferLayouts,
    ) -> MeshVertexBufferLayoutRef {
        let mesh = app.world().get::<Mesh3d>(entity).expect("a mesh");
        let meshes = app.world().resource::<Assets<Mesh>>();
        let mesh = meshes.get(&mesh.0).expect("its data");
        mesh.get_mesh_vertex_buffer_layout(layouts)
    }

    #[test]
    fn a_sample_is_laid_out_as_its_piece_casts_a_shadow_and_is_never_culled() {
        let (mut app, piece) = sampled_app();
        app.update();
        let mut layouts = MeshVertexBufferLayouts::default();
        let of_piece = layout_of(&app, piece, &mut layouts);

        for sample in samples(&mut app) {
            // The material is the piece's own, so its half of the key is the same.
            assert_eq!(layout_of(&app, sample, &mut layouts), of_piece);
            assert!(app.world().get::<NotShadowCaster>(sample).is_none());
            assert!(app.world().get::<NoFrustumCulling>(sample).is_some());
        }
    }

    /// The materials of what `camera` is to draw, the piece's left out.
    fn sampled_for(app: &mut App, camera: Entity) -> HashSet<Handle<StoneMaterial>> {
        let samples = samples(app);
        let seen = app.world().get::<VisibleEntities>(camera);
        seen.expect("a camera")
            .iter(TypeId::of::<Mesh3d>())
            .filter(|entity| samples.contains(entity))
            .map(|&entity| stone_worn_by(app, entity))
            .collect()
    }

    #[test]
    fn a_new_camera_with_another_look_asks_for_every_set_again_wherever_it_looks() {
        let (mut app, piece) = sampled_app();
        app.update();
        let materials = materials_of(&app, piece);
        let away_from_the_city = GlobalTransform::from(
            Transform::from_xyz(900.0, 50.0, 0.0).looking_to(Vec3::X, Vec3::Y),
        );
        let looks = [
            app.world_mut().spawn(Msaa::Sample4).id(),
            app.world_mut().spawn((Msaa::Off, DepthPrepass)).id(),
            app.world_mut().spawn((Msaa::Off, Hdr)).id(),
        ];

        for camera in looks {
            app.world_mut()
                .entity_mut(camera)
                .insert((Camera3d::default(), away_from_the_city));
            app.update();

            assert_eq!(sampled_for(&mut app, camera), materials);
        }
    }

    #[test]
    fn samples_stand_while_the_joints_or_the_grain_are_drawn_and_no_longer() {
        let (mut app, _) = sampled_app();

        set_joints(&mut app, joints::DeepJoints::Off);
        assert_eq!(samples(&mut app).len(), 3, "the grain's row alone");
        app.insert_resource(StoneGrain::Off);
        app.update();
        assert_eq!(samples(&mut app), []);
        set_joints(&mut app, joints::DeepJoints::On);
        assert_eq!(samples(&mut app).len(), 3, "the joints' row alone");

        switch(&mut app, SurfaceDetail::Classic);
        assert_eq!(samples(&mut app), []);
        switch(&mut app, SurfaceDetail::Procedural);
        assert_eq!(samples(&mut app).len(), 3);
    }

    /// The strength each sample shows and whether it has the grain.
    fn looks_of_samples(app: &mut App) -> Vec<(StoneStrength, bool)> {
        samples(app)
            .into_iter()
            .map(|sample| {
                let stone = stone(app, &stone_worn_by(app, sample));
                let is_grained = StoneKey::from(&stone.extension).grained;
                (stone.extension.strength, is_grained)
            })
            .collect()
    }

    #[test]
    fn a_change_of_look_reaches_the_samples_after_their_pieces_and_their_source_are_gone() {
        let mut app = near_app();
        list_the_grain(&mut app);
        let piece = piece(&mut app, &[patch(0.0)]);
        switch(&mut app, SurfaceDetail::Procedural);
        let mut looks = looks_of_samples(&mut app);
        looks.sort_unstable_by_key(|&(_, is_grained)| is_grained);
        let looks_with = |is_grained| (StoneStrength::Medium, is_grained);
        assert_eq!(looks, [false, true, true].map(looks_with));
        app.world_mut().despawn(piece);
        app.update();
        app.update();

        app.insert_resource(StoneStrength::Strong);
        app.insert_resource(StoneGrain::Off);
        app.update();

        assert_eq!(
            looks_of_samples(&mut app),
            [(StoneStrength::Strong, false); 3]
        );
    }

    #[test]
    fn whatever_else_picks_a_pipeline_has_samples_of_its_own() {
        let mut app = near_app();
        list_the_grain(&mut app);
        let plain = piece(&mut app, &[patch(0.0)]);
        switch(&mut app, SurfaceDetail::Procedural);
        let mut expected = 3;
        assert_eq!(samples(&mut app).len(), expected);
        let source = app.world().get::<PlainMaterial>(plain).expect("a source");
        let sources = app.world().resource::<Assets<StandardMaterial>>();
        let source = sources.get(&source.0).expect("its material").clone();
        let others = [
            (
                "seen from both sides",
                StandardMaterial {
                    cull_mode: None,
                    ..source.clone()
                },
            ),
            (
                "with holes",
                StandardMaterial {
                    alpha_mode: AlphaMode::Mask(0.5),
                    ..source.clone()
                },
            ),
            (
                "without the grain, whose slot is taken",
                StandardMaterial {
                    occlusion_texture: Some(Handle::default()),
                    ..source
                },
            ),
        ];

        for (why, material) in others {
            let piece = piece(&mut app, &[patch(0.0)]);
            let mut sources = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
            let material = sources.add(material);
            app.world_mut()
                .entity_mut(piece)
                .insert(MeshMaterial3d(material));
            app.update();

            expected += 3;
            assert_eq!(samples(&mut app).len(), expected, "{why}");
        }
    }

    #[test]
    fn a_marked_stone_is_of_another_kind_than_a_plain_one() {
        let corners = Handle::default();
        let plain = Kind::of(&corners, &test_stone_material(), false);
        let bordered = Kind::of(
            &corners,
            &test_bordered_stone_material(Handle::default()),
            false,
        );

        assert!(plain != bordered);
    }

    #[test]
    fn the_cover_waits_for_the_samples_of_those_pieces_alone_that_it_waits_for() {
        let mut app = near_app();
        let held = piece(&mut app, &[patch(0.0)]);
        app.world_mut().entity_mut(held).insert(HeldForFirstPicture);
        switch(&mut app, SurfaceDetail::Procedural);
        assert_eq!(held_samples(&mut app), [true; 3]);

        piece(&mut app, &[patch(40.0)]);
        app.update();

        let mut held = held_samples(&mut app);
        held.sort_unstable();
        assert_eq!(held, [false, false, false, true, true, true]);
    }

    /// Whether the cover leaves out each sample.
    fn held_samples(app: &mut App) -> Vec<bool> {
        let mut held = app
            .world_mut()
            .query_filtered::<Has<HeldForFirstPicture>, With<Sample>>();
        held.iter(app.world()).collect()
    }

    #[test]
    fn a_shader_given_up_on_takes_the_samples_along() {
        let (mut app, _) = sampled_app();

        app.world()
            .resource::<ShaderWatch<Stone>>()
            .publish(ShaderReport::Failed("boom".into()));
        app.update();

        assert_eq!(samples(&mut app), []);
    }
}

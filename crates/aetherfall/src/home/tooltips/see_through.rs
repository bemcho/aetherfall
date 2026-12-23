//! Values and signs that let the pointer through still want a tooltip. Bevy then has to hover
//! them, and everything that asks "is the pointer on the interface?" would take them for a cover:
//! a click or the wheel would stop short of the city. So each frame their hits leave the hover map
//! before any event or reader, and a stand-in takes their place after the readers of `PreUpdate`.
//! The stand-in is a child with no `Node`, so no reader takes it for interface, and the tooltip
//! finds the value as its parent.

use bevy::{
    ecs::entity::EntityHashMap,
    picking::{
        PickingSystems,
        backend::HitData,
        hover::{HoverMap, generate_hovermap, update_interactions},
        pointer::PointerId,
    },
    prelude::*,
};
use gt_hud::HudSystems;
use gt_settings::Tooltip;

/// How such a node is picked: hovered, and nothing below it is blocked. Nothing else in the game
/// is picked like this, so it is also how one is told apart.
const HOVERED_AND_PASSED: Pickable = Pickable {
    should_block_lower: false,
    is_hoverable: true,
};

/// A node of the game that is hovered for its tooltip only.
type SeeThrough = (With<Tooltip>, With<Node>);

/// The hits taken out of this frame's hover map.
#[derive(Resource, Default)]
struct Taken(Vec<(PointerId, Entity, HitData)>);

/// The stand-in of each node that a pointer rests on.
#[derive(Resource, Default)]
struct StandIns(EntityHashMap<Entity>);

pub(super) fn add(app: &mut App) {
    app.init_resource::<HoverMap>()
        .init_resource::<Taken>()
        .init_resource::<StandIns>()
        .add_systems(
            PreUpdate,
            (
                open_to_the_pointer.before(PickingSystems::Backend),
                // Before the map becomes the previous one, or each stand-in would be left and
                // entered every frame.
                remove_the_stand_ins.before(PickingSystems::Hover),
                take_see_through_hits
                    .after(generate_hovermap)
                    .before(update_interactions)
                    .in_set(PickingSystems::Hover),
                stand_in_for_them
                    .after(PickingSystems::Hover)
                    .after(HudSystems::Input),
            ),
        );
}

/// Lets the pointer rest on each node with a tooltip that it otherwise passes by.
fn open_to_the_pointer(mut nodes: Query<&mut Pickable, SeeThrough>) {
    for mut pickable in &mut nodes {
        if *pickable == Pickable::IGNORE {
            *pickable = HOVERED_AND_PASSED;
        }
    }
}

fn remove_the_stand_ins(mut hovered: ResMut<HoverMap>, stand_ins: Res<StandIns>) {
    for hits in hovered.values_mut() {
        hits.retain(|&hit, _| !stand_ins.0.values().any(|&stand_in| stand_in == hit));
    }
}

fn take_see_through_hits(
    mut hovered: ResMut<HoverMap>,
    nodes: Query<&Pickable, SeeThrough>,
    mut taken: ResMut<Taken>,
) {
    taken.0.clear();
    for (&pointer, hits) in hovered.iter_mut() {
        hits.retain(|&node, hit| {
            let passes = nodes
                .get(node)
                .is_ok_and(|pickable| *pickable == HOVERED_AND_PASSED);
            if passes {
                taken.0.push((pointer, node, hit.clone()));
            }
            !passes
        });
    }
}

/// Keeps one stand-in for each node a pointer rests on, and puts it where the node's hit was.
fn stand_in_for_them(
    mut taken: ResMut<Taken>,
    mut stand_ins: ResMut<StandIns>,
    mut hovered: ResMut<HoverMap>,
    living: Query<(), With<ChildOf>>,
    mut commands: Commands,
) {
    stand_ins.0.retain(|node, &mut stand_in| {
        let wanted = taken.0.iter().any(|(_, taken, _)| taken == node);
        // A despawned node took its stand-in with it, or left one that was still to be its child.
        let kept = wanted && living.contains(stand_in);
        if !kept {
            commands.entity(stand_in).try_despawn();
        }
        kept
    });
    for (pointer, node, hit) in taken.0.drain(..) {
        let stand_in = *stand_ins
            .0
            .entry(node)
            .or_insert_with(|| commands.spawn(ChildOf(node)).id());
        hovered.entry(pointer).or_default().insert(stand_in, hit);
    }
}

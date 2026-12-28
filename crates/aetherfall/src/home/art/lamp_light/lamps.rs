//! The lamps that stand in the city, read from its nodes.

use bevy::{ecs::system::SystemParam, prelude::*};

use super::{
    LampMap,
    map::{Grid, cells_missing_light, make_map, nearest_by_cell},
    table::LampTable,
};
use crate::home::art::city::{self, CityRoot, NewCity};

/// A node of the city that is a lamp, of the kind at this place in the table.
#[derive(Component)]
pub(super) struct LampNode(pub(super) usize);

/// Where one lamp's light stands in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Flame {
    pub(super) at: Vec3,
    pub(super) kind: usize,
}

impl Flame {
    pub(super) fn order(&self, other: &Self) -> std::cmp::Ordering {
        self.kind
            .cmp(&other.kind)
            .then_with(|| self.at.x.total_cmp(&other.at.x))
            .then_with(|| self.at.y.total_cmp(&other.at.y))
            .then_with(|| self.at.z.total_cmp(&other.at.z))
    }
}

/// The lamps as last read, and whether the map has yet to be made of them.
#[derive(Default)]
pub(super) struct Standing {
    flames: Vec<Flame>,
    is_new: bool,
    /// Removals can expire before the next part arrives.
    needs_read: bool,
}

impl Standing {
    /// Takes the lamps as they were `read` now, if they were, and gives them once they have stayed
    /// so for a frame.
    fn settle(&mut self, read: Option<Vec<Flame>>) -> Option<&[Flame]> {
        if let Some(flames) = read.filter(|flames| *flames != self.flames) {
            self.flames = flames;
            self.is_new = true;
            return None;
        }
        std::mem::take(&mut self.is_new).then_some(self.flames.as_slice())
    }
}

/// Nodes only: a mesh under a node is named after it too.
type ArrivedNodes = (Added<Name>, Without<Mesh3d>);

pub(super) fn mark_lamps(
    mut commands: Commands,
    table: Res<LampTable>,
    arrived: Query<(Entity, &Name), ArrivedNodes>,
) {
    for (node, name) in &arrived {
        if let Some(kind) = table.kind_of(name.as_str()) {
            commands.entity(node).insert(LampNode(kind));
        }
    }
}

type ArrivedOrMoved = (
    With<LampNode>,
    Or<(Added<LampNode>, Changed<GlobalTransform>)>,
);

#[derive(SystemParam)]
pub(super) struct LampChanges<'w, 's> {
    moved: Query<'w, 's, (), ArrivedOrMoved>,
    left: RemovedComponents<'w, 's, LampNode>,
}

pub(super) fn map_the_lamps(
    table: Res<LampTable>,
    lamps: Query<(&LampNode, &GlobalTransform)>,
    mut changes: LampChanges,
    city: Option<Res<NewCity>>,
    root: Single<&GlobalTransform, With<CityRoot>>,
    mut standing: Local<Standing>,
    mut map: ResMut<LampMap>,
) {
    // A quiet frame between two city files is not the end of streaming. Remember
    // every change but gather the final set only when the city can be drawn.
    standing.needs_read |= !changes.left.is_empty() || !changes.moved.is_empty();
    changes.left.clear();
    if !city::drawn(city) {
        return;
    }
    let read = std::mem::take(&mut standing.needs_read).then(|| table.flames(lamps.iter()));
    let Some(flames) = standing.settle(read) else {
        return;
    };
    let grid = Grid::of_root(root.translation());
    let cells = nearest_by_cell(&table, grid, flames);
    map.0 = Some(make_map(&table, grid, &cells).into_bytes());
    report(&table, grid, flames);
    let missing = cells_missing_light(&table, &cells);
    if missing > 0 {
        warn!(
            "City lamps: {missing} cells miss light of lamps they cannot hold, so it may end in a line"
        );
    }
}

fn report(table: &LampTable, grid: Grid, flames: &[Flame]) {
    let counts: Vec<String> = table
        .kinds
        .iter()
        .enumerate()
        .map(|(kind, lamp)| {
            let count = flames.iter().filter(|flame| flame.kind == kind).count();
            format!("{count} {}", lamp.node)
        })
        .collect();
    info!("City lamps: {}", counts.join(", "));
    let outside = flames
        .iter()
        .filter(|flame| !grid.holds(flame.at.xz(), table.kinds[flame.kind].reach_m))
        .count();
    if outside > 0 {
        warn!("City lamps: {outside} reach past the map, where their light ends");
    }
}

//! Only the active label set participates in world-anchor layout.
//! District labels are independent and remain under F2 control.

use bevy::prelude::*;

use super::{NewCity, names::NameLabels};
use crate::{
    home::{
        HomeMode, HomeSystems,
        scene::{PlaceView, TableDeck},
        views::ShelfProp,
    },
    widgets::WorldAnchor,
};

#[derive(Component)]
pub(in crate::home) struct LiveLabel;

#[derive(Component)]
struct StashedAnchor(Vec3, Visibility);

pub(super) fn add(app: &mut App) {
    app.add_systems(
        Update,
        (switch_labels, conceal_table_anchors)
            .after(super::CityUpdate)
            .after(HomeSystems::Sync)
            .run_if(resource_exists::<NewCity>),
    );
}

// Preserve the existing visibility of the deck and place glow inserts.
// The sample shelf belongs only to the standalone preview's sample Month.
type TableAnchor = Or<(With<TableDeck>, With<PlaceView>, With<ShelfProp>)>;

fn conceal_table_anchors(
    mode: Res<HomeMode>,
    mut anchors: Query<(&mut Visibility, Has<ShelfProp>), TableAnchor>,
) {
    for (mut visibility, shelf) in &mut anchors {
        if !shelf || *mode == HomeMode::RockCity {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

type LabelAnchor<'a> = (
    Entity,
    &'a mut Visibility,
    Option<&'a WorldAnchor>,
    Option<&'a StashedAnchor>,
);

fn switch_labels(
    mut commands: Commands,
    city: Res<NewCity>,
    mode: Res<HomeMode>,
    names: Res<NameLabels>,
    mut labels: Query<LabelAnchor, With<LiveLabel>>,
) {
    let live = city.shows() && *mode == HomeMode::Live && *names == NameLabels::Shown;
    for (entity, mut visibility, anchor, stashed) in &mut labels {
        if live {
            if let Some(saved) = stashed {
                commands
                    .entity(entity)
                    .remove::<StashedAnchor>()
                    .insert(WorldAnchor(saved.0));
                *visibility = saved.1;
            }
        } else {
            if let Some(anchor) = anchor {
                commands
                    .entity(entity)
                    .remove::<WorldAnchor>()
                    .insert(StashedAnchor(anchor.0, *visibility));
            }
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

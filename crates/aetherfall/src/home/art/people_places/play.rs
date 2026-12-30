//! The play pieces in the running game: they go on, their nodes follow in every level, and the walk
//! hears where their boxes are.
//!
//! - **The order.** The pieces move first, then the player steps, then the city's people. So a body
//!   meets a seat where this picture draws it.
//! - **The clock** is the people's: Pause and Settings stop it.
//! - **No silent failure.** A node that stands elsewhere than the table says is warned of and stays
//!   as the model has it, without boxes.

use bevy::{prelude::*, transform::TransformSystems};
use gt_settings::settings_closed;

use super::pieces::{PieceId, PlayPieces};
use crate::{
    AppState,
    home::{
        HomeSystems,
        driver::HomeLook,
        hud::{HomeNotice, show_in_notice},
        on_foot::{OnFoot, OnFootSystems, fixtures::MovingSolids},
    },
    pause::pause_closed,
};

const OWNER: &str = "play pieces";
/// A node farther from its place than this, in city units, is another city's.
const SAME_PLACE: f32 = 0.02;
const SAME_TURN_RAD: f32 = 0.01;

/// Whoever reads where a seat is comes after `Move`.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(in crate::home) enum PlayPiecesSystems {
    Move,
}

/// One level of a piece's moving part.
#[derive(Component)]
struct PartOf(PieceId);

pub(in crate::home) fn add(app: &mut App) {
    app.init_resource::<PlayPieces>()
        .init_resource::<MovingSolids>()
        .configure_sets(
            Update,
            PlayPiecesSystems::Move
                .before(OnFootSystems::Step)
                .before(HomeSystems::Sync)
                .run_if(in_state(AppState::Home)),
        )
        .add_systems(OnEnter(AppState::Home), start_anew)
        .add_systems(
            Update,
            (
                move_the_pieces
                    .run_if(pause_closed)
                    .run_if(settings_closed())
                    .in_set(PlayPiecesSystems::Move),
                name_the_piece_beside
                    .after(OnFootSystems::Step)
                    .run_if(in_state(AppState::Home)),
            ),
        )
        .add_systems(
            PostUpdate,
            (tag_the_parts, turn_the_parts)
                .chain()
                .before(TransformSystems::Propagate)
                .run_if(in_state(AppState::Home)),
        );
}

/// Whoever sat there is gone with the last visit.
fn start_anew(
    look: Option<Res<HomeLook>>,
    mut pieces: ResMut<PlayPieces>,
    mut solids: ResMut<MovingSolids>,
) {
    let root = look.map_or(0., |look| look.table.root_height_m());
    pieces.start_anew(root);
    solids.set(OWNER, pieces.boxes());
}

fn move_the_pieces(
    time: Res<Time<Virtual>>,
    walk: Option<Res<OnFoot>>,
    mut pieces: ResMut<PlayPieces>,
    mut solids: ResMut<MovingSolids>,
) {
    pieces.pass(walk.and_then(|walk| walk.passer()));
    if pieces.go_on(time.delta_secs()) {
        solids.set(OWNER, pieces.boxes());
    }
}

/// The nodes of models that have come since the last picture.
type NewNodes<'w, 's> =
    Query<'w, 's, (Entity, &'static Name, &'static Transform), (Added<Name>, Without<Mesh3d>)>;

/// Models arrive whenever their module has loaded.
fn tag_the_parts(
    mut commands: Commands,
    mut pieces: ResMut<PlayPieces>,
    mut solids: ResMut<MovingSolids>,
    nodes: NewNodes,
) {
    for (entity, name, stands) in &nodes {
        let Some(piece) = pieces.of_node(name) else {
            continue;
        };
        let rest = pieces.rest_pose(piece);
        if stands.translation.distance(rest.translation) > SAME_PLACE
            || stands.rotation.angle_between(rest.rotation) > SAME_TURN_RAD
        {
            warn!("Play pieces: {name} stands elsewhere than expected, so it does not move");
            continue;
        }
        commands.entity(entity).insert(PartOf(piece));
        if pieces.arrive(piece) {
            solids.set(OWNER, pieces.boxes());
        }
    }
}

fn turn_the_parts(pieces: Res<PlayPieces>, mut parts: Query<(&PartOf, &mut Transform)>) {
    for (part, mut stands) in &mut parts {
        let rotation = pieces.node_pose(part.0).rotation;
        if stands.rotation != rotation {
            stands.rotation = rotation;
        }
    }
}

/// Says once what the piece beside the player can do, and again after they have gone away.
fn name_the_piece_beside(
    walk: Option<Res<OnFoot>>,
    pieces: Res<PlayPieces>,
    mut notices: Query<&mut Text, With<HomeNotice>>,
    mut said: Local<Option<&'static str>>,
) {
    let words = walk
        .and_then(|walk| walk.passer())
        .and_then(|passer| pieces.words_at(passer.feet));
    if let Some(words) = words
        && *said != Some(words)
    {
        show_in_notice(&mut notices, words);
    }
    *said = words;
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;

    fn home() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<AppState>();
        add(&mut app);
        app.insert_state(AppState::Home);
        app.update();
        app
    }

    fn node(app: &mut App, name: &str, stands: Transform) -> Entity {
        app.world_mut()
            .spawn((Name::new(name.to_owned()), stands))
            .id()
    }

    #[test]
    fn every_level_of_a_pushed_part_turns_alike_and_its_frame_stands() {
        let mut app = home();
        let pieces = app.world().resource::<PlayPieces>();
        let seesaw = pieces.named("11-P4-1").unwrap();
        let rest = pieces.rest_pose(seesaw);
        let levels = ["near", "middle", "far"].map(|level| {
            node(
                &mut app,
                &format!("11-P4-1 | Seesaw | rocker | {level}"),
                rest,
            )
        });
        let foot = node(&mut app, "11-P4-1 | Seesaw | fixed foot | near", rest);
        app.update();
        app.world_mut()
            .resource_mut::<PlayPieces>()
            .shove(seesaw, 1.);
        for _ in 0..20 {
            app.world_mut()
                .resource_mut::<Time<Virtual>>()
                .advance_by(std::time::Duration::from_millis(10));
            app.world_mut().run_system_cached(move_the_pieces).unwrap();
        }
        app.world_mut().run_system_cached(turn_the_parts).unwrap();
        let turn = |entity| app.world().get::<Transform>(entity).unwrap().rotation;
        assert!(turn(levels[0]).angle_between(rest.rotation) > 0.05);
        assert_eq!(turn(levels[0]), turn(levels[1]));
        assert_eq!(turn(levels[0]), turn(levels[2]));
        assert_eq!(turn(foot), rest.rotation);
    }

    #[test]
    fn only_a_piece_that_has_arrived_at_its_place_has_boxes() {
        let mut app = home();
        assert!(app.world().resource::<PlayPieces>().boxes().is_empty());
        let pieces = app.world().resource::<PlayPieces>();
        let rest = pieces.rest_pose(pieces.named("10-P2-1").unwrap());
        let away = Transform::from_translation(rest.translation + Vec3::X);
        node(&mut app, "10-P2-1 | Orbit | near", away);
        app.update();
        assert!(app.world().resource::<PlayPieces>().boxes().is_empty());
        node(&mut app, "10-P2-1 | Orbit | middle", rest);
        app.update();
        assert!(!app.world().resource::<PlayPieces>().boxes().is_empty());
    }
}

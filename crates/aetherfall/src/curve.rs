//! Thin lines through the points of a chart, drawn from plain UI nodes: no shader and no picture.
//! Each stretch between two points is a node round their middle, turned to its slope. Nothing here
//! watches the points: whoever draws a chart draws it again when one has moved.

use bevy::{prelude::*, ui::LayoutConfig};

const LINE_PX: f32 = 1.5;
const DASH_PX: f32 = 4.0;
const DASH_GAP_PX: f32 = 3.0;

/// A straight piece of a line.
#[derive(Component)]
pub(crate) struct Stretch;

/// The line through `points`, in the coordinates of `parent`'s padding box.
pub(crate) fn spawn_curve(parent: &mut ChildSpawnerCommands, points: &[Vec2], ink: Color) {
    for ends in points.windows(2) {
        parent.spawn(stretch(ends[0], ends[1], ink));
    }
}

/// A level dashed line of `length_px` from `start`.
pub(crate) fn spawn_dashes(
    parent: &mut ChildSpawnerCommands,
    start: Vec2,
    length_px: f32,
    ink: Color,
) {
    for dash in dashes(length_px) {
        let from = start + Vec2::X * dash.start;
        let to = start + Vec2::X * dash.end;
        parent.spawn(stretch(from, to, ink));
    }
}

fn dashes(length_px: f32) -> impl Iterator<Item = std::ops::Range<f32>> {
    let pitch = DASH_PX + DASH_GAP_PX;
    let count = (length_px / pitch).ceil() as u32;
    (0..count).map(move |index| {
        let start = index as f32 * pitch;
        start..(start + DASH_PX).min(length_px)
    })
}

/// Turned about its middle, so the node stands level where its middle is.
fn stretch(from: Vec2, to: Vec2, ink: Color) -> impl Bundle {
    let run = to - from;
    let middle = from.midpoint(to);
    // Half a line longer at both ends: two stretches that meet at an angle leave no notch.
    let length = run.length() + LINE_PX;
    (
        Stretch,
        Node {
            position_type: PositionType::Absolute,
            left: px(middle.x - length / 2.),
            top: px(middle.y - LINE_PX / 2.),
            width: px(length),
            height: px(LINE_PX),
            ..default()
        },
        // Whole pixels would bend a flat slope into steps.
        LayoutConfig {
            use_rounding: false,
        },
        UiTransform::from_rotation(Rot2::radians(run.to_angle())),
        BackgroundColor(ink),
        Pickable::IGNORE,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(points: &[Vec2]) -> Vec<(Vec2, Vec2)> {
        let mut world = World::new();
        let chart = world.spawn(Node::default()).id();
        let mut commands = world.commands();
        commands
            .entity(chart)
            .with_children(|chart| spawn_curve(chart, points, Color::WHITE));
        world.flush();
        let mut stretches = world.query_filtered::<(&Node, &UiTransform), With<Stretch>>();
        stretches
            .iter(&world)
            .map(|(node, turn)| ends_of(node, turn))
            .collect()
    }

    /// The two points that a stretch joins, from what is drawn.
    fn ends_of(node: &Node, turn: &UiTransform) -> (Vec2, Vec2) {
        let of = |value: Val| match value {
            Val::Px(value) => value,
            other => panic!("{other:?}"),
        };
        let size = Vec2::new(of(node.width), of(node.height));
        let middle = Vec2::new(of(node.left), of(node.top)) + size / 2.;
        let half = turn.rotation * Vec2::X * (size.x - LINE_PX) / 2.;
        (middle - half, middle + half)
    }

    fn is_near(a: Vec2, b: Vec2) -> bool {
        a.distance(b) < 0.01
    }

    #[test]
    fn each_stretch_joins_two_neighbours() {
        let points = [
            Vec2::new(0., 40.),
            Vec2::new(16., 10.),
            Vec2::new(32., 10.),
            Vec2::new(48., 90.),
        ];
        let stretches = drawn(&points);
        assert_eq!(stretches.len(), 3);
        for (stretch, ends) in stretches.iter().zip(points.windows(2)) {
            assert!(is_near(stretch.0, ends[0]), "{stretch:?} {ends:?}");
            assert!(is_near(stretch.1, ends[1]), "{stretch:?} {ends:?}");
        }
    }

    #[test]
    fn one_point_draws_no_line() {
        assert_eq!(drawn(&[Vec2::ONE]), []);
        assert_eq!(drawn(&[]), []);
    }

    #[test]
    fn dashes_fill_their_length_and_do_not_pass_its_end() {
        let dashes: Vec<_> = dashes(16.).collect();
        assert_eq!(dashes, [0.0..4.0, 7.0..11.0, 14.0..16.0]);
    }
}

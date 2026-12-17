use bevy::prelude::*;

use super::UiTheme;

pub(crate) fn fitting_height(
    heights: impl IntoIterator<Item = f32>,
    gap: f32,
    available: f32,
) -> f32 {
    let mut height = 0.0;
    for child in heights {
        let next = if height == 0.0 {
            child
        } else {
            height + gap + child
        };
        if next > available {
            break;
        }
        height = next;
    }
    height
}

#[derive(Component)]
pub(crate) struct MoreBelow;

pub(crate) fn more_below(center_y: f32) -> impl Bundle {
    let stroke = |left, angle| {
        (
            Node {
                position_type: PositionType::Absolute,
                left: px(left),
                top: px(2),
                width: px(7),
                height: px(2),
                ..default()
            },
            UiTransform::from_rotation(Rot2::degrees(angle)),
            BackgroundColor(UiTheme::SECONDARY_TEXT),
            Pickable::IGNORE,
        )
    };
    (
        MoreBelow,
        Node {
            position_type: PositionType::Absolute,
            left: percent(50),
            margin: UiRect::left(px(-5)),
            top: px(center_y - 3.0),
            width: px(10),
            height: px(6),
            ..default()
        },
        Pickable::IGNORE,
        children![stroke(-1.0, 45.0), stroke(4.0, -45.0)],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_complete_children_and_internal_gaps_count() {
        for (room, expected) in [(9., 0.), (10., 10.), (31., 10.), (32., 32.), (50., 32.)] {
            assert_eq!(fitting_height([10., 20.], 2., room), expected);
        }
    }
}

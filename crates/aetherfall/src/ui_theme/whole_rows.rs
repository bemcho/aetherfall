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

/// Bevy may round the end of the scroll down by one physical pixel, so one pixel is still the end.
pub(crate) fn lies_below(view: &ComputedNode) -> bool {
    view.content_size().y - view.size().y - view.scroll_position.y > 1.0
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

    #[test]
    fn a_pixel_lost_to_rounding_is_still_the_end() {
        for (scrolled, expected) in [(0., true), (198., true), (199., false), (200., false)] {
            let view = ComputedNode {
                size: Vec2::new(50., 100.),
                content_size: Vec2::new(50., 300.),
                scroll_position: Vec2::new(0., scrolled),
                ..default()
            };
            assert_eq!(lies_below(&view), expected, "scrolled {scrolled}");
        }
    }
}

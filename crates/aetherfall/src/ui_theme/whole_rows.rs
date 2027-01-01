use bevy::{
    camera::visibility::VisibilitySystems,
    prelude::*,
    text::TextLayoutInfo,
    ui::{UiGlobalTransform, UiSystems},
};

use super::UiTheme;

/// Card buttons fade as a unit. Reading panes still cut every incomplete line.
#[derive(Component)]
pub(crate) struct FadeButtonLabels;

/// The first rows that fit whole into a room, and their height with the gaps between them.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) struct WholeRows {
    pub(crate) count: usize,
    pub(crate) height: f32,
}

pub(crate) fn whole_rows(
    heights: impl IntoIterator<Item = f32>,
    gap: f32,
    available: f32,
) -> WholeRows {
    let mut whole = WholeRows::default();
    for row in heights {
        let height = if whole.height == 0.0 {
            row
        } else {
            whole.height + gap + row
        };
        if height > available {
            break;
        }
        whole.count += 1;
        whole.height = height;
    }
    whole
}

pub(crate) fn fitting_height(
    heights: impl IntoIterator<Item = f32>,
    gap: f32,
    available: f32,
) -> f32 {
    whole_rows(heights, gap, available).height
}

/// Bevy may round the end of the scroll down by one physical pixel, so one pixel is still the end.
pub(crate) fn lies_below(view: &ComputedNode) -> bool {
    view.content_size().y - view.size().y - view.scroll_position.y > 1.0
}

#[derive(Component)]
pub(crate) struct MoreBelow;

pub(crate) fn sign_top(center_y: f32) -> Val {
    px(center_y - 3.0)
}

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
            top: sign_top(center_y),
            width: px(10),
            height: px(6),
            ..default()
        },
        Pickable::IGNORE,
        children![stroke(-1.0, 45.0), stroke(4.0, -45.0)],
    )
}

/// The list whose rows below a sign of [`more_below`] tells of.
#[derive(Component)]
pub(crate) struct SignOf(pub(crate) Entity);

/// Runs after layout and before visibility is propagated, so a sign is right in the same frame.
pub(crate) fn show_signs(
    views: Query<&ComputedNode>,
    mut signs: Query<(&SignOf, &mut Visibility)>,
) {
    for (sign, mut visibility) in &mut signs {
        let Ok(view) = views.get(sign.0) else {
            continue;
        };
        visibility.set_if_neq(if lies_below(view) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

pub(crate) const FADE_PX: f32 = 28.0;

#[derive(Component)]
pub(crate) struct BottomFade(Entity);

/// A sibling of the scrolling body, inside the same padded panel.
pub(crate) fn bottom_fade(viewport: Entity, inset: f32, bottom: f32) -> impl Bundle {
    let colour = UiTheme::PANEL_BG;
    let gradient: BackgroundGradient = LinearGradient::to_bottom(vec![
        ColorStop::auto(colour.with_alpha(0.)),
        ColorStop::auto(colour),
    ])
    .into();
    (
        BottomFade(viewport),
        Node {
            position_type: PositionType::Absolute,
            left: px(inset),
            right: px(inset),
            bottom: px(bottom),
            height: px(FADE_PX),
            ..default()
        },
        gradient,
        Pickable::IGNORE,
        children![more_below(FADE_PX / 2.)],
    )
}

pub(crate) fn add_bottom_fades(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (
            show_fade
                .after(UiSystems::Layout)
                .before(VisibilitySystems::VisibilityPropagate),
            cut_ink_at_fade
                .after(UiSystems::PostLayout)
                .after(show_fade),
        ),
    );
}

/// Shows the fade while anything lies below. Runs after layout and before visibility is
/// propagated, so it is right in the same frame.
fn show_fade(
    mut fades: Query<(&BottomFade, &ComputedNode, &mut Visibility)>,
    views: Query<&ComputedNode>,
) {
    for (fade, strip, mut visibility) in &mut fades {
        let Ok(view) = views.get(fade.0) else {
            continue;
        };
        let wanted = if lies_below(view) && view.size().y >= strip.size().y {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(wanted);
    }
}

/// Stops the ink at the last complete line above the fade, in each column. Runs after
/// `UiSystems::PostLayout`, where Bevy refreshes the inherited clips. The game propagates
/// visibility before that set, so this cannot also decide whether the fade shows.
fn cut_ink_at_fade(
    fades: Query<(
        &BottomFade,
        &UiGlobalTransform,
        &ComputedNode,
        &Visibility,
        Has<FadeButtonLabels>,
    )>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    buttons: Query<(), With<bevy::ui_widgets::Button>>,
    mut texts: Query<(
        &TextLayoutInfo,
        &UiGlobalTransform,
        &ComputedNode,
        &mut CalculatedClip,
    )>,
) {
    for (fade, centre, strip, visibility, fade_buttons) in &fades {
        if *visibility == Visibility::Hidden {
            continue;
        }
        let edge = centre.translation.y - strip.size().y / 2.;
        for child in children.iter_descendants(fade.0) {
            let Ok((layout, at, node, mut clip)) = texts.get_mut(child) else {
                continue;
            };
            if fade_buttons
                && parents
                    .iter_ancestors(child)
                    .any(|ancestor| buttons.contains(ancestor))
            {
                continue;
            }
            let mut rect = node.border_box();
            let top = at.translation.y + rect.min.y;
            if top >= edge {
                *clip = CalculatedClip::FullyClipped;
            } else if let Some(cut) = layout
                .run_geometry
                .iter()
                .find(|run| top + run.bounds.max.y > edge)
            {
                // Lines may overlap, so the last complete line ends below the top of the cut one.
                let last_complete_end = layout
                    .run_geometry
                    .iter()
                    .filter(|run| run.bounds.center().y < cut.bounds.min.y)
                    .map(|run| run.bounds.max.y)
                    .reduce(f32::max);
                *clip = match last_complete_end {
                    Some(end) => {
                        rect.max.y = rect.min.y + end;
                        clip.with_rect(rect, at)
                    }
                    None => CalculatedClip::FullyClipped,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_complete_children_and_internal_gaps_count() {
        for (room, count, height) in [
            (9., 0, 0.),
            (10., 1, 10.),
            (31., 1, 10.),
            (32., 2, 32.),
            (50., 2, 32.),
        ] {
            let whole = whole_rows([10., 20.], 2., room);
            assert_eq!(whole, WholeRows { count, height });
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

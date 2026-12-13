use std::ops::Deref;

use bevy::ecs::entity_disabling::Disabled;
use bevy::ecs::system::SystemParam;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;
use bevy::text::{FontSource, LineHeight};
use bevy::ui::{InteractionDisabled, UiSystems};
use gt_settings::{
    Dialog, DialogDefaults, DialogRowNode, DialogStyle, Hoverable, PendingDisplay, ScreenStyle,
    SettingsOpen,
};

use super::{ACTION_TEXT_PX, ButtonLook, ButtonState, dialogs, modal_scrim};

pub(super) fn add(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (
            paint_dialog_rows,
            paint_settings.run_if(resource_exists::<SettingsOpen>),
            layout_settings.run_if(resource_exists::<SettingsOpen>),
        )
            .chain()
            .after(UiSystems::Prepare)
            .before(UiSystems::Content),
    );
}

// Let gt_settings paint the selection first. When a row loses selection,
// its renderer restores the idle components, or clears the face if the row
// has been selected since it spawned. Only the latter needs a fresh surface.
type IdleFaces<'w, 's> =
    Query<'w, 's, &'static mut Node, (With<BackgroundColor>, Without<BackgroundGradient>)>;

fn paint_dialog_rows(
    defaults: Res<DialogDefaults>,
    dialogs: Query<(&Dialog, &DialogStyle), Allow<Disabled>>,
    rows: Query<(Entity, &DialogRowNode, &Children, Has<InteractionDisabled>)>,
    mut faces: IdleFaces,
    mut transforms: Query<(&mut UiTransform, Has<Outline>)>,
    mut commands: Commands,
) {
    for (hit, row, children, interaction_disabled) in &rows {
        let Ok((dialog, style)) = dialogs.get(row.dialog) else {
            continue;
        };
        if style.selection.is_none()
            || style.selection != defaults.0.selection
            || style.row_background != Color::NONE
        {
            continue;
        }
        let (Some(data), Some(&face)) = (dialog.rows.get(row.row), children.first()) else {
            continue;
        };
        let state = if data.enabled {
            ButtonState::Rest
        } else {
            // A disabled row can own the cursor. Keep its face flat even if
            // the template gave that cursor focus or sampled a lift this frame.
            if !interaction_disabled {
                commands.entity(hit).insert(InteractionDisabled);
            }
            if let Ok((mut transform, outlined)) = transforms.get_mut(face) {
                if transform.translation.y != Val::ZERO {
                    transform.translation.y = Val::ZERO;
                }
                if outlined {
                    commands.entity(face).remove::<Outline>();
                }
            }
            ButtonState::Disabled
        };
        if let Ok(mut node) = faces.get_mut(face) {
            commands
                .entity(face)
                .insert(ButtonLook::Slate.components(state, &mut node));
        }
    }
}

type SettingsRoots<'w, 's> = Query<
    'w,
    's,
    Option<&'static BackgroundColor>,
    (
        With<TabIndex>,
        With<GlobalZIndex>,
        Without<ChildOf>,
        Without<Dialog>,
    ),
>;

type DialogScrims<'w, 's> =
    Query<'w, 's, &'static DialogStyle, (With<Dialog>, With<GlobalZIndex>, Allow<Disabled>)>;

fn settings_root<'a>(
    hoverables: &Query<(Entity, &Hoverable)>,
    roots: &'a SettingsRoots,
) -> Option<(Entity, Option<&'a BackgroundColor>)> {
    hoverables
        .iter()
        .find_map(|(_, item)| roots.get(item.owner).ok().map(|fill| (item.owner, fill)))
}

fn paint_settings(
    hoverables: Query<(Entity, &Hoverable)>,
    roots: SettingsRoots,
    dialogs: DialogScrims,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    mut faces: IdleFaces,
    mut commands: Commands,
) {
    // The pinned template exposes tabs and row sub-controls through Hoverable.
    // Its Settings root, value/binding row marker and visual face are private.
    let Some((root, background)) = settings_root(&hoverables, &roots) else {
        return;
    };
    // The pause dialog's panel is hidden under Settings and its scrim stays.
    let scrim = if dialogs.iter().any(|style| style.backdrop.alpha() > 0.0) {
        Color::NONE
    } else {
        modal_scrim()
    };
    if background.map(|fill| fill.0) != Some(scrim) {
        commands.entity(root).insert(BackgroundColor(scrim));
    }

    for (control, _) in hoverables.iter().filter(|(_, item)| item.owner == root) {
        let Ok(group) = parents.get(control).map(ChildOf::parent) else {
            continue;
        };
        let Ok(row) = parents.get(group).map(ChildOf::parent) else {
            continue;
        };
        // Step and Reset are inside a row's trailing group. The row face is
        // its first child, absolutely positioned behind the label and group.
        if let Ok(parts) = children.get(row)
            && let Some(&face) = parts.first()
            && let Ok(mut node) = faces.get_mut(face)
            && node.position_type == PositionType::Absolute
            && let Ok(controls) = children.get(group)
            && controls.iter().find(|&child| hoverables.contains(child)) == Some(control)
        {
            commands
                .entity(face)
                .insert(ButtonLook::Slate.components(ButtonState::Rest, &mut node));
        }
    }
}

#[derive(SystemParam)]
struct SettingsLayout<'w, 's> {
    children: Query<'w, 's, &'static Children>,
    nodes: Query<'w, 's, &'static mut Node>,
    fonts: Query<'w, 's, (Option<&'static Text>, &'static mut TextFont)>,
    heights: Query<'w, 's, &'static LineHeight>,
}

fn layout_settings(
    hoverables: Query<(Entity, &Hoverable)>,
    roots: SettingsRoots,
    style: Res<ScreenStyle>,
    pending: Option<Res<PendingDisplay>>,
    SettingsLayout {
        children,
        mut nodes,
        mut fonts,
        heights,
    }: SettingsLayout,
    mut confirming_panel: Local<Option<Entity>>,
    mut commands: Commands,
) {
    let Some((root, _)) = settings_root(&hoverables, &roots) else {
        return;
    };
    let Ok(&[panel]) = children.get(root).map(Deref::deref) else {
        return;
    };
    let Ok(&[body, note]) = children.get(panel).map(Deref::deref) else {
        return;
    };

    let action_names = [
        &style.texts.apply,
        &style.texts.back,
        &style.texts.keep,
        &style.texts.revert,
    ];
    for label in children.iter_descendants(body) {
        if let Ok((Some(text), mut font)) = fonts.get_mut(label)
            && matches!(&font.font, FontSource::Handle(handle) if Some(handle) == style.button_font.as_ref())
            && action_names.contains(&&text.0)
            && font.font_size != FontSize::Px(ACTION_TEXT_PX)
        {
            font.font_size = FontSize::Px(ACTION_TEXT_PX);
        }
    }

    // At this pin the confirmation is a replacement Settings page: an inert
    // strip of tabs, Keep and Revert in the body, and a sibling countdown.
    // Use the template's live nodes so its focus, countdown and clicks stay owned
    // by Settings. On dismissal the template draws the normal body again.
    if pending.is_some()
        && let Ok(&[tabs, _, _]) = children.get(body).map(Deref::deref)
        && let Ok([mut panel_node, mut body_node, mut tabs_node]) =
            nodes.get_many_mut([panel, body, tabs])
    {
        let mut layout = panel_node.clone();
        dialogs::apply_panel_size(&mut layout);
        layout.flex_direction = FlexDirection::ColumnReverse;
        layout.row_gap = px(dialogs::ACTIONS_TOP_PX);
        panel_node.set_if_neq(layout);

        let mut layout = dialogs::action_group();
        layout.min_height = body_node.min_height;
        body_node.set_if_neq(layout);
        if tabs_node.display != Display::None {
            tabs_node.display = Display::None;
        }

        if heights.get(note).ok() != Some(&dialogs::BODY_LINE_HEIGHT) {
            commands.entity(note).insert(dialogs::BODY_LINE_HEIGHT);
        }
        for label in std::iter::once(note).chain(children.iter_descendants(note)) {
            if let Ok((_, mut font)) = fonts.get_mut(label)
                && font.font_size != FontSize::Px(dialogs::BODY_PX)
            {
                font.font_size = FontSize::Px(dialogs::BODY_PX);
            }
        }
        *confirming_panel = Some(panel);
    } else if confirming_panel.take() == Some(panel)
        && let Ok([mut panel_node, mut body_node]) = nodes.get_many_mut([panel, body])
    {
        panel_node.width = px(style.panel_width);
        panel_node.max_width = Val::Auto;
        panel_node.min_width = Val::Auto;
        panel_node.padding = UiRect::all(px(style.font_size));
        panel_node.flex_direction = FlexDirection::Column;
        panel_node.row_gap = px(style.font_size);
        *body_node = Node {
            flex_direction: FlexDirection::Column,
            min_height: body_node.min_height,
            row_gap: px(style.row_gap),
            ..default()
        };
        if let Ok((_, mut font)) = fonts.get_mut(note) {
            font.font_size = FontSize::Px(style.font_size);
        }
        commands.entity(note).insert(LineHeight::default());
    }

    // The template caps scrolling pages at the window height. Leave a small
    // margin for the panel border while the list still takes the spare space.
    if pending.is_none()
        && let Ok(mut panel_node) = nodes.get_mut(panel)
        && panel_node.max_height == percent(100)
    {
        panel_node.max_height = percent(98);
    }
}

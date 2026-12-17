use std::ops::Deref;

use bevy::ecs::entity_disabling::Disabled;
use bevy::ecs::system::SystemParam;
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;
use bevy::text::{FontSource, LineHeight};
use bevy::ui::{InteractionDisabled, UiSystems};
use bevy::window::PrimaryWindow;
use gt_settings::{
    Dialog, DialogDefaults, DialogRowNode, DialogStyle, Hoverable, PendingDisplay, ScreenStyle,
    SettingsOpen, SettingsSystems,
};

use super::{
    ACTION_TEXT_PX, ButtonLook, ButtonState, DIALOG_INSET_PX, ROW_GAP_PX, SECTION_GAP_PX,
    SETTINGS_FONT_PX, dialogs, modal_scrim,
};

const LIST_CLEARANCE_PX: f32 = super::LIFT_PX + super::FOCUS_RING_PX + super::FOCUS_RING_OFFSET_PX;
// Leave the sixth binding partly hidden above the footer gap.
const PAGE_HEIGHT: Val = Val::Px(496.0);
const PAGE_MAX_HEIGHT: Val = Val::Percent(98.0);
const MIN_WINDOW_HEIGHT_FOR_FIXED_PAGE_PX: f32 = 390.0;
const ROOMY_MIN_HEIGHT_PX: f32 = 480.0;

#[derive(Resource, Clone, Copy, PartialEq)]
struct Spacing {
    height: Val,
    inset: f32,
    gap: f32,
}

const ROOMY: Spacing = Spacing {
    height: PAGE_HEIGHT,
    inset: DIALOG_INSET_PX,
    gap: SECTION_GAP_PX,
};
const COMPACT: Spacing = Spacing {
    height: PAGE_HEIGHT,
    inset: SETTINGS_FONT_PX,
    gap: ROW_GAP_PX,
};

pub(super) fn add(app: &mut App) {
    app.insert_resource(COMPACT);
    app.add_systems(PreUpdate, settings_spacing.after(SettingsSystems::Apply));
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

fn settings_spacing(
    windows: Query<&Window, With<PrimaryWindow>>,
    scale: Option<Res<UiScale>>,
    mut style: ResMut<ScreenStyle>,
    mut spacing: ResMut<Spacing>,
) {
    let Ok(window) = windows.single() else { return };
    let height = window.height() / scale.map_or(1.0, |scale| scale.0);
    spacing.set_if_neq(if height >= ROOMY_MIN_HEIGHT_PX {
        ROOMY
    } else if height >= MIN_WINDOW_HEIGHT_FOR_FIXED_PAGE_PX {
        COMPACT
    } else {
        Spacing {
            height: Val::Auto,
            ..COMPACT
        }
    });
    if style.row_gap != spacing.gap {
        style.row_gap = spacing.gap;
    }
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
    spacing: Res<'w, Spacing>,
    style: Res<'w, ScreenStyle>,
    commands: Commands<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    nodes: Query<'w, 's, &'static mut Node>,
    fonts: Query<'w, 's, (Option<&'static Text>, &'static mut TextFont)>,
    transforms: Query<'w, 's, &'static UiTransform>,
    heights: Query<'w, 's, &'static LineHeight>,
}

fn layout_settings(
    hoverables: Query<(Entity, &Hoverable)>,
    roots: SettingsRoots,
    pending: Option<Res<PendingDisplay>>,
    mut layout: SettingsLayout,
    mut confirming_panel: Local<Option<Entity>>,
) {
    let Some((root, _)) = settings_root(&hoverables, &roots) else {
        return;
    };
    let Ok(&[panel]) = layout.children.get(root).map(Deref::deref) else {
        return;
    };
    let Ok(&[body, note]) = layout.children.get(panel).map(Deref::deref) else {
        return;
    };
    let Ok(&[tabs, ..]) = layout.children.get(body).map(Deref::deref) else {
        return;
    };
    layout.button_text(body, tabs);
    if pending.is_some() {
        layout.confirmation(panel, body, tabs, note);
        *confirming_panel = Some(panel);
        return;
    }
    if confirming_panel.take() == Some(panel) {
        layout.restore_page(panel, body, note);
    }
    layout.page_spacing(panel, body);
    layout.control_spacing(body);
}

impl SettingsLayout<'_, '_> {
    fn button_text(&mut self, body: Entity, tabs: Entity) {
        let Some(button) = &self.style.button_font else {
            return;
        };
        let button = FontSource::Handle(button.clone());
        let size = FontSize::Px(ACTION_TEXT_PX);
        for label in self.children.iter_descendants(tabs) {
            if let Ok((_, mut font)) = self.fonts.get_mut(label)
                && (font.font_size != size || font.font != button)
            {
                font.font = button.clone();
                font.font_size = size;
            }
        }
        let text = &self.style.texts;
        let actions = [
            &text.reset,
            &text.apply,
            &text.back,
            &text.keep,
            &text.revert,
        ];
        for label in self.children.iter_descendants(body) {
            if let Ok((Some(text), mut font)) = self.fonts.get_mut(label)
                && font.font == button
                && actions.contains(&&text.0)
                && font.font_size != size
            {
                font.font_size = size;
            }
        }
    }

    fn page_spacing(&mut self, panel: Entity, body: Entity) {
        let Ok([mut frame, mut column]) = self.nodes.get_many_mut([panel, body]) else {
            return;
        };
        let padding = UiRect::all(px(self.spacing.inset));
        if frame.padding != padding {
            frame.padding = padding;
        }
        if frame.row_gap != px(SETTINGS_FONT_PX) {
            frame.row_gap = px(SETTINGS_FONT_PX);
        }
        if column.row_gap != px(self.spacing.gap) {
            column.row_gap = px(self.spacing.gap);
        }
        if column.flex_grow != 1.0 {
            column.flex_grow = 1.0;
        }
        // The template gives only scrolling bodies a zero minimum height.
        let max_height = if self.spacing.height == Val::Auto && column.min_height != px(0) {
            Val::Auto
        } else {
            PAGE_MAX_HEIGHT
        };
        if frame.height != self.spacing.height || frame.max_height != max_height {
            frame.height = self.spacing.height;
            frame.max_height = max_height;
        }

        self.anchor_actions(body);
    }

    fn anchor_actions(&mut self, body: Entity) {
        let Ok(parts) = self.children.get(body).map(Deref::deref) else {
            return;
        };
        // Scrolling pages wrap Apply and Back together. Other pages place them inline.
        if let &[_, viewport, footer] = parts {
            if let Ok(&[list]) = self.children.get(viewport).map(Deref::deref)
                && let Ok([mut view, mut list, mut actions]) =
                    self.nodes.get_many_mut([viewport, list, footer])
                && actions.margin.top != Val::Auto
            {
                // Keep the first row in place and stop the clip one gap above Apply.
                view.margin = UiRect::top(px(-LIST_CLEARANCE_PX));
                view.flex_grow = 1.0;
                list.padding = UiRect::vertical(px(LIST_CLEARANCE_PX));
                actions.padding = UiRect::ZERO;
                actions.margin.top = Val::Auto;
            }
        } else if let &[.., apply, _] = parts
            && let Ok(mut action) = self.nodes.get_mut(apply)
            && action.margin.top != Val::Auto
        {
            action.margin.top = Val::Auto;
        }
    }

    fn control_spacing(&mut self, body: Entity) {
        let gap = px(self.style.row_gap);
        for row in self.children.iter_descendants(body) {
            let Ok(&[_, label, group]) = self.children.get(row).map(Deref::deref) else {
                continue;
            };
            let Ok([mut line, mut right]) = self.nodes.get_many_mut([row, group]) else {
                continue;
            };
            if line.justify_content != JustifyContent::SpaceBetween {
                continue;
            }
            if line.align_items != AlignItems::Center {
                line.align_items = AlignItems::Center;
            }
            if right.align_items != AlignItems::Center || right.column_gap != gap {
                right.align_items = AlignItems::Center;
                right.column_gap = gap;
            }

            // The template lifts the row ink on focus. Let button faces follow it
            // while keeping their hit areas fixed and their own press motion intact.
            let (Ok(ink), Ok(controls)) = (self.transforms.get(label), self.children.get(group))
            else {
                continue;
            };
            for &control in controls {
                if let Ok(&[face]) = self.children.get(control).map(Deref::deref)
                    && let Ok(mut node) = self.nodes.get_mut(face)
                    && node.top != ink.translation.y
                {
                    node.top = ink.translation.y;
                }
            }
        }
    }

    // Keep the template's live nodes so Settings still owns focus, clicks and countdown.
    fn confirmation(&mut self, panel: Entity, body: Entity, tabs: Entity, note: Entity) {
        let Ok([mut panel_node, mut body_node, mut tabs_node]) =
            self.nodes.get_many_mut([panel, body, tabs])
        else {
            return;
        };
        let mut layout = panel_node.clone();
        dialogs::apply_panel_size(&mut layout);
        layout.height = Val::Auto;
        layout.max_height = Val::Auto;
        layout.flex_direction = FlexDirection::ColumnReverse;
        layout.row_gap = px(dialogs::ACTIONS_TOP_PX);
        panel_node.set_if_neq(layout);
        let mut layout = dialogs::action_group();
        layout.min_height = body_node.min_height;
        body_node.set_if_neq(layout);
        if tabs_node.display != Display::None {
            tabs_node.display = Display::None;
        }
        if self.heights.get(note).ok() != Some(&dialogs::BODY_LINE_HEIGHT) {
            self.commands.entity(note).insert(dialogs::BODY_LINE_HEIGHT);
        }
        for label in std::iter::once(note).chain(self.children.iter_descendants(note)) {
            if let Ok((_, mut font)) = self.fonts.get_mut(label)
                && font.font_size != FontSize::Px(dialogs::BODY_PX)
            {
                font.font_size = FontSize::Px(dialogs::BODY_PX);
            }
        }
    }

    fn restore_page(&mut self, panel: Entity, body: Entity, note: Entity) {
        let Ok([mut panel_node, mut body_node]) = self.nodes.get_many_mut([panel, body]) else {
            return;
        };
        panel_node.width = px(self.style.panel_width);
        panel_node.max_width = Val::Auto;
        panel_node.min_width = Val::Auto;
        panel_node.flex_direction = FlexDirection::Column;
        *body_node = Node {
            flex_direction: FlexDirection::Column,
            min_height: body_node.min_height,
            ..default()
        };
        if let Ok((_, mut font)) = self.fonts.get_mut(note) {
            font.font_size = FontSize::Px(self.style.font_size);
        }
        self.commands.entity(note).insert(LineHeight::default());
    }
}

use std::ops::Deref;

use bevy::camera::visibility::VisibilitySystems;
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
    ACTION_HEIGHT_PX, ACTION_TEXT_PX, ButtonLook, ButtonState, DIALOG_INSET_PX, ROW_GAP_PX,
    SECTION_GAP_PX, SETTINGS_FONT_PX, dialogs, modal_scrim, whole_rows,
};

const LIST_CLEARANCE_PX: f32 = super::LIFT_PX + super::FOCUS_RING_PX + super::FOCUS_RING_OFFSET_PX;
// The full Controls page has 28 bindings, the heading On foot and Reset all, each 36 px high.
const CONTROLS_HEIGHT_PX: f32 = 2. * (DIALOG_INSET_PX + super::SURFACE_BORDER_PX)
    + TABS_PX
    + 30. * BINDING_PX
    + 31. * SECTION_GAP_PX
    + ACTION_HEIGHT_PX
    + BUTTONS_PX;
const VALUE_PX: f32 = 38.0;
const BINDING_PX: f32 = 36.0;
const BUTTONS_PX: f32 = 2.0 * ACTION_HEIGHT_PX + dialogs::ACTION_GAP_PX;
const TABS_PX: f32 = 32.0;

#[derive(Resource, Clone, Copy, PartialEq)]
struct Spacing {
    scale: f32,
    window: f32,
    inset: f32,
    gap: f32,
}

impl Spacing {
    fn new(window: f32, scale: f32) -> Self {
        let (inset, gap) = if window >= 480.0 {
            (DIALOG_INSET_PX, SECTION_GAP_PX)
        } else {
            (SETTINGS_FONT_PX, ROW_GAP_PX)
        };
        Self {
            scale,
            window,
            inset,
            gap,
        }
    }

    fn list_room(self, note: f32) -> f32 {
        let frame = 2.0 * (DIALOG_INSET_PX + super::SURFACE_BORDER_PX);
        self.window * 0.98 - frame - TABS_PX - 2.0 * self.gap - BUTTONS_PX - note
    }

    fn action_gap(self, room: f32, row: f32, count: usize) -> f32 {
        let minimum = count as f32 * (row + self.gap) - self.gap;
        (room - minimum).clamp(ACTION_HEIGHT_PX / 2., ACTION_HEIGHT_PX)
    }
}

pub(super) fn add(app: &mut App) {
    app.insert_resource(Spacing::new(400.0, 1.));
    app.add_systems(
        PostUpdate,
        show_more_below
            .after(UiSystems::Layout)
            .before(VisibilitySystems::VisibilityPropagate),
    );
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
            .before(UiSystems::Propagate)
            .before(UiSystems::Stack),
    );
}

fn settings_spacing(
    windows: Query<&Window, With<PrimaryWindow>>,
    scale: Option<Res<UiScale>>,
    mut style: ResMut<ScreenStyle>,
    mut spacing: ResMut<Spacing>,
) {
    let Ok(window) = windows.single() else { return };
    let scale = scale.map_or(1.0, |scale| scale.0);
    spacing.set_if_neq(Spacing::new(
        window.height() / scale,
        window.scale_factor() * scale,
    ));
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
    heights: Query<'w, 's, &'static mut LineHeight>,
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
    // gt_settings adds its tooltip box to the root, after the panel.
    let [panel, ..] = *layout.parts(root) else {
        return;
    };
    let [body, note] = *layout.parts(panel) else {
        return;
    };
    let [tabs, ..] = *layout.parts(body) else {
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
    layout.page_spacing(panel, body, note);
    layout.control_spacing(body);
}

impl SettingsLayout<'_, '_> {
    fn parts(&self, id: Entity) -> &[Entity] {
        self.children.get(id).map_or(&[], Deref::deref)
    }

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

    fn page_spacing(&mut self, panel: Entity, body: Entity, note: Entity) {
        let Ok([mut frame, mut column]) = self.nodes.get_many_mut([panel, body]) else {
            return;
        };
        let spacing = *self.spacing;
        let message = matches!(self.fonts.get(note), Ok((Some(text), _)) if !text.0.is_empty());
        let mut layout = frame.clone();
        layout.padding = UiRect::axes(px(spacing.inset), px(DIALOG_INSET_PX));
        layout.row_gap = px(0);
        layout.align_self = AlignSelf::FlexStart;
        layout.top = px(((spacing.window - CONTROLS_HEIGHT_PX) / 2.0).max(spacing.window * 0.01));
        layout.max_height = percent(98);
        frame.set_if_neq(layout);
        if column.row_gap != px(spacing.gap) {
            column.row_gap = px(spacing.gap);
        }
        let note_space = if message {
            SETTINGS_FONT_PX + (1.2 * SETTINGS_FONT_PX).ceil()
        } else {
            0.
        };
        let room = spacing.list_room(note_space);
        let gap = if let [_, viewport, footer] = *self.parts(body) {
            self.fit_rows(viewport, footer, room, note_space)
        } else {
            self.fixed_rows(body, room, note_space)
        };
        // The template owns the note as a sibling of the entire body.
        if let Ok(mut line) = self.nodes.get_mut(note) {
            let mut layout = line.clone();
            layout.position_type = PositionType::Absolute;
            layout.left = px(spacing.inset);
            layout.right = px(spacing.inset);
            layout.bottom = px(DIALOG_INSET_PX + BUTTONS_PX + gap);
            line.set_if_neq(layout);
        }
    }

    fn fixed_rows(&mut self, body: Entity, room: f32, note: f32) -> f32 {
        let Ok(parts) = self.children.get(body) else {
            return ACTION_HEIGHT_PX;
        };
        let [_, rows @ .., apply, back] = &parts[..] else {
            return ACTION_HEIGHT_PX;
        };
        let gap = self.spacing.gap;
        let needed = rows.len() as f32 * (VALUE_PX + gap) - gap;
        // Audio has five fixed rows. At 720×400, five 26 px controls and
        // four 5 px gaps leave exactly 44 px before Apply. Keep the text,
        // arrow targets, panel insets and both action buttons at full size.
        let compact_height = VALUE_PX - 8.;
        let compact = rows.len() as f32 * (compact_height + gap) - gap;
        let tight = rows.len() > 4 && compact + ACTION_HEIGHT_PX > room;
        let (padding, height) = if tight {
            (UiRect::axes(px(14), px(0)), VALUE_PX - 12.)
        } else if needed + ACTION_HEIGHT_PX > room {
            (
                UiRect {
                    top: px(2),
                    bottom: px(2),
                    ..super::SETTINGS_ROW_PADDING
                },
                compact_height,
            )
        } else {
            (super::SETTINGS_ROW_PADDING, VALUE_PX)
        };
        let saved = if tight { gap - 5. } else { 0. };
        let extra = saved * rows.len().saturating_sub(1) as f32;
        let actions = self.spacing.action_gap(room + extra, height, rows.len());
        for (index, &row) in rows.iter().enumerate() {
            if let Ok(mut node) = self.nodes.get_mut(row) {
                let top = if index == 0 { px(0) } else { px(-saved) };
                if node.padding != padding || node.margin.top != top {
                    node.padding = padding;
                    node.margin.top = top;
                }
            }
        }
        for (&button, space) in [(apply, actions + note), (back, dialogs::ACTION_GAP_PX)] {
            if let Ok(mut node) = self.nodes.get_mut(button)
                && node.margin.top != px(space - gap)
            {
                node.margin.top = px(space - gap);
            }
        }
        actions
    }

    fn fit_rows(&mut self, viewport: Entity, footer: Entity, room: f32, note: f32) -> f32 {
        let gap = self.spacing.gap;
        let [list] = *self.parts(viewport) else {
            return ACTION_HEIGHT_PX;
        };
        let Ok(rows) = self.children.get(list) else {
            return ACTION_HEIGHT_PX;
        };
        let Some(&first) = rows.first() else {
            return ACTION_HEIGHT_PX;
        };
        let [_, _, group] = *self.parts(first) else {
            return ACTION_HEIGHT_PX;
        };
        let height = if self.parts(group).len() == 2 {
            BINDING_PX
        } else {
            VALUE_PX
        };
        for &row in rows {
            if let Ok(mut node) = self.nodes.get_mut(row)
                && (node.height != px(height) || node.min_height != px(height))
            {
                node.height = px(height);
                node.min_height = px(height);
            }
        }
        let actions = self.spacing.action_gap(room, height, rows.len().min(3));
        let fitted = whole_rows::fitting_height(
            std::iter::repeat_n(height, rows.len()),
            gap,
            room - actions,
        );
        let Ok([mut view, mut column, mut bar]) = self.nodes.get_many_mut([viewport, list, footer])
        else {
            return ACTION_HEIGHT_PX;
        };
        if view.height == Val::Auto {
            self.commands.entity(footer).with_child((
                whole_rows::more_below(-actions / 2.),
                SettingsSign(viewport),
            ));
        }
        let pad = LIST_CLEARANCE_PX;
        let size = px(fitted.max(height) + 2.0 * pad);
        if view.height != size {
            view.height = size;
            view.flex_shrink = 0.0;
            view.margin = UiRect::vertical(px(-pad));
            column.padding = UiRect::vertical(px(pad));
            bar.padding = UiRect::ZERO;
        }
        let mut layout = bar.clone();
        layout.margin.top = px(actions + note - gap);
        layout.row_gap = px(dialogs::ACTION_GAP_PX);
        bar.set_if_neq(layout);
        if let Ok(children) = self.children.get(footer)
            && let [_, _, sign] = &children[..]
            && let Ok(mut node) = self.nodes.get_mut(*sign)
            && node.top != whole_rows::sign_top(-actions / 2.)
        {
            node.top = whole_rows::sign_top(-actions / 2.);
        }
        actions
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
            if let &[_, reset] = &controls[..]
                && let Ok(mut hit) = self.nodes.get_mut(reset)
                && hit.height != px(26)
            {
                hit.height = px(26);
            }
            for &control in controls {
                if let Ok(&[face]) = self.children.get(control).map(Deref::deref)
                    && let Ok(mut node) = self.nodes.get_mut(face)
                {
                    if node.top != ink.translation.y {
                        node.top = ink.translation.y;
                    }
                    if controls.len() == 2 && node.align_items != AlignItems::Center {
                        node.align_items = AlignItems::Center;
                    }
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
        layout.padding.top =
            px(super::FirstLine::Countdown.scaled_top(dialogs::PANEL_INSET_PX, self.spacing.scale));
        layout.align_self = AlignSelf::Auto;
        layout.top = Val::Auto;
        layout.height = Val::Auto;
        layout.max_height = Val::Auto;
        layout.flex_direction = FlexDirection::ColumnReverse;
        layout.row_gap = px(ACTION_HEIGHT_PX);
        panel_node.set_if_neq(layout);
        let mut layout = dialogs::action_group();
        layout.min_height = body_node.min_height;
        body_node.set_if_neq(layout);
        if tabs_node.display != Display::None {
            tabs_node.display = Display::None;
        }
        if let Ok(mut line) = self.nodes.get_mut(note)
            && line.position_type == PositionType::Absolute
        {
            line.position_type = PositionType::Relative;
            line.left = Val::Auto;
            line.right = Val::Auto;
            line.bottom = Val::Auto;
        }
        self.style_note(note, dialogs::BODY_PX, dialogs::BODY_LINE_HEIGHT);
    }

    fn style_note(&mut self, note: Entity, size: f32, height: LineHeight) {
        // draw_note replaces the spans in Update whenever the displayed second changes.
        for part in std::iter::once(note).chain(self.children.iter_descendants(note)) {
            if let Ok((_, mut font)) = self.fonts.get_mut(part)
                && font.font_size != FontSize::Px(size)
            {
                font.font_size = FontSize::Px(size);
            }
            if let Ok(mut line) = self.heights.get_mut(part) {
                line.set_if_neq(height);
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
        self.style_note(note, self.style.font_size, LineHeight::default());
    }
}

#[derive(Component)]
struct SettingsSign(Entity);

fn show_more_below(
    views: Query<&ComputedNode>,
    mut signs: Query<(&SettingsSign, &mut Visibility)>,
) {
    for (sign, mut visibility) in &mut signs {
        let Ok(view) = views.get(sign.0) else {
            continue;
        };
        visibility.set_if_neq(if whole_rows::lies_below(view) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

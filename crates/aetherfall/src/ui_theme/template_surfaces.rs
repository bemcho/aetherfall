use std::ops::Deref;

use bevy::ecs::entity_disabling::Disabled;
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::MouseScrollPixelsPerLine;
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
pub(super) const CONTROLS_HEIGHT_PX: f32 = 1250.0;
pub(super) const DENSE_CONTROLS_HEIGHT_PX: f32 = 1050.0;
const DENSE_BINDING_PX: f32 = 32.0;
const DENSE_GAP_PX: f32 = 6.0;
const VALUE_PX: f32 = 38.0;
const BINDING_PX: f32 = 36.0;
const TABS_PX: f32 = 32.0;

#[derive(Resource, Clone, Copy, PartialEq)]
struct Spacing {
    window: f32,
    inset: f32,
    gap: f32,
}

impl Spacing {
    fn new(window: f32) -> Self {
        let (inset, gap) = if window >= 480.0 {
            (DIALOG_INSET_PX, SECTION_GAP_PX)
        } else {
            (SETTINGS_FONT_PX, ROW_GAP_PX)
        };
        Self { window, inset, gap }
    }

    fn controls_height(self) -> f32 {
        if (DENSE_CONTROLS_HEIGHT_PX..CONTROLS_HEIGHT_PX).contains(&(self.window * 0.98)) {
            DENSE_CONTROLS_HEIGHT_PX
        } else {
            CONTROLS_HEIGHT_PX
        }
    }

    fn bindings(self) -> (f32, f32) {
        if self.controls_height() == DENSE_CONTROLS_HEIGHT_PX {
            (DENSE_BINDING_PX, DENSE_GAP_PX)
        } else {
            (BINDING_PX, self.gap)
        }
    }

    fn list_room(self) -> f32 {
        let frame = 2.0 * (self.inset + super::SURFACE_BORDER_PX);
        let fixed = TABS_PX + 2.0 * ACTION_HEIGHT_PX + SETTINGS_FONT_PX + 5.0 * self.gap;
        self.window * 0.98 - frame - fixed
    }
}

pub(super) fn add(app: &mut App) {
    app.insert_resource(Spacing::new(400.0))
        .init_resource::<Snap>()
        .add_systems(Last, snap_reveal.run_if(resource_exists::<SettingsOpen>));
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
            .before(UiSystems::Propagate),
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
    spacing.set_if_neq(Spacing::new(height));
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
    scrolls: Query<'w, 's, &'static mut ScrollPosition>,
    outlines: Query<'w, 's, (), With<Outline>>,
    signs: Query<'w, 's, (), With<whole_rows::MoreBelow>>,
    snap: ResMut<'w, Snap>,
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
    layout.page_spacing(panel, body, note);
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

    fn page_spacing(&mut self, panel: Entity, body: Entity, note: Entity) {
        let Ok([mut frame, mut column]) = self.nodes.get_many_mut([panel, body]) else {
            return;
        };
        let spacing = *self.spacing;
        let mut room = spacing.list_room();
        let mut note_gap = SETTINGS_FONT_PX;
        if let Ok((Some(text), _)) = self.fonts.get(note)
            && !text.0.is_empty()
        {
            room -= SETTINGS_FONT_PX * 1.2;
        } else if room < VALUE_PX {
            note_gap = 0.0;
            room += SETTINGS_FONT_PX;
        }
        let mut layout = frame.clone();
        layout.padding = UiRect::all(px(spacing.inset));
        layout.row_gap = px(note_gap);
        layout.align_self = AlignSelf::FlexStart;
        layout.top =
            px(((spacing.window - spacing.controls_height()) / 2.0).max(spacing.window * 0.01));
        layout.max_height = percent(98);
        frame.set_if_neq(layout);
        if column.row_gap != px(spacing.gap) {
            column.row_gap = px(spacing.gap);
        }
        self.fit_rows(body, room);
    }

    fn fit_rows(&mut self, body: Entity, room: f32) {
        let gap = self.spacing.gap;
        let Ok(parts) = self.children.get(body).map(Deref::deref) else {
            return;
        };
        match *parts {
            [_, viewport, footer] => {
                let Ok(&[list]) = self.children.get(viewport).map(Deref::deref) else {
                    return;
                };
                let Ok(rows) = self.children.get(list) else {
                    return;
                };
                let Ok(&[_, _, group]) = self.children.get(rows[0]).map(Deref::deref) else {
                    return;
                };
                let metrics = if self.children.get(group).is_ok_and(|parts| parts.len() == 2) {
                    let (row, gap) = self.spacing.bindings();
                    List::new(rows.len(), row, ACTION_HEIGHT_PX, gap, room)
                } else {
                    List::new(rows.len(), VALUE_PX, VALUE_PX, gap, room)
                };
                self.scroll_list(viewport, list, footer, metrics);
            }
            [_, ref rows @ .., apply, back] => {
                let metrics = List::new(rows.len(), VALUE_PX, VALUE_PX, gap, room);
                if metrics.limit > 0.0 {
                    let rows = rows.to_vec();
                    self.wrap_rows(body, &rows, [apply, back], metrics);
                } else if let Ok(mut action) = self.nodes.get_mut(apply)
                    && action.margin.top != px(gap)
                {
                    action.margin.top = px(gap);
                }
            }
            _ => {}
        }
    }

    // Display, Audio and Graphics normally have no viewport in the template.
    fn wrap_rows(&mut self, body: Entity, rows: &[Entity], actions: [Entity; 2], metrics: List) {
        let mut list = Node::default();
        let mut view = Node::default();
        let mut footer = Node::default();
        metrics.layout(&mut view, &mut list, &mut footer, self.spacing.gap, 0.);
        let list = self.commands.spawn(list).add_children(rows).id();
        let viewport = self
            .commands
            .spawn((view, Pickable::default()))
            .add_child(list)
            .observe(scroll_inline)
            .id();
        let selected = self.selected_row(rows);
        let offset = self.snap.offset(viewport, metrics, 0., selected);
        self.commands
            .entity(viewport)
            .insert(ScrollPosition(Vec2::Y * offset));
        if let Ok(mut apply) = self.nodes.get_mut(actions[0]) {
            apply.margin.top = px(0);
        }
        let footer = self.commands.spawn(footer).add_children(&actions).id();
        if offset < metrics.limit {
            self.commands
                .entity(footer)
                .with_child(whole_rows::more_below(-self.spacing.gap));
        }
        self.commands.entity(body).add_children(&[viewport, footer]);
    }

    fn size_list(&mut self, viewport: Entity, list: Entity, footer: Entity, metrics: List) {
        let Ok([mut view, mut list, mut footer]) =
            self.nodes.get_many_mut([viewport, list, footer])
        else {
            return;
        };
        if view.height != px(metrics.view_height(self.snap.snapped))
            || list.row_gap != px(metrics.gap)
        {
            metrics.layout(
                &mut view,
                &mut list,
                &mut footer,
                self.spacing.gap,
                self.snap.snapped,
            );
        }
    }

    fn selected_row(&self, rows: &[Entity]) -> Option<usize> {
        rows.iter().position(|&row| {
            self.children
                .get(row)
                .is_ok_and(|parts| self.outlines.contains(parts[0]))
        })
    }

    fn scroll_list(&mut self, viewport: Entity, list: Entity, footer: Entity, metrics: List) {
        let Ok(rows) = self.children.get(list) else {
            return;
        };
        let selected = self.selected_row(rows);
        let Ok(mut scroll) = self.scrolls.get_mut(viewport) else {
            return;
        };
        let offset = if self.snap.previous == Some((viewport, metrics))
            && self.snap.selected == selected
            && self.snap.snapped == scroll.y
        {
            scroll.y
        } else {
            self.snap.offset(viewport, metrics, scroll.y, selected)
        };
        if scroll.y != offset {
            scroll.y = offset;
        }
        self.size_list(viewport, list, footer, metrics);
        let sign = self
            .children
            .get(footer)
            .ok()
            .and_then(|parts| parts.iter().find(|&child| self.signs.contains(child)));
        match (sign, offset < metrics.limit) {
            (None, true) => {
                self.commands
                    .entity(footer)
                    .with_child(whole_rows::more_below(-self.spacing.gap));
            }
            (Some(sign), false) => self.commands.entity(sign).despawn(),
            _ => {}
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
            if let &[_, reset] = &controls[..] {
                let height = px(self.spacing.bindings().0);
                if line.height != height {
                    line.height = height;
                }
                if let Ok(mut hit) = self.nodes.get_mut(reset)
                    && hit.height != px(26)
                {
                    hit.height = px(26);
                }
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
        layout.align_self = AlignSelf::Auto;
        layout.top = Val::Auto;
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

#[derive(Clone, Copy, PartialEq)]
struct List {
    gap: f32,
    stride: f32,
    last_index: usize,
    height: f32,
    limit: f32,
}

impl List {
    fn new(count: usize, row: f32, last: f32, gap: f32, room: f32) -> Self {
        let stride = row + gap;
        let total = (count - 1) as f32 * stride + last;
        let heights = std::iter::repeat_n(row, count - 1).chain([last]);
        let height = whole_rows::fitting_height(heights, gap, room).max(row);
        Self {
            gap,
            stride,
            last_index: count - 1,
            height,
            limit: total - height,
        }
    }

    fn clearance(self, offset: f32) -> (f32, f32) {
        if self.gap >= LIST_CLEARANCE_PX || self.limit == 0.0 {
            return (LIST_CLEARANCE_PX, LIST_CLEARANCE_PX);
        }
        // A note can force dense Controls to scroll. Clip within the gap
        // except at the end, where Reset all shifts the first binding up.
        if offset == self.limit {
            (ACTION_HEIGHT_PX - DENSE_BINDING_PX, LIST_CLEARANCE_PX)
        } else if offset == 0.0 {
            (LIST_CLEARANCE_PX, self.gap)
        } else {
            (self.gap, self.gap)
        }
    }

    fn view_height(self, offset: f32) -> f32 {
        let (top, bottom) = self.clearance(offset);
        self.height + top + bottom
    }

    fn layout(
        self,
        view: &mut Node,
        list: &mut Node,
        footer: &mut Node,
        action_gap: f32,
        offset: f32,
    ) {
        let (top, bottom) = self.clearance(offset);
        view.flex_direction = FlexDirection::Column;
        view.flex_shrink = 0.0;
        view.overflow = Overflow::scroll_y();
        view.min_height = px(0);
        view.height = px(self.view_height(offset));
        view.margin = UiRect::px(0., 0., -top, -bottom);
        for column in [&mut *list, &mut *footer] {
            column.flex_direction = FlexDirection::Column;
            column.flex_shrink = 0.0;
        }
        list.row_gap = px(self.gap);
        footer.row_gap = px(action_gap);
        list.padding = UiRect::px(0., 0., top, bottom);
        footer.padding = UiRect::ZERO;
        footer.margin.top = px(action_gap);
    }

    fn nearest(self, position: f32) -> f32 {
        let regular = (position / self.stride).round() * self.stride;
        if (self.limit - position).abs() <= (regular - position).abs() {
            self.limit
        } else {
            regular.clamp(0.0, self.limit)
        }
    }
}

#[derive(Resource, Default)]
struct Snap {
    previous: Option<(Entity, List)>,
    selected: Option<usize>,
    snapped: f32,
    remainder: f32,
}

impl Snap {
    fn offset(
        &mut self,
        viewport: Entity,
        list: List,
        requested: f32,
        selected: Option<usize>,
    ) -> f32 {
        let resized = self.previous.replace((viewport, list)) != Some((viewport, list));
        let moved = self.selected != selected;
        self.selected = selected;
        if resized || moved {
            self.remainder = 0.0;
        }
        // The template writes relative wheel movement before layout and keyboard
        // reveals after layout. Accumulate sub-row motion only on new input.
        if resized || requested != self.snapped {
            let position = if requested <= 0.0 || requested >= list.limit {
                requested.clamp(0.0, list.limit)
            } else {
                (requested + self.remainder).clamp(0.0, list.limit)
            };
            self.snapped = list.nearest(position);
            self.remainder = position - self.snapped;
        }
        if (resized || moved)
            && let Some(index) = selected
        {
            let top = index as f32 * list.stride;
            let bottom = top + list.stride - list.gap;
            self.snapped = if index >= list.last_index {
                list.limit
            } else {
                self.snapped
                    .clamp(bottom - list.height, top)
                    .min(list.limit)
            };
        }
        self.snapped
    }
}

// The template reveals keys in PostUpdate after layout. Quantize its request
// before the next wheel event, without counting the reveal as trackpad input.
fn snap_reveal(snap: Res<Snap>, mut scrolls: Query<&mut ScrollPosition>) {
    if let Some((viewport, list)) = snap.previous
        && let Ok(mut scroll) = scrolls.get_mut(viewport)
        && scroll.y != snap.snapped
    {
        let offset = list.nearest(scroll.y);
        if scroll.y != offset {
            scroll.y = offset;
        }
    }
}

fn scroll_inline(
    mut event: On<PointerScroll>,
    conversion: Res<MouseScrollPixelsPerLine>,
    mut views: Query<&mut ScrollPosition>,
) {
    event.propagate(false);
    if let Ok(mut scroll) = views.get_mut(event.entity) {
        scroll.y -= event.to_pixels(&conversion).y;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_wheel_steps_survive_idle_frames_and_reverse() {
        let list = List::new(21, BINDING_PX, ACTION_HEIGHT_PX, 12.0, 420.0);
        let mut snap = Snap::default();
        let view = Entity::PLACEHOLDER;
        for expected in [0., 0., 48., 48., 48.] {
            assert_eq!(snap.offset(view, list, snap.snapped + 10., None), expected);
            assert_eq!(snap.offset(view, list, expected, None), expected);
        }
        assert_eq!(snap.offset(view, list, 8., None), 0.);
        assert_eq!(list.nearest(576.), 576.);
        assert_eq!(list.nearest(584.), list.limit);
        assert_eq!(snap.offset(view, list, 40., None), 48.);
        assert_eq!(snap.offset(view, list, list.limit, None), 584.);
        assert_eq!(snap.offset(view, list, 584., Some(12)), 576.);
        assert_eq!(snap.offset(view, list, 576., Some(20)), 584.);
        let compact = List::new(21, BINDING_PX, ACTION_HEIGHT_PX, 8., 168.);
        assert_eq!(snap.offset(view, compact, 0., Some(20)), compact.limit);
    }
}

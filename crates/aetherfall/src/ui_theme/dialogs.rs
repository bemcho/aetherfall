use bevy::ecs::entity_disabling::Disabled;
use bevy::picking::{events::PointerState, pointer::PointerId};
use bevy::prelude::*;
use bevy::text::{FontSource, Justify, LineBreak, LineHeight};
use bevy::ui::{InteractionDisabled, Pressed, UiSystems};
use gt_settings::{
    Dialog, DialogCursor, DialogDefaults, DialogHint, DialogPanel, DialogRowNode, DialogStyle,
    DialogTitle, SettingsOpen,
};

use super::{ACTION_HEIGHT_PX, ACTION_TEXT_PX, CONTROL_LABEL_PADDING, SURFACE_BORDER_PX};

pub(super) const PANEL_WIDTH_PX: f32 = 520.0;
pub(super) const PANEL_MAX_WIDTH: Val = Val::Percent(96.0);
pub(super) const PANEL_INSET_PX: f32 = 24.0;
pub(super) const TITLE_PX: f32 = 24.0;
pub(super) const BODY_PX: f32 = 14.0;
pub(super) const ACTIONS_TOP_PX: f32 = 22.0;
pub(super) const ACTION_GAP_PX: f32 = 12.0;
pub(super) const BODY_LINE_HEIGHT: LineHeight = LineHeight::Px(21.0);

pub(super) fn apply_panel_size(node: &mut Node) {
    node.width = px(PANEL_WIDTH_PX);
    node.max_width = PANEL_MAX_WIDTH;
    node.min_width = px(0);
    node.padding = UiRect::all(px(PANEL_INSET_PX));
}

pub(super) fn apply_button_size(node: &mut Node) {
    node.min_width = px(0);
    node.max_width = percent(100);
    node.min_height = px(ACTION_HEIGHT_PX);
    node.padding = CONTROL_LABEL_PADDING;
    node.border = UiRect::all(px(SURFACE_BORDER_PX));
    node.align_items = AlignItems::Center;
}

pub(super) fn action_group() -> Node {
    Node {
        justify_content: JustifyContent::FlexEnd,
        align_items: AlignItems::Stretch,
        flex_wrap: FlexWrap::Wrap,
        row_gap: px(ACTION_GAP_PX),
        column_gap: px(ACTION_GAP_PX),
        ..default()
    }
}

pub(super) fn apply_layout(style: &mut DialogStyle) {
    apply_panel_size(&mut style.panel);
    style.panel.row_gap = px(0);
    style.title.size = FontSize::Px(TITLE_PX);
    style.hint.size = FontSize::Px(BODY_PX);
    style.row_text.size = FontSize::Px(ACTION_TEXT_PX);
    style.button_text.size = FontSize::Px(ACTION_TEXT_PX);
    style.title.layout = TextLayout::linebreak(LineBreak::WordOrCharacter);
    style.hint.layout = style.title.layout;
    style.row_text.layout = style.title.layout;
    style.button_text.layout = TextLayout::new(Justify::Center, LineBreak::WordOrCharacter);
    style.hint_under_title = true;

    style.buttons = action_group();
    style.buttons.margin.top = px(ACTIONS_TOP_PX);
    // The template sets the list's direction when it draws the panel.
    style.list = style.buttons.clone();
    apply_button_size(&mut style.row);
    apply_button_size(&mut style.button);
    style.button.justify_content = JustifyContent::Center;
}

pub(super) fn add(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (finish_layout, use_button_font).before(UiSystems::Prepare),
    )
    .add_observer(press_row)
    .add_observer(release_row)
    .add_observer(end_row_drag)
    .add_observer(cancel_row_press)
    .add_systems(
        PostUpdate,
        cancel_cleared_row_presses.before(UiSystems::Prepare),
    );
}

type PanelParts<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Node,
        Has<DialogTitle>,
        Has<DialogHint>,
        Has<Children>,
    ),
>;

fn finish_layout(
    defaults: Res<DialogDefaults>,
    styles: Query<&DialogStyle>,
    panels: Query<(&ChildOf, &Children), Added<DialogPanel>>,
    mut nodes: PanelParts,
    mut commands: Commands,
) {
    for (parent, parts) in &panels {
        if !styles
            .get(parent.parent())
            .is_ok_and(|style| style.panel == defaults.0.panel && style.list == defaults.0.list)
        {
            continue;
        }
        for part in parts.iter() {
            let Ok((mut node, is_title, is_hint, has_children)) = nodes.get_mut(part) else {
                continue;
            };
            if is_title {
                commands.entity(part).insert(LineHeight::Px(30.0));
            } else if is_hint {
                node.margin.top = px(8);
                commands.entity(part).insert(BODY_LINE_HEIGHT);
            } else if !has_children {
                // Question-capable dialogs reserve a buttons node before they ask.
                node.display = Display::None;
            } else if node.flex_direction == FlexDirection::Column {
                node.flex_wrap = FlexWrap::NoWrap;
                node.justify_content = JustifyContent::FlexStart;
            }
        }
    }
}

fn use_button_font(
    defaults: Res<DialogDefaults>,
    styles: Query<&DialogStyle, Allow<Disabled>>,
    rows: Query<(&DialogRowNode, &Children), Added<DialogRowNode>>,
    children: Query<&Children>,
    mut fonts: Query<&mut TextFont>,
) {
    for (row, faces) in &rows {
        let Ok(style) = styles.get(row.dialog) else {
            continue;
        };
        // The pin exposes an answer font but uses the body font for row labels.
        // The first label is the name. The template owns any mixed-font detail.
        if style.row != defaults.0.row {
            continue;
        }
        if let Some(font) = &style.button_font
            && let Some(&label) = faces
                .first()
                .and_then(|&face| children.get(face).ok()?.first())
            && let Ok(mut text) = fonts.get_mut(label)
        {
            text.font = FontSource::Handle(font.clone());
        }
    }
}

#[derive(Component, Default)]
struct RowHold(Vec<PointerId>);

type RowHolds<'w, 's> = Query<'w, 's, (Entity, &'static mut RowHold), Allow<Disabled>>;

fn press_row(
    event: On<PointerPress>,
    rows: Query<&DialogRowNode, Without<InteractionDisabled>>,
    dialogs: Query<(Entity, &Dialog, &DialogCursor, &DialogStyle)>,
    defaults: Res<DialogDefaults>,
    settings: Option<Res<SettingsOpen>>,
    mut commands: Commands,
) {
    if event.button != PointerButton::Primary || settings.is_some() {
        return;
    }
    let Ok(row) = rows.get(event.entity) else {
        return;
    };
    // Match the template's coverage rule. Its press observer handles answers
    // and Delete; row activation still belongs to the template's click handler.
    if let Some((entity, dialog, cursor, style)) = dialogs.iter().max_by_key(|row| row.3.z)
        && entity == row.dialog
        && style.selection.is_some()
        && style.selection == defaults.0.selection
        && cursor.asking().is_none()
        && dialog.rows.get(row.row).is_some_and(|row| row.enabled)
    {
        let pointer = event.pointer.id;
        commands
            .entity(event.entity)
            .insert(Pressed)
            .entry::<RowHold>()
            .or_default()
            .and_modify(move |mut hold| {
                if !hold.0.contains(&pointer) {
                    hold.0.push(pointer);
                }
            });
    }
}

fn release_row(event: On<PointerRelease>, holds: RowHolds, mut commands: Commands) {
    if event.button == PointerButton::Primary {
        end_hold(event.pointer.id, holds, &mut commands);
    }
}

fn end_row_drag(event: On<PointerDragEnd>, holds: RowHolds, mut commands: Commands) {
    if event.button == PointerButton::Primary {
        end_hold(event.pointer.id, holds, &mut commands);
    }
}

fn cancel_row_press(event: On<PointerCancel>, holds: RowHolds, mut commands: Commands) {
    end_hold(event.pointer.id, holds, &mut commands);
}

fn end_hold(pointer: PointerId, mut holds: RowHolds, commands: &mut Commands) {
    for (entity, mut hold) in &mut holds {
        let Some(index) = hold.0.iter().position(|id| *id == pointer) else {
            continue;
        };
        hold.0.swap_remove(index);
        if hold.0.is_empty() {
            commands.entity(entity).remove::<(Pressed, RowHold)>();
        }
    }
}

type ClearedRowHold = (Without<Pressed>, Allow<Disabled>);

fn cancel_cleared_row_presses(
    rows: Query<(Entity, &RowHold), ClearedRowHold>,
    mut pointers: Option<ResMut<PointerState>>,
    mut commands: Commands,
) {
    // Losing coverage clears Pressed, but Bevy still uses the stored press to click on release.
    for (row, hold) in &rows {
        if let Some(state) = pointers.as_deref_mut() {
            for &pointer in &hold.0 {
                state
                    .get_mut(pointer, PointerButton::Primary)
                    .pressing
                    .remove(&row);
            }
        }
        commands.entity(row).remove::<RowHold>();
    }
}

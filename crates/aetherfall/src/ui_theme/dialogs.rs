use bevy::ecs::entity_disabling::Disabled;
use bevy::picking::events::PointerState;
use bevy::prelude::*;
use bevy::text::{FontSource, Justify, LineBreak, LineHeight};
use bevy::ui::{InteractionDisabled, Pressed, UiSystems};
use gt_settings::{
    Dialog, DialogCursor, DialogDefaults, DialogHint, DialogPanel, DialogRowNode, DialogStyle,
    DialogSystems, DialogTitle, SettingsOpen,
};

use super::{ACTION_HEIGHT_PX, ACTION_TEXT_PX, CONTROL_LABEL_PADDING, SURFACE_BORDER_PX};

pub(super) const PANEL_WIDTH_PX: f32 = 520.0;
pub(super) const PANEL_MAX_WIDTH: Val = Val::Percent(96.0);
pub(super) const PANEL_INSET_PX: f32 = 24.0;
pub(super) const TITLE_PX: f32 = 24.0;
pub(super) const BODY_PX: f32 = 14.0;
const MENU_TOP_PX: f32 = 22.0;
pub(super) const ACTION_GAP_PX: f32 = 12.0;
pub(super) const BODY_LINE_PX: f32 = 21.0;
pub(super) const BODY_LINE_HEIGHT: LineHeight = LineHeight::Px(BODY_LINE_PX);

pub(super) fn apply_panel_size(node: &mut Node) {
    node.width = px(PANEL_WIDTH_PX);
    node.max_width = PANEL_MAX_WIDTH;
    node.min_width = px(0);
    node.padding = super::FirstLine::TITLE.padding(PANEL_INSET_PX);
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
    style.buttons.margin.top = px(ACTION_HEIGHT_PX);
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
    .add_observer(release_row_without_picking)
    .add_systems(Update, end_row_holds.before(DialogSystems::Draw))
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
    styles: Query<(&DialogStyle, &DialogCursor)>,
    panels: Query<(Entity, &ChildOf, &Children), Added<DialogPanel>>,
    mut nodes: PanelParts,
    mut commands: Commands,
) {
    for (panel, parent, parts) in &panels {
        let Ok((style, cursor)) = styles.get(parent.parent()) else {
            continue;
        };
        if style.panel != defaults.0.panel || style.list != defaults.0.list {
            continue;
        }
        commands.entity(panel).insert(super::FirstLine::TITLE);
        for part in parts.iter() {
            let Ok((mut node, is_title, is_hint, has_children)) = nodes.get_mut(part) else {
                continue;
            };
            if is_title {
                commands
                    .entity(part)
                    .insert(LineHeight::Px(super::DIALOG_TITLE_LINE_PX));
            } else if is_hint {
                node.margin.top = px(8);
                commands.entity(part).insert(BODY_LINE_HEIGHT);
            } else if !has_children || (cursor.asking().is_some() && Some(&part) != parts.last()) {
                // Hide the empty answer group, or the underlying choices while asking.
                node.display = Display::None;
            } else if node.flex_direction == FlexDirection::Column {
                node.margin.top = px(MENU_TOP_PX);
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

#[derive(Component)]
struct RowHold;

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
        commands
            .entity(event.entity)
            .insert_if_new((Pressed, RowHold));
    }
}

fn release_row_without_picking(
    event: On<PointerRelease>,
    pointers: Option<Res<PointerState>>,
    rows: Query<Entity, ActiveRowHold>,
    mut commands: Commands,
) {
    if pointers.is_none() && event.button == PointerButton::Primary {
        for row in &rows {
            commands.entity(row).remove::<(Pressed, RowHold)>();
        }
    }
}

fn held_by_primary(pointers: &PointerState, row: Entity) -> bool {
    pointers.pointer_buttons.iter().any(|((_, button), state)| {
        *button == PointerButton::Primary && state.pressing.contains_key(&row)
    })
}

type ActiveRowHold = (With<RowHold>, With<Pressed>, Allow<Disabled>);

fn end_row_holds(
    rows: Query<Entity, ActiveRowHold>,
    pointers: Option<Res<PointerState>>,
    mut commands: Commands,
) {
    let Some(pointers) = pointers else {
        return;
    };
    // Bevy clears a cancelled touch before dispatching events to hovered rows.
    for row in &rows {
        if !held_by_primary(&pointers, row) {
            commands.entity(row).remove::<(Pressed, RowHold)>();
        }
    }
}

type ClearedRowHold = (With<RowHold>, Without<Pressed>, Allow<Disabled>);

fn cancel_cleared_row_presses(
    rows: Query<Entity, ClearedRowHold>,
    mut pointers: Option<ResMut<PointerState>>,
    mut commands: Commands,
) {
    // Losing coverage clears Pressed, but Bevy still uses the stored press to click on release.
    for row in &rows {
        if let Some(state) = &mut pointers
            && held_by_primary(state, row)
        {
            for ((_, button), press) in &mut state.pointer_buttons {
                if *button == PointerButton::Primary {
                    press.pressing.remove(&row);
                }
            }
        }
        commands.entity(row).remove::<RowHold>();
    }
}

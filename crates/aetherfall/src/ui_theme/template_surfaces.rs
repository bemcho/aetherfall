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

const ROOMY_MIN_HEIGHT_PX: f32 = 480.0;

#[derive(Resource, Clone, Copy, PartialEq)]
struct Spacing {
    inset: f32,
    gap: f32,
    scrolling_note_gap: f32,
    tab_margin_override: Option<Val>,
}

impl Spacing {
    const COMPACT: Self = Self {
        inset: SETTINGS_FONT_PX,
        gap: ROW_GAP_PX,
        scrolling_note_gap: ROW_GAP_PX,
        // Controls and Game need the tab margin's space to show the last row.
        tab_margin_override: Some(Val::ZERO),
    };

    fn for_height(height: f32) -> Self {
        if height >= ROOMY_MIN_HEIGHT_PX {
            Self {
                inset: DIALOG_INSET_PX,
                gap: SECTION_GAP_PX,
                scrolling_note_gap: SETTINGS_FONT_PX,
                tab_margin_override: None,
            }
        } else {
            Self::COMPACT
        }
    }
}

pub(super) fn add(app: &mut App) {
    app.insert_resource(Spacing::COMPACT);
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
    spacing.set_if_neq(Spacing::for_height(height));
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
    mut layout: SettingsLayout,
    mut confirming_panel: Local<Option<Entity>>,
    mut commands: Commands,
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
    let Ok(&[tabs, first, ..]) = layout.children.get(body).map(Deref::deref) else {
        return;
    };
    layout.button_text(body, tabs, &style);
    if pending.is_some() {
        layout.confirmation(panel, body, tabs, note, &mut commands);
        *confirming_panel = Some(panel);
        return;
    }
    if confirming_panel.take() == Some(panel) {
        layout.restore_page(panel, body, note, &style, &mut commands);
    }
    layout.page_spacing(panel, body, tabs, first);
    layout.control_spacing(body, &style);
}

impl SettingsLayout<'_, '_> {
    fn button_text(&mut self, body: Entity, tabs: Entity, style: &ScreenStyle) {
        let Some(button) = &style.button_font else {
            return;
        };
        for label in self.children.iter_descendants(tabs) {
            if let Ok((_, mut font)) = self.fonts.get_mut(label)
                && (font.font_size != FontSize::Px(ACTION_TEXT_PX)
                    || !matches!(&font.font, FontSource::Handle(handle) if handle == button))
            {
                font.font = FontSource::Handle(button.clone());
                font.font_size = FontSize::Px(ACTION_TEXT_PX);
            }
        }
        let action_names = [
            &style.texts.reset,
            &style.texts.apply,
            &style.texts.back,
            &style.texts.keep,
            &style.texts.revert,
        ];
        for label in self.children.iter_descendants(body) {
            if let Ok((Some(text), mut font)) = self.fonts.get_mut(label)
                && matches!(&font.font, FontSource::Handle(handle) if handle == button)
                && action_names.contains(&&text.0)
                && font.font_size != FontSize::Px(ACTION_TEXT_PX)
            {
                font.font_size = FontSize::Px(ACTION_TEXT_PX);
            }
        }
    }

    fn page_spacing(&mut self, panel: Entity, body: Entity, tabs: Entity, first: Entity) {
        let scrolling = self
            .nodes
            .get(first)
            .is_ok_and(|node| node.overflow == Overflow::scroll_y());
        let Ok([mut panel_node, mut body_node, mut tab_line]) =
            self.nodes.get_many_mut([panel, body, tabs])
        else {
            return;
        };
        let padding = UiRect::all(px(self.spacing.inset));
        if panel_node.padding != padding {
            panel_node.padding = padding;
        }
        // Leave room for the border on scrolling pages.
        if scrolling && panel_node.max_height != percent(98) {
            panel_node.max_height = percent(98);
        }
        // At 400 px the full note gap leaves only 42 px for the 44 px Reset all row.
        let note_gap = if scrolling {
            self.spacing.scrolling_note_gap
        } else {
            SETTINGS_FONT_PX
        };
        if panel_node.row_gap != px(note_gap) {
            panel_node.row_gap = px(note_gap);
        }
        // The template reuses the body on resize.
        if body_node.row_gap != px(self.spacing.gap) {
            body_node.row_gap = px(self.spacing.gap);
        }
        if let Some(margin) = self.spacing.tab_margin_override
            && tab_line.margin.bottom != margin
        {
            tab_line.margin.bottom = margin;
        }
    }

    fn control_spacing(&mut self, body: Entity, style: &ScreenStyle) {
        let template_gap = px(style.font_size / 2.0);
        if template_gap == px(style.row_gap) {
            return;
        }
        for entity in self.children.iter_descendants(body) {
            if let Ok(mut node) = self.nodes.get_mut(entity)
                && node.column_gap == template_gap
            {
                node.column_gap = px(style.row_gap);
            }
        }
    }

    // At this pin the confirmation is a replacement Settings page: an inert
    // strip of tabs, Keep and Revert in the body, and a sibling countdown.
    // Use the template's live nodes so its focus, countdown and clicks stay owned
    // by Settings. On dismissal the template draws the normal body again.
    fn confirmation(
        &mut self,
        panel: Entity,
        body: Entity,
        tabs: Entity,
        note: Entity,
        commands: &mut Commands,
    ) {
        if let Ok([mut panel_node, mut body_node, mut tabs_node]) =
            self.nodes.get_many_mut([panel, body, tabs])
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

            if self.heights.get(note).ok() != Some(&dialogs::BODY_LINE_HEIGHT) {
                commands.entity(note).insert(dialogs::BODY_LINE_HEIGHT);
            }
            for label in std::iter::once(note).chain(self.children.iter_descendants(note)) {
                if let Ok((_, mut font)) = self.fonts.get_mut(label)
                    && font.font_size != FontSize::Px(dialogs::BODY_PX)
                {
                    font.font_size = FontSize::Px(dialogs::BODY_PX);
                }
            }
        }
    }

    fn restore_page(
        &mut self,
        panel: Entity,
        body: Entity,
        note: Entity,
        style: &ScreenStyle,
        commands: &mut Commands,
    ) {
        if let Ok([mut panel_node, mut body_node]) = self.nodes.get_many_mut([panel, body]) {
            panel_node.width = px(style.panel_width);
            panel_node.max_width = Val::Auto;
            panel_node.min_width = Val::Auto;
            panel_node.flex_direction = FlexDirection::Column;
            panel_node.row_gap = px(style.font_size);
            *body_node = Node {
                flex_direction: FlexDirection::Column,
                min_height: body_node.min_height,
                row_gap: px(style.row_gap),
                ..default()
            };
            if let Ok((_, mut font)) = self.fonts.get_mut(note) {
                font.font_size = FontSize::Px(style.font_size);
            }
            commands.entity(note).insert(LineHeight::default());
        }
    }
}

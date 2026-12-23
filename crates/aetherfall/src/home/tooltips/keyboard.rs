//! The node the keys selected, whose box shows beside it: the lit row or answer of the dialog on
//! top, or else the button that shows the focus ring. Nothing while the loading cover stands.

use bevy::{
    input_focus::{InputFocus, InputFocusVisible},
    prelude::*,
};
use gt_settings::{
    Dialog, DialogAnswer, DialogCursor, DialogRowNode, DialogSystems, TooltipSelection,
};

use crate::scene::HomeCover;

pub(super) fn add(app: &mut App) {
    // After the dialog has drawn its rows anew: a row selected later than the input that lit it
    // would count as selected by the keys.
    app.add_systems(Update, select_for_the_keys.after(DialogSystems::Draw));
}

/// The dialog's cursor, and the nodes it can stand on.
type TopDialog = (Entity, &'static DialogCursor, &'static GlobalZIndex);

fn select_for_the_keys(
    covers: Query<(), With<HomeCover>>,
    dialogs: Query<TopDialog, With<Dialog>>,
    rows: Query<(Entity, &DialogRowNode)>,
    answers: Query<(Entity, &DialogAnswer)>,
    focus: Option<Res<InputFocus>>,
    ring: Option<Res<InputFocusVisible>>,
    mut selection: ResMut<TooltipSelection>,
) {
    let top = dialogs.iter().max_by_key(|&(_, _, layer)| layer.0);
    let selected = match top {
        _ if !covers.is_empty() => None,
        Some((dialog, cursor, _)) => lit_in_dialog(dialog, cursor, &rows, &answers),
        None => focus
            .filter(|_| ring.is_some_and(|ring| ring.0))
            .and_then(|focus| focus.get()),
    };
    selection.set_if_neq(TooltipSelection(selected));
}

fn lit_in_dialog(
    dialog: Entity,
    cursor: &DialogCursor,
    rows: &Query<(Entity, &DialogRowNode)>,
    answers: &Query<(Entity, &DialogAnswer)>,
) -> Option<Entity> {
    if cursor.asking().is_some() {
        return answers
            .iter()
            .find(|(_, answer)| answer.dialog == dialog && answer.yes == cursor.yes_lit())
            .map(|(node, _)| node);
    }
    rows.iter()
        .find(|(_, row)| row.dialog == dialog && row.row == cursor.lit())
        .map(|(node, _)| node)
}

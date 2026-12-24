//! A Home Settings row that has an effect only while another game row shows one value
//! (`gt_settings`, "Rows that need another row"): grey otherwise, with one line saying why, and its
//! stored value kept. Each row's own module says its need beside the row; `settings_help.rs`
//! reports one that names a row or value the screen does not offer.

use gt_settings::{RowCondition, RowConditions, RowId};

use super::text::HomeText;

/// What a game row needs before it can be changed.
pub(in crate::home) struct RowNeed {
    /// The key of the game row that turns grey.
    pub row: &'static str,
    /// The key of the game row that decides.
    pub other_row: &'static str,
    /// The stored value of `other_row` under which `row` can be changed.
    pub other_value: &'static str,
    /// The Home text key of the line the grey row shows. It must be short: it is cut off, not
    /// wrapped.
    pub reason_key: &'static str,
}

impl RowNeed {
    /// Gives the Settings screen this need; call it from a startup system.
    ///
    /// # Panics
    /// If `gt_settings` refuses it, which only a mistake in the game can cause.
    pub(in crate::home) fn register(&self, text: &HomeText, conditions: &mut RowConditions) {
        let condition = RowCondition {
            row: RowId::GameRow(self.other_row.to_owned()),
            values: vec![self.other_value.to_owned()],
            reason: text.line(self.reason_key).to_owned(),
        };
        conditions
            .enable_when(self.row, condition)
            .unwrap_or_else(|error| panic!("aetherfall cannot start: {error}"));
    }
}

/// Reads the Settings screen's rows by their labels, for the tests of the rows that have a need.
#[cfg(test)]
pub(in crate::home) mod fixtures {
    use bevy::{prelude::*, ui::InteractionDisabled};

    use crate::ui_feedback::fixtures::ui_tap;

    /// Where the cursor rests below a tab's rows: Apply and Back.
    const ACTIONS: usize = 2;

    pub(in crate::home) fn text_entity(world: &mut World, line: &str) -> Entity {
        let mut texts = world.query::<(Entity, &Text)>();
        texts
            .iter(world)
            .find_map(|(entity, text)| (text.0 == line).then_some(entity))
            .unwrap_or_else(|| panic!("the screen shows no {line:?}"))
    }

    pub(in crate::home) fn subtree_has_text(world: &World, root: Entity, line: &str) -> bool {
        world.get::<Text>(root).is_some_and(|text| text.0 == line)
            || world.get::<Children>(root).is_some_and(|children| {
                children
                    .iter()
                    .any(|child| subtree_has_text(world, child, line))
            })
    }

    /// The row that shows `label` beside a value and its two arrows.
    pub(in crate::home) fn row_holding(app: &mut App, label: &str) -> Entity {
        let world = app.world_mut();
        let text = text_entity(world, label);
        let mut node = world
            .get::<ChildOf>(text)
            .expect("a row label inside the screen")
            .parent();
        loop {
            if is_choice_row(world, node) {
                return node;
            }
            node = world
                .get::<ChildOf>(node)
                .expect("the screen above every row")
                .parent();
        }
    }

    fn is_choice_row(world: &World, row: Entity) -> bool {
        world.get::<Children>(row).is_some_and(|children| {
            children.iter().any(|child| {
                subtree_has_text(world, child, "<") && subtree_has_text(world, child, ">")
            })
        })
    }

    /// The node of a normal row that wears the keyboard focus.
    pub(in crate::home) fn row_face(world: &World, row: Entity) -> Option<Entity> {
        let children = world.get::<Children>(row)?;
        children.first().copied()
    }

    /// The value between a choice row's arrows.
    pub(in crate::home) fn choice_value(world: &World, row: Entity) -> String {
        let controls = world
            .get::<Children>(row)
            .and_then(|children| children.last().copied())
            .expect("a choice row's controls");
        world
            .get::<Children>(controls)
            .expect("the controls' children")
            .iter()
            .find_map(|child| world.get::<Text>(child))
            .map(|text| text.0.clone())
            .expect("the value between the arrows")
    }

    pub(in crate::home) fn row_is_grey(app: &mut App, label: &str) -> bool {
        let row = row_holding(app, label);
        app.world().get::<InteractionDisabled>(row).is_some()
    }

    pub(in crate::home) fn row_shows(app: &mut App, label: &str, line: &str) -> bool {
        let row = row_holding(app, label);
        subtree_has_text(app.world(), row, line)
    }

    /// How many rows the tab has that shows `label`.
    fn rows_beside(app: &mut App, label: &str) -> usize {
        let row = row_holding(app, label);
        let world = app.world();
        let page = world.get::<ChildOf>(row).expect("a row on a page").parent();
        world.get::<Children>(page).map_or(0, |rows| rows.len())
    }

    /// Walks the keyboard cursor up to the row. A grey row wears the outline itself, a normal row
    /// on its face. The cursor wraps, so once round the tab passes every row.
    pub(in crate::home) fn rest_on_row(app: &mut App, label: &str) {
        for _ in 0..rows_beside(app, label) + ACTIONS {
            let row = row_holding(app, label);
            let world = app.world();
            let outlined = |node: Entity| world.get::<Outline>(node).is_some();
            if outlined(row) || row_face(world, row).is_some_and(outlined) {
                return;
            }
            ui_tap(app, KeyCode::ArrowUp);
        }
        panic!("the cursor never rested on {label:?}");
    }
}

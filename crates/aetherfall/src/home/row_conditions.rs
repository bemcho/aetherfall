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

//! The tree wall's drag rules, and the node the news digest fills on its title row (M22 Task 8).

use bevy::prelude::*;

use af_home::{command::HomeAction, ids::BenchId, jobs::JobChoice, ledger::Bench};

/// The node on the tree wall's title row that the digest's button and switch fill (M22 Task 8).
#[derive(Component)]
pub struct NewsSlot;

/// A pending research drag shared by the panel drop and the world drag-end paths.
#[derive(Default)]
pub struct TreeDrag(Option<String>);

impl TreeDrag {
    /// Begin a primary drag for a card whose research is offered by a Bench.
    /// Returns true when the caller should create the drag ghost.
    pub fn begin_primary(&mut self, discovery: &str, can_pick_up: bool) -> bool {
        if !can_pick_up || self.0.is_some() {
            return false;
        }
        self.0 = Some(discovery.to_owned());
        true
    }

    /// Clear the pending drag on a secondary press.
    pub fn cancel(&mut self) {
        self.0 = None;
    }

    /// Cancel any drag and assign a pickable card to the sole selected Bench.
    /// Pickability comes from offers across all Benches. The sim checks the chosen Bench.
    pub fn click_secondary(
        &mut self,
        discovery: &str,
        can_pick_up: bool,
        selected_benches: &[BenchId],
    ) -> Option<HomeAction> {
        self.cancel();
        let [bench] = selected_benches else {
            return None;
        };
        can_pick_up.then(|| assign_research(*bench, discovery.to_owned()))
    }

    /// Resolve a primary drop on a panel target using the dragged card's discovery.
    /// Picking dispatches this before drag end, which finds the drag already consumed.
    pub fn drop_on_panel(
        &mut self,
        discovery: &str,
        target: BenchId,
        benches: &[Bench],
    ) -> Option<HomeAction> {
        self.finish(discovery, Some(target), benches)
    }

    /// End a primary drag. Pass a hall only for a world hit in the release frame.
    /// An outside release, a UI hit, or any other place ends the drag with no action.
    pub fn end_primary(
        &mut self,
        discovery: &str,
        world_hall: Option<BenchId>,
        benches: &[Bench],
    ) -> Option<HomeAction> {
        self.finish(discovery, world_hall, benches)
    }

    fn finish(
        &mut self,
        discovery: &str,
        target: Option<BenchId>,
        benches: &[Bench],
    ) -> Option<HomeAction> {
        if self.0.as_deref() != Some(discovery) {
            return None;
        }
        let discovery = self.0.take()?;
        let bench = target.filter(|id| benches.iter().any(|bench| bench.id == *id))?;
        Some(assign_research(bench, discovery))
    }
}

fn assign_research(bench: BenchId, discovery: String) -> HomeAction {
    // The driver stamps the action. The sim handles refusals such as WrongBench.
    HomeAction::Assign {
        bench,
        job: JobChoice::Research { discovery },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG_COUNT: &str = "PLA-2c";
    const BENCH_1: BenchId = BenchId(0);
    const BENCH_2: BenchId = BenchId(1);
    const BENCHES: [Bench; 2] = [
        Bench {
            id: BENCH_1,
            project: None,
            away: None,
        },
        Bench {
            id: BENCH_2,
            project: None,
            away: None,
        },
    ];

    fn dragging_long_count() -> TreeDrag {
        let mut drag = TreeDrag::default();
        assert!(drag.begin_primary(LONG_COUNT, true));
        drag
    }

    fn assign(bench: BenchId) -> HomeAction {
        HomeAction::Assign {
            bench,
            job: JobChoice::Research {
                discovery: LONG_COUNT.to_owned(),
            },
        }
    }

    #[test]
    fn panel_drop_assigns_once_even_if_drop_bubbles_and_drag_end_follows() {
        let mut drag = dragging_long_count();
        assert_eq!(
            drag.drop_on_panel(LONG_COUNT, BENCH_1, &BENCHES),
            Some(assign(BENCH_1))
        );
        assert_eq!(drag.drop_on_panel(LONG_COUNT, BENCH_1, &BENCHES), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_2), &BENCHES), None);
    }

    #[test]
    fn hall_release_assigns_once_and_leaves_bench_eligibility_to_the_sim() {
        for bench in [BENCH_1, BENCH_2] {
            let mut drag = dragging_long_count();
            assert_eq!(
                drag.end_primary(LONG_COUNT, Some(bench), &BENCHES),
                Some(assign(bench))
            );
            assert_eq!(drag.end_primary(LONG_COUNT, Some(bench), &BENCHES), None);
        }
    }

    #[test]
    fn release_outside_clears_the_drag() {
        let mut drag = dragging_long_count();
        assert_eq!(drag.end_primary(LONG_COUNT, None, &BENCHES), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES), None);
    }

    #[test]
    fn right_button_cancellation_ignores_the_later_primary_release() {
        let mut drag = dragging_long_count();
        drag.cancel();
        assert_eq!(drag.drop_on_panel(LONG_COUNT, BENCH_1, &BENCHES), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES), None);
        assert!(drag.begin_primary(LONG_COUNT, true));
    }

    #[test]
    fn secondary_click_assigns_to_the_sole_selected_bench_including_bench_2() {
        let mut drag = TreeDrag::default();
        for bench in [BENCH_1, BENCH_2] {
            assert_eq!(
                drag.click_secondary(LONG_COUNT, true, &[bench]),
                Some(assign(bench))
            );
        }
    }

    #[test]
    fn secondary_click_with_zero_or_multiple_selected_benches_only_cancels() {
        for selected in [&[][..], &[BENCH_1, BENCH_2][..]] {
            let mut drag = dragging_long_count();
            assert_eq!(drag.click_secondary(LONG_COUNT, true, selected), None);
            assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES), None);
        }
    }

    #[test]
    fn secondary_click_on_a_locked_card_only_cancels() {
        let mut drag = dragging_long_count();
        assert_eq!(drag.click_secondary("PLA-2d", false, &[BENCH_1]), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES), None);
    }

    #[test]
    fn secondary_assignment_cancels_the_drag_and_ignores_its_release() {
        let mut drag = dragging_long_count();
        assert_eq!(
            drag.click_secondary(LONG_COUNT, true, &[BENCH_1]),
            Some(assign(BENCH_1))
        );
        assert_eq!(drag.drop_on_panel(LONG_COUNT, BENCH_1, &BENCHES), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_2), &BENCHES), None);
        assert!(drag.begin_primary(LONG_COUNT, true));
    }

    #[test]
    fn unknown_bench_targets_consume_the_release_without_assigning() {
        let unknown = BenchId(2);
        let mut drag = dragging_long_count();
        assert_eq!(drag.drop_on_panel(LONG_COUNT, unknown, &BENCHES), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES), None);

        assert!(drag.begin_primary(LONG_COUNT, true));
        assert_eq!(drag.end_primary(LONG_COUNT, Some(unknown), &BENCHES), None);
        assert_eq!(drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES), None);
    }

    #[test]
    fn an_unoffered_or_unrelated_card_cannot_assign() {
        let mut drag = TreeDrag::default();
        assert!(!drag.begin_primary("PLA-2d", false));
        assert_eq!(drag.drop_on_panel("PLA-2d", BENCH_1, &BENCHES), None);

        assert!(drag.begin_primary(LONG_COUNT, true));
        assert_eq!(drag.drop_on_panel("PLA-2d", BENCH_1, &BENCHES), None);
        assert_eq!(drag.end_primary("PLA-2d", Some(BENCH_1), &BENCHES), None);
        assert_eq!(
            drag.end_primary(LONG_COUNT, Some(BENCH_1), &BENCHES),
            Some(assign(BENCH_1))
        );
    }
}

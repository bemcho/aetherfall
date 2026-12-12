//! Watch Stair camera transitions and Table clicks.

use gt_camera::Orbit;

use super::{
    layout::{Place, TableLayout},
    pick::place_at,
};

#[derive(Default)]
pub struct WatchView {
    pub saved: Option<([f32; 3], f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WatchCamera {
    pub focus_bounds: [[f32; 2]; 2],
    pub focus: [f32; 3],
    pub distance_m: f32,
}

/// Apply the bounds before sending the look. On entry, also clear the fly queue.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WatchTransition {
    Enter(WatchCamera),
    Return(WatchCamera),
}

#[derive(Debug, PartialEq, Eq)]
pub enum PlaceClick {
    Ignored,
    Select(Option<Place>),
}

impl WatchView {
    /// Reconcile the held V key with the camera. The caller supplies the configured
    /// Fallow view when available. Pause, replay and cards leave this view operable.
    pub fn update(
        &mut self,
        held: bool,
        table: &TableLayout,
        orbit: &Orbit,
        fallow: Option<WatchCamera>,
    ) -> Option<WatchTransition> {
        if !held {
            return self.restore(table);
        }
        if self.saved.is_some() {
            return None;
        }
        let fallow = fallow?;
        self.saved = Some((orbit.focus, orbit.distance));
        Some(WatchTransition::Enter(fallow))
    }

    /// Release V or leave Home, even if the Fallow view is no longer available.
    pub fn restore(&mut self, table: &TableLayout) -> Option<WatchTransition> {
        let (focus, distance_m) = self.saved.take()?;
        Some(WatchTransition::Return(WatchCamera {
            focus_bounds: table.camera.focus_corners(),
            focus,
            distance_m,
        }))
    }

    /// Resolve a primary world click from its projected Table point. The caller
    /// supplies the world input gate. An allowed miss clears the selection.
    pub fn click_place(
        &self,
        table: &TableLayout,
        point: Option<(f32, f32)>,
        blocked: bool,
    ) -> PlaceClick {
        if blocked || self.saved.is_some() {
            return PlaceClick::Ignored;
        }
        PlaceClick::Select(point.and_then(|point| place_at(table, point)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::layout::{builtin_table, table_orbit};

    const FALLOW: WatchCamera = WatchCamera {
        focus_bounds: [[-600.0, -400.0], [1_200.0, 400.0]],
        focus: [1_200.0, 1_600.0, -250.0],
        distance_m: 1_100.0,
    };

    #[test]
    fn holding_v_requests_one_fallow_look_and_releasing_restores_the_table_view() {
        let table = builtin_table();
        let mut orbit = table_orbit(&table);
        orbit.focus = [82.0, 1_600.0, -56.0];
        orbit.distance = 500.0;
        let mut watch = WatchView::default();

        assert_eq!(
            watch.update(true, &table, &orbit, Some(FALLOW)),
            Some(WatchTransition::Enter(FALLOW))
        );

        let table_camera = WatchCamera {
            focus_bounds: table.camera.focus_corners(),
            focus: orbit.focus,
            distance_m: orbit.distance,
        };
        orbit.focus = FALLOW.focus;
        orbit.distance = FALLOW.distance_m;
        orbit.focus_bounds = Some(FALLOW.focus_bounds);
        assert_eq!(watch.update(true, &table, &orbit, Some(FALLOW)), None);
        assert_eq!(
            watch.update(false, &table, &orbit, None),
            Some(WatchTransition::Return(table_camera))
        );
        assert_eq!(watch.saved, None);
        assert_eq!(watch.update(false, &table, &orbit, None), None);
    }

    #[test]
    fn leaving_home_restores_the_table_bounds_with_v_held() {
        let table = builtin_table();
        let orbit = table_orbit(&table);
        let mut watch = WatchView::default();

        assert_eq!(
            watch.update(true, &table, &orbit, Some(FALLOW)),
            Some(WatchTransition::Enter(FALLOW))
        );
        assert_eq!(
            watch.restore(&table),
            Some(WatchTransition::Return(WatchCamera {
                focus_bounds: table.camera.focus_corners(),
                focus: orbit.focus,
                distance_m: orbit.distance,
            }))
        );
        assert_eq!(watch.restore(&table), None);
    }

    #[test]
    fn v_without_fallow_framing_keeps_the_table_view() {
        let table = builtin_table();
        let orbit = table_orbit(&table);
        let mut watch = WatchView::default();

        assert_eq!(watch.update(true, &table, &orbit, None), None);
        assert_eq!(watch.saved, None);
        assert_eq!(watch.update(false, &table, &orbit, None), None);
    }

    #[test]
    fn place_clicks_only_select_and_empty_ground_clears_the_selection() {
        let table = builtin_table();
        let watch = WatchView::default();

        for place in [Place::WatchStair, Place::WeighHouse, Place::Cradle] {
            let [x, y] = table.place_box(place).centre_m.map(|m| m as f32);
            assert_eq!(
                watch.click_place(&table, Some((x, y)), false),
                PlaceClick::Select(Some(place))
            );
        }
        assert_eq!(
            watch.click_place(&table, Some((0.0, 0.0)), false),
            PlaceClick::Select(None)
        );
        assert_eq!(
            watch.click_place(&table, None, false),
            PlaceClick::Select(None)
        );
        assert_eq!(watch.saved, None);
    }

    #[test]
    fn blocked_clicks_leave_selection_alone_without_disabling_v() {
        let table = builtin_table();
        let orbit = table_orbit(&table);
        let mut watch = WatchView::default();
        let [x, y] = table
            .place_box(Place::WatchStair)
            .centre_m
            .map(|m| m as f32);
        let point = Some((x, y));

        assert_eq!(watch.click_place(&table, point, true), PlaceClick::Ignored);
        assert!(matches!(
            watch.update(true, &table, &orbit, Some(FALLOW)),
            Some(WatchTransition::Enter(_))
        ));
        assert_eq!(watch.click_place(&table, point, false), PlaceClick::Ignored);
        assert!(matches!(
            watch.update(false, &table, &orbit, Some(FALLOW)),
            Some(WatchTransition::Return(_))
        ));
        assert_eq!(watch.click_place(&table, point, true), PlaceClick::Ignored);
        assert_eq!(
            watch.click_place(&table, point, false),
            PlaceClick::Select(Some(Place::WatchStair))
        );
    }
}

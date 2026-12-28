//! Where world labels stand on screen when several crowd together: the fan.
//!
//! Each label has an anchor, its building's point projected to the screen. A chip first keeps
//! the offset it had last frame (clamped into the picture if need be), then the screen spot it
//! had, then tries the spot just above its anchor, then steps outward
//! along the ray from the labels' middle through its anchor, and at last takes the free spot
//! nearest its anchor. No chip touches another chip, a blocked rectangle (a HUD window) or its
//! own anchor dot, and none leaves the free area. A leader line joins each chip to its anchor.
//! Labels nearest the middle are placed first, so the outer ones move outward around them.
//!
//! Pure layout in logical pixels: no ECS, no camera. `widgets::project_anchors` supplies the
//! projected anchors and measured chip sizes.

use std::cmp::Ordering;

use bevy::math::{Rect, Vec2};

/// The distance between two tries along the outward ray, and the grid of the last resort.
pub(crate) const STEP_PX: f32 = 8.0;
/// The band along the picture's edges that no chip enters.
pub(crate) const EDGE_MARGIN_PX: f32 = 8.0;
/// How far the outward ray reaches from the anchor. Past it only the nearest free spot is left.
pub(crate) const TRAVEL_CAP_PX: f32 = 160.0;
/// The anchor dot's diameter. A chip keeps the label gap clear of the whole dot.
pub(crate) const DOT_PX: f32 = 4.0;

/// One label to place. `anchor` is its building's point on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FanLabel {
    pub anchor: Vec2,
    pub size: Vec2,
    /// Where the last frame placed this chip.
    pub last: Option<Placed>,
}

/// Where chips may stand: inside `view`, clear of `blocked`. The blocked rectangles already
/// include their gap.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FanArea {
    pub view: Rect,
    pub blocked: Vec<Rect>,
}

/// A placed chip: its top-left corner and its centre minus the anchor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    pub min: Vec2,
    pub offset: Vec2,
}

#[cfg(test)]
impl Placed {
    pub(crate) fn rect(self, size: Vec2) -> Rect {
        Rect::from_corners(self.min, self.min + size)
    }
}

/// Places every label, one entry per label in input order. `None` when the anchor lies outside
/// `area.view`, or when no free spot is left anywhere.
pub(crate) fn fan(labels: &[FanLabel], area: &FanArea, gap_px: f32) -> Vec<Option<Placed>> {
    let free = shrink(area.view, EDGE_MARGIN_PX);
    let middle = middle_of(labels, area.view);
    let mut placed = vec![None; labels.len()];
    let mut taken = Vec::with_capacity(labels.len());
    for index in placing_order(labels, middle) {
        let label = labels[index];
        if !area.view.contains(label.anchor) {
            continue;
        }
        let spot = Spot {
            label,
            free,
            blocked: &area.blocked,
            taken: &taken,
            gap_px,
        };
        if let Some(centre) = spot.find(middle) {
            let rect = Rect::from_center_size(centre, label.size);
            taken.push(rect.inflate(gap_px));
            placed[index] = Some(Placed {
                min: rect.min,
                offset: centre - label.anchor,
            });
        }
    }
    placed
}

/// The end of the leader line on the chip: the point of `chip` nearest to `anchor`.
pub(crate) fn leader_end(anchor: Vec2, chip: Rect) -> Vec2 {
    anchor.clamp(chip.min, chip.max)
}

/// The search for one chip's centre.
struct Spot<'a> {
    label: FanLabel,
    free: Rect,
    blocked: &'a [Rect],
    taken: &'a [Rect],
    gap_px: f32,
}

impl Spot<'_> {
    fn find(&self, middle: Vec2) -> Option<Vec2> {
        self.where_it_was()
            .or_else(|| Some(self.above()).filter(|&centre| self.fits(centre)))
            .or_else(|| self.along_the_ray(middle))
            .or_else(|| self.nearest_free())
    }

    /// The last offset, the same offset pushed back into the picture, or the last screen spot,
    /// while it stays within the travel cap: a chip the fallback took further keeps looking.
    fn where_it_was(&self) -> Option<Vec2> {
        let last = self.label.last?;
        let anchor = self.label.anchor;
        let followed = anchor + last.offset;
        let stayed = last.min + self.label.size / 2.0;
        [followed, self.clamped(followed), stayed]
            .into_iter()
            .filter(|&centre| centre.distance(anchor) <= TRAVEL_CAP_PX)
            .find(|&centre| self.fits(centre))
    }

    /// Just above the anchor, the gap and the dot between them.
    fn above(&self) -> Vec2 {
        let lift = self.label.size.y / 2.0 + self.gap_px + DOT_PX;
        self.label.anchor - Vec2::Y * lift
    }

    fn along_the_ray(&self, middle: Vec2) -> Option<Vec2> {
        let outward = (self.label.anchor - middle)
            .try_normalize()
            .unwrap_or(-Vec2::Y);
        let steps = (TRAVEL_CAP_PX / STEP_PX) as u32;
        (1..=steps)
            .map(|step| self.clamped(self.above() + outward * (step as f32 * STEP_PX)))
            .filter(|&centre| centre.distance(self.label.anchor) <= TRAVEL_CAP_PX)
            .find(|&centre| self.fits(centre))
    }

    fn nearest_free(&self) -> Option<Vec2> {
        let half = self.label.size / 2.0;
        let low = self.free.min + half;
        let high = self.free.max - half;
        if low.cmpgt(high).any() {
            return None;
        }
        let columns = ((high.x - low.x) / STEP_PX) as u32;
        let rows = ((high.y - low.y) / STEP_PX) as u32;
        // Keep the first equally close fit in row order, as in the stable distance sort.
        // A whole row can be skipped once its vertical distance alone is too large.
        let mut nearest = None;
        let mut best = f32::INFINITY;
        for row in 0..=rows {
            let y = low.y + row as f32 * STEP_PX;
            let dy = y - self.label.anchor.y;
            if dy * dy >= best {
                continue;
            }
            for col in 0..=columns {
                let centre = Vec2::new(low.x + col as f32 * STEP_PX, y);
                let distance = centre.distance_squared(self.label.anchor);
                if distance < best && self.fits(centre) {
                    nearest = Some(centre);
                    best = distance;
                }
            }
        }
        nearest
    }

    /// The nearest centre whose chip lies inside the free area.
    fn clamped(&self, centre: Vec2) -> Vec2 {
        let half = self.label.size / 2.0;
        centre.clamp(
            self.free.min + half,
            (self.free.max - half).max(self.free.min + half),
        )
    }

    fn fits(&self, centre: Vec2) -> bool {
        let rect = Rect::from_center_size(centre, self.label.size);
        inside(rect, self.free)
            && !self.covers_own_dot(rect)
            && !self.blocked.iter().any(|other| overlaps(rect, *other))
            && !self.taken.iter().any(|other| overlaps(rect, *other))
    }

    fn covers_own_dot(&self, rect: Rect) -> bool {
        overlaps(
            rect.inflate(self.gap_px),
            Rect::from_center_size(self.label.anchor, Vec2::splat(DOT_PX)),
        )
    }
}

/// The middle of the anchors in the picture, or of the picture when none is.
fn middle_of(labels: &[FanLabel], view: Rect) -> Vec2 {
    let mut sum = Vec2::ZERO;
    let mut count = 0;
    for label in labels {
        if view.contains(label.anchor) {
            sum += label.anchor;
            count += 1;
        }
    }
    if count == 0 {
        view.center()
    } else {
        sum / count as f32
    }
}

/// Nearest the middle first; equal distances keep input order.
fn placing_order(labels: &[FanLabel], middle: Vec2) -> Vec<usize> {
    let mut order: Vec<usize> = (0..labels.len()).collect();
    order.sort_by(|&a, &b| by_distance(labels[a].anchor, labels[b].anchor, middle).then(a.cmp(&b)));
    order
}

fn by_distance(a: Vec2, b: Vec2, from: Vec2) -> Ordering {
    a.distance_squared(from)
        .total_cmp(&b.distance_squared(from))
}

fn shrink(rect: Rect, margin: f32) -> Rect {
    let inner = rect.inflate(-margin);
    if inner.is_empty() { rect } else { inner }
}

fn inside(rect: Rect, outer: Rect) -> bool {
    rect.min.cmpge(outer.min).all() && rect.max.cmple(outer.max).all()
}

/// Open rectangles: shared edges do not overlap.
fn overlaps(a: Rect, b: Rect) -> bool {
    a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
}

#[cfg(test)]
mod tests {
    //! The fixture is the installed city at `f9e6b62`'s name modules: roof middles from
    //! `threshold/placement.json` bounds, Plot court middles from `table_city.ron`, the camera
    //! focus at the Table start (0, 200) on the measured floor. The window rectangles follow the
    //! 1280x720 walk pictures of live Home and the Rock City preview. Chip widths take 7 px a
    //! character plus padding. The same cases run on a Python mirror of `fan` while developing.

    use bevy::math::Vec3;

    use super::*;

    const GAP_PX: f32 = 4.0;
    const ROOT_M: f32 = 1600.0;
    const FOCUS: Vec3 = Vec3::new(0.0, 1619.95, 200.0);
    const SIZES: [Vec2; 2] = [Vec2::new(1280.0, 720.0), Vec2::new(1920.0, 1080.0)];

    /// Name, east, up, south in metres.
    const NAMES: [(&str, f32, f32, f32); 13] = [
        ("Weigh House", 8.7, 1741.9, -108.8),
        ("The Cradle", 270.8, 1640.5, 72.2),
        ("Tally Wall", -62.0, 1636.0, 141.0),
        ("Library", -62.0, 1716.0, 141.0),
        ("Vault", 202.9, 1646.5, -176.2),
        ("Bench 1 hall", -141.0, 1627.2, 279.2),
        ("Bench 2 hall", -263.5, 1629.2, 234.8),
        ("Tree wall", 283.0, 1634.5, 222.3),
        ("Covenant lamp", -36.0, 1643.8, 250.0),
        ("Watch Stair", 420.5, 1644.8, -240.5),
        ("Plot 1", -309.0, 1601.6, -241.0),
        ("Plot 2", -251.0, 1601.6, -241.0),
        ("Ember Shelf", -56.0, 1617.0, 144.0),
    ];

    #[derive(Clone, Copy, Debug)]
    struct Pose {
        distance_m: f32,
        pitch_deg: f32,
        focus: Vec3,
    }

    const fn pose(distance_m: f32, pitch_deg: f32) -> Pose {
        Pose {
            distance_m,
            pitch_deg,
            focus: FOCUS,
        }
    }

    const OPENING: Pose = pose(970.0, 60.0);
    const TOP_DOWN: Pose = pose(970.0, 86.0);
    const POSES: [Pose; 5] = [
        OPENING,
        TOP_DOWN,
        pose(970.0, 12.0),
        pose(222.0, 60.0),
        pose(2400.0, 60.0),
    ];

    #[derive(Clone, Copy, Debug)]
    enum Windows {
        LiveHome,
        Preview,
    }

    /// The camera of the Table at yaw zero: south of the focus, looking north and down.
    fn project(pose: Pose, view: Vec2, point: Vec3) -> Vec2 {
        let pitch = pose.pitch_deg.to_radians();
        let eye = pose.focus + Vec3::new(0.0, pitch.sin(), pitch.cos()) * pose.distance_m;
        let forward = (pose.focus - eye).normalize();
        let right = Vec3::X;
        let up = right.cross(forward);
        let along = point - eye;
        let depth = along.dot(forward);
        if depth <= 0.1 {
            return Vec2::splat(-1.0e6);
        }
        let scale = view.y / 2.0 / (22.5_f32.to_radians().tan() * depth);
        Vec2::new(
            view.x / 2.0 + along.dot(right) * scale,
            view.y / 2.0 - along.dot(up) * scale,
        )
    }

    fn windows(windows: Windows, view: Vec2) -> Vec<Rect> {
        let (w, h) = (view.x, view.y);
        let rects = match windows {
            Windows::Preview => vec![
                (16.0, 16.0, 290.0, 90.0),
                ((w - 272.0) / 2.0, 16.0, (w + 272.0) / 2.0, 62.0),
            ],
            Windows::LiveHome => vec![
                (16.0, 16.0, 236.0, 86.0),
                (246.0, 16.0, 348.0, 62.0),
                (16.0, 92.0, 176.0, h - 8.0),
                (186.0, 92.0, 286.0, 138.0),
                ((w - 368.0) / 2.0, 16.0, (w + 368.0) / 2.0, 50.0),
                ((w - 272.0) / 2.0, 56.0, (w + 272.0) / 2.0, 98.0),
                (w - 222.0, 26.0, w - 16.0, 190.0),
                (w - 580.0, h - 42.0, w - 16.0, h - 16.0),
            ],
        };
        rects
            .into_iter()
            .map(|(x0, y0, x1, y1)| Rect::new(x0, y0, x1, y1).inflate(GAP_PX))
            .collect()
    }

    fn chip(text: &str) -> Vec2 {
        Vec2::new(text.len() as f32 * 7.0 + 22.0, 25.6)
    }

    fn labels(names: &[(&str, f32, f32, f32)], pose: Pose, view: Vec2) -> Vec<FanLabel> {
        names
            .iter()
            .map(|&(text, east, up, south)| FanLabel {
                anchor: project(pose, view, Vec3::new(east, up, south)),
                size: chip(text),
                last: None,
            })
            .collect()
    }

    fn area(set: Windows, view: Vec2) -> FanArea {
        FanArea {
            view: Rect::from_corners(Vec2::ZERO, view),
            blocked: windows(set, view),
        }
    }

    /// Every pose, size and window set of the fixture.
    fn cases() -> impl Iterator<Item = (Pose, Vec2, Windows)> {
        POSES.into_iter().flat_map(|pose| {
            SIZES.into_iter().flat_map(move |view| {
                [Windows::LiveHome, Windows::Preview]
                    .into_iter()
                    .map(move |set| (pose, view, set))
            })
        })
    }

    fn laid_out(pose: Pose, view: Vec2, set: Windows) -> (Vec<FanLabel>, Vec<Option<Placed>>) {
        let labels = labels(&NAMES, pose, view);
        let placed = fan(&labels, &area(set, view), GAP_PX);
        (labels, placed)
    }

    fn boxes(labels: &[FanLabel], placed: &[Option<Placed>]) -> Vec<(usize, Rect)> {
        placed
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.map(|p| (i, p.rect(labels[i].size))))
            .collect()
    }

    fn assert_clear(labels: &[FanLabel], placed: &[Option<Placed>], area: &FanArea, case: &str) {
        let boxes = boxes(labels, placed);
        for (n, &(i, a)) in boxes.iter().enumerate() {
            assert!(
                !area.blocked.iter().any(|w| overlaps(a, *w)),
                "{case}: {} on a window",
                NAMES[i % NAMES.len()].0
            );
            for &(j, b) in &boxes[n + 1..] {
                assert!(
                    !overlaps(a.inflate(GAP_PX), b),
                    "{case}: chips {i} and {j} touch"
                );
            }
        }
    }

    fn crosses(a: (Vec2, Vec2), b: (Vec2, Vec2)) -> bool {
        let side = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p).signum();
        let strict = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p).abs() > 1.0e-3;
        strict(a.0, a.1, b.0)
            && strict(a.0, a.1, b.1)
            && strict(b.0, b.1, a.0)
            && strict(b.0, b.1, a.1)
            && side(a.0, a.1, b.0) != side(a.0, a.1, b.1)
            && side(b.0, b.1, a.0) != side(b.0, b.1, a.1)
    }

    #[test]
    fn every_name_in_the_picture_is_shown() {
        for (pose, view, set) in cases() {
            let (labels, placed) = laid_out(pose, view, set);
            for (label, (spot, name)) in labels.iter().zip(placed.iter().zip(NAMES)) {
                let inside = Rect::from_corners(Vec2::ZERO, view).contains(label.anchor);
                assert_eq!(
                    spot.is_some(),
                    inside,
                    "{pose:?} {view} {set:?}: {}",
                    name.0
                );
            }
        }
    }

    #[test]
    fn no_chip_touches_another_chip_or_a_window() {
        for (pose, view, set) in cases() {
            let (labels, placed) = laid_out(pose, view, set);
            let area = area(set, view);
            assert_clear(&labels, &placed, &area, &format!("{pose:?} {view} {set:?}"));
            for (label, spot) in labels.iter().zip(&placed) {
                if let Some(spot) = spot {
                    assert!(inside(
                        spot.rect(label.size),
                        shrink(area.view, EDGE_MARGIN_PX)
                    ));
                }
            }
        }
    }

    #[test]
    fn no_overlap_after_switching_to_top_down() {
        for view in SIZES.into_iter().chain([Vec2::new(720.0, 400.0)]) {
            for set in [Windows::LiveHome, Windows::Preview] {
                let (_, opening) = laid_out(OPENING, view, set);
                let mut labels = labels(&NAMES, TOP_DOWN, view);
                for (label, last) in labels.iter_mut().zip(&opening) {
                    label.last = *last;
                }
                let area = area(set, view);
                let placed = fan(&labels, &area, GAP_PX);
                let in_view = labels
                    .iter()
                    .filter(|l| area.view.contains(l.anchor))
                    .count();
                assert_eq!(placed.iter().flatten().count(), in_view, "{view} {set:?}");
                assert_clear(&labels, &placed, &area, &format!("top-down {view} {set:?}"));
            }
        }
    }

    #[test]
    fn each_line_ends_on_its_own_building() {
        for (pose, view, set) in cases() {
            let (labels, placed) = laid_out(pose, view, set);
            for (label, spot) in labels.iter().zip(&placed) {
                let Some(spot) = spot else { continue };
                let chip = spot.rect(label.size);
                assert!((label.anchor + spot.offset).distance(chip.center()) < 1.0e-3);
                let end = leader_end(label.anchor, chip);
                let on_edge = [chip.min.x, chip.max.x].contains(&end.x)
                    || [chip.min.y, chip.max.y].contains(&end.y);
                assert!(
                    on_edge,
                    "{pose:?} {view} {set:?}: line ends inside its chip"
                );
            }
        }
    }

    #[test]
    fn lines_do_not_cross() {
        for (pose, view, set) in cases() {
            let (labels, placed) = laid_out(pose, view, set);
            let lines: Vec<_> = boxes(&labels, &placed)
                .into_iter()
                .map(|(i, chip)| (labels[i].anchor, leader_end(labels[i].anchor, chip)))
                .collect();
            for (n, a) in lines.iter().enumerate() {
                for b in &lines[n + 1..] {
                    assert!(
                        !crosses(*a, *b),
                        "{pose:?} {view} {set:?}: {a:?} crosses {b:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_small_camera_move_keeps_every_chip_in_place() {
        let shift = Vec2::new(1.5, -1.0);
        for (pose, view, set) in cases() {
            let (mut labels, placed) = laid_out(pose, view, set);
            for (label, last) in labels.iter_mut().zip(&placed) {
                label.anchor += shift;
                label.last = *last;
            }
            let moved = fan(&labels, &area(set, view), GAP_PX);
            for (before, after) in placed.iter().zip(&moved) {
                if let (Some(before), Some(after)) = (before, after) {
                    let step = (after.min - before.min).abs();
                    assert!(
                        step.cmple(shift.abs() + 1.0e-3).all(),
                        "{pose:?} {view} {set:?}: {before:?} -> {after:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_chip_keeps_its_last_offset_while_that_spot_is_free() {
        let view = SIZES[0];
        let set = Windows::Preview;
        let mut labels = labels(&NAMES[..1], OPENING, view);
        let offset = Vec2::new(60.0, 40.0);
        let min = labels[0].anchor + offset - labels[0].size / 2.0;
        labels[0].last = Some(Placed { min, offset });
        let placed = fan(&labels, &area(set, view), GAP_PX);
        assert_eq!(placed[0], Some(Placed { min, offset }));
    }

    #[test]
    fn a_last_spot_past_the_cap_is_not_kept() {
        let view = SIZES[0];
        let mut labels = labels(&NAMES[..1], OPENING, view);
        let offset = Vec2::new(TRAVEL_CAP_PX + STEP_PX, 0.0);
        let min = labels[0].anchor + offset - labels[0].size / 2.0;
        labels[0].last = Some(Placed { min, offset });
        let placed = fan(&labels, &area(Windows::Preview, view), GAP_PX);
        let spot = placed[0].expect("a free view has room near the anchor");
        assert!(spot.offset.length() <= TRAVEL_CAP_PX, "{spot:?}");
    }

    #[test]
    fn an_anchor_outside_the_view_has_no_chip() {
        let label = FanLabel {
            anchor: Vec2::new(-5.0, 100.0),
            size: chip("Vault"),
            last: None,
        };
        assert_eq!(
            fan(&[label], &area(Windows::Preview, SIZES[0]), GAP_PX),
            vec![None]
        );
    }

    #[test]
    fn two_names_on_one_anchor_both_show_in_input_order() {
        let anchor = Vec2::new(640.0, 400.0);
        let labels = ["Tally Wall", "Library"].map(|text| FanLabel {
            anchor,
            size: chip(text),
            last: None,
        });
        let placed = fan(&labels, &area(Windows::Preview, SIZES[0]), GAP_PX);
        let first = placed[0].expect("the first name shows");
        assert!(placed[1].is_some(), "the second name shows");
        assert_eq!(first.offset.x, 0.0, "the first name takes the spot above");
        assert!(first.offset.y < 0.0);
    }

    #[test]
    fn a_grid_search_keeps_the_stable_order_of_equal_distance_fits() {
        let free = Rect::from_corners(Vec2::ZERO, Vec2::new(280., 160.));
        let blocked = [Rect::from_corners(Vec2::splat(35.), Vec2::new(180., 95.))];
        let taken = [Rect::from_corners(
            Vec2::new(192., 40.),
            Vec2::new(256., 120.),
        )];
        let size = Vec2::new(40., 16.);
        let low = free.min + size * 0.5;
        for row in 0..=11 {
            for col in 0..=19 {
                let anchor = Vec2::new(col as f32 * 14., row as f32 * 14.);
                let spot = Spot {
                    label: FanLabel {
                        anchor,
                        size,
                        last: None,
                    },
                    free,
                    blocked: &blocked,
                    taken: &taken,
                    gap_px: GAP_PX,
                };
                let mut candidates: Vec<_> = (0..=18)
                    .flat_map(|row| {
                        (0..=30).map(move |col| low + Vec2::new(col as f32, row as f32) * STEP_PX)
                    })
                    .collect();
                candidates.sort_by(|a, b| by_distance(*a, *b, anchor));
                let expected = candidates.into_iter().find(|&centre| spot.fits(centre));
                assert_eq!(spot.nearest_free(), expected, "anchor {anchor:?}");
            }
        }
    }

    #[test]
    fn a_blocked_ray_falls_back_to_the_nearest_free_spot() {
        let view = Vec2::new(720.0, 400.0);
        for pose in POSES {
            let labels = labels(&NAMES, pose, view);
            let area = area(Windows::LiveHome, view);
            let placed = fan(&labels, &area, GAP_PX);
            let in_view = labels
                .iter()
                .filter(|l| area.view.contains(l.anchor))
                .count();
            assert_eq!(placed.iter().flatten().count(), in_view, "{pose:?}");
            assert_clear(&labels, &placed, &area, &format!("{pose:?} 720x400"));
        }
    }

    #[test]
    fn a_full_area_places_nothing_and_does_not_loop() {
        let view = SIZES[0];
        let area = FanArea {
            view: Rect::from_corners(Vec2::ZERO, view),
            blocked: vec![Rect::from_corners(Vec2::ZERO, view)],
        };
        let placed = fan(&labels(&NAMES, OPENING, view), &area, GAP_PX);
        assert!(placed.iter().all(Option::is_none));
    }

    #[test]
    fn a_chip_never_covers_its_own_dot() {
        for (pose, view, set) in cases() {
            let (labels, placed) = laid_out(pose, view, set);
            for (label, spot) in labels.iter().zip(&placed) {
                let Some(spot) = spot else { continue };
                let dot = Rect::from_center_size(label.anchor, Vec2::splat(DOT_PX));
                assert!(!overlaps(spot.rect(label.size).inflate(GAP_PX), dot));
            }
        }
    }

    #[test]
    fn every_fixture_chip_stays_within_the_cap() {
        for (pose, view, set) in cases() {
            let (_, placed) = laid_out(pose, view, set);
            for spot in placed.iter().flatten() {
                assert!(
                    spot.offset.length() <= TRAVEL_CAP_PX,
                    "{pose:?} {view} {set:?}: {}",
                    spot.offset.length()
                );
            }
        }
    }

    #[test]
    fn the_nine_plaque_names_all_show_at_40_m() {
        let plaques: Vec<_> = (0..9)
            .map(|i| ("Fall name 0", -71.0, ROOT_M + 33.0 - 2.0 * i as f32, 194.0))
            .collect();
        let close = Pose {
            distance_m: 40.0,
            pitch_deg: 60.0,
            focus: Vec3::new(-71.0, ROOT_M + 25.0, 194.0),
        };
        let view = SIZES[0];
        let labels = labels(&plaques, close, view);
        let area = area(Windows::LiveHome, view);
        let placed = fan(&labels, &area, GAP_PX);
        assert_eq!(placed.iter().flatten().count(), 9);
        assert_clear(&labels, &placed, &area, "plaques at 40 m");
    }
}

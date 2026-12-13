//! Finite deck support geometry for ragdoll collision proxies.
//!
//! Use `convert::section_slab` for the render mesh dimensions and the caller's
//! rendered section root for the pose.

use std::collections::BTreeMap;

use af_sim::{
    SectionId,
    map::{Island, Section, SectionState},
};
use bevy::{
    math::{Quat, Vec2, Vec3, Vec3Swizzles},
    prelude::Transform,
};

use crate::convert::{Slab, section_slab};

/// One finite deck plate in rendered world space.
///
/// The section root sits at the centre of the top face. The solid plate hangs
/// below local Y = 0, so the top face stays aligned through lean and descent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DeckSlab {
    pub(crate) section: SectionId,
    origin: Vec3,
    rotation: Quat,
    /// Half extents of the plate along its own axes: width, thickness, depth.
    half: Vec3,
}

/// A match's current deck geometry, shared by every active fall and frozen pose.
#[derive(Default)]
pub(crate) struct DeckSlabRegistry {
    slabs: BTreeMap<SectionId, DeckSlab>,
}

impl DeckSlabRegistry {
    /// Replace the snapshot with the current unscaled section roots. Missing,
    /// gone and invalid sections drop out. The first valid slab for an ID wins.
    pub(crate) fn refresh<'a>(
        &mut self,
        poses: impl IntoIterator<Item = (&'a Island, &'a Section, &'a Transform)>,
    ) {
        self.slabs =
            unique_slabs(poses.into_iter().filter_map(|(island, section, root)| {
                DeckSlab::for_section(island, section, root)
            }));
    }

    /// Resolve a frozen pose's original support even outside every active sweep.
    pub(crate) fn get(&self, section: SectionId) -> Option<&DeckSlab> {
        self.slabs.get(&section)
    }

    /// Return one proxy slab per section reached by any active fall, in ID order.
    pub(crate) fn slabs_in_reach(&self, reaches: &[SweptReach]) -> Vec<DeckSlab> {
        self.slabs
            .values()
            .filter(|slab| {
                reaches
                    .iter()
                    .any(|reach| reach.is_valid() && reach.touches(slab))
            })
            .copied()
            .collect()
    }

    /// Drop all supports on match reset.
    pub(crate) fn clear(&mut self) {
        self.slabs.clear();
    }
}

/// A world-space segment with a conservative margin in the slab's local axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SweptReach {
    pub(crate) from: Vec3,
    pub(crate) to: Vec3,
    pub(crate) margin: f32,
}

impl DeckSlab {
    /// Build a live plate from its unscaled rendered root. Falling sections
    /// keep their plate until their state becomes `Gone`.
    pub(crate) fn for_section(
        island: &Island,
        section: &Section,
        root: &Transform,
    ) -> Option<Self> {
        if section.island != island.id || section.state == SectionState::Gone {
            return None;
        }
        Self::new(section.id, &section_slab(island, section), root)
    }

    fn new(section: SectionId, slab: &Slab, root: &Transform) -> Option<Self> {
        let half = Vec3::from(slab.size) * 0.5;
        (half.is_finite()
            && half.min_element() > 0.0
            && root.translation.is_finite()
            && root.rotation.is_normalized()
            && root.scale == Vec3::ONE)
            .then_some(Self {
                section,
                origin: root.translation,
                rotation: root.rotation,
                half,
            })
    }

    /// Half extents for a box collider proxy, in the plate's own axes.
    pub(crate) fn half_extents(&self) -> Vec3 {
        self.half
    }

    /// Pose of the solid plate's centre, for a box collider proxy of `half_extents`.
    pub(crate) fn body_pose(&self) -> Transform {
        let centre = self.origin + self.rotation * Vec3::new(0.0, -self.half.y, 0.0);
        Transform::from_translation(centre).with_rotation(self.rotation)
    }

    /// Average world-space velocity (m/s) over two consecutive rendered slab poses.
    /// `local_slot` is the current sole position on the slab and `accepted_travel`
    /// is its accepted displacement over the same interval, both in slab X/Z metres.
    /// Pass `Some(Vec2::ZERO)` for a stationary slot and `None` when a teleport or
    /// other discontinuity invalidates the interval. Use world poses before any
    /// camera-relative projection. Invalid intervals and support changes yield zero.
    pub(crate) fn inherited_velocity_at(
        &self,
        previous: &Self,
        local_slot: Vec2,
        accepted_travel: Option<Vec2>,
        seconds: f32,
    ) -> Vec3 {
        let Some(travel) = accepted_travel else {
            return Vec3::ZERO;
        };
        if self.section != previous.section || !seconds.is_finite() || seconds <= 0.0 {
            return Vec3::ZERO;
        }

        let slot = Vec3::new(local_slot.x, 0.0, local_slot.y);
        let travel = Vec3::new(travel.x, 0.0, travel.y);
        // Difference the two world positions in parts to keep small local
        // displacements from rounding away at a large world origin. The previous
        // offset is the current local slot minus travel, rotated by the old pose.
        let translation = self.origin - previous.origin;
        let rotation = self.rotation * slot - previous.rotation * slot;
        let displacement = translation + rotation + previous.rotation * travel;
        let velocity = displacement / seconds;
        if velocity.is_finite() {
            velocity
        } else {
            Vec3::ZERO
        }
    }

    /// Intersect a world vertical line with the finite, upward-facing top.
    pub(crate) fn top_height(&self, x: f32, z: f32) -> Option<f32> {
        // Use the same local ray projection as DeckSurface::height_at.
        let inverse = self.rotation.inverse();
        let down = inverse * Vec3::NEG_Y;
        if down.y >= 0.0 {
            return None;
        }
        let start = inverse * Vec3::new(x - self.origin.x, 0.0, z - self.origin.z);
        let distance = -start.y / down.y;
        let local = (start + down * distance).xz();
        let height = self.origin.y - distance;
        let half = self.half.xz() + self.projection_roundoff();
        (height.is_finite() && local.abs().cmple(half).all()).then_some(height)
    }

    /// Identify a reported top contact only within this slab's finite footprint.
    pub(crate) fn top_section_at(&self, x: f32, z: f32) -> Option<SectionId> {
        self.top_height(x, z).map(|_| self.section)
    }

    fn projection_roundoff(&self) -> f32 {
        if self.rotation == Quat::IDENTITY {
            return 0.0;
        }
        // A rendered rim point can round outward when projected back into slab space.
        let scale = self.origin.abs().max(self.half).max_element();
        2.0 * f32::EPSILON * scale
    }
}

impl SweptReach {
    fn is_valid(&self) -> bool {
        self.from.is_finite()
            && self.to.is_finite()
            && self.margin.is_finite()
            && self.margin >= 0.0
    }

    fn touches(&self, slab: &DeckSlab) -> bool {
        // Clip the whole segment against the solid in its local frame. Both
        // endpoints can lie outside when a fast sweep crosses the plate.
        let inverse = slab.rotation.inverse();
        let local = |point: Vec3| inverse * (point - slab.origin);
        let margin = Vec3::splat(self.margin + slab.projection_roundoff());
        let min = Vec3::new(-slab.half.x, -2.0 * slab.half.y, -slab.half.z) - margin;
        let max = Vec3::new(slab.half.x, 0.0, slab.half.z) + margin;
        segment_meets_box(local(self.from), local(self.to), min, max)
    }
}

/// The distinct slabs the sweep can reach, in section ID order. The first
/// supplied pose for each ID is authoritative, even if it is out of reach.
pub(crate) fn slabs_in_reach(
    candidates: impl IntoIterator<Item = DeckSlab>,
    reach: &SweptReach,
) -> Vec<DeckSlab> {
    if !reach.is_valid() {
        return Vec::new();
    }

    unique_slabs(candidates)
        .into_values()
        .filter(|slab| reach.touches(slab))
        .collect()
}

fn unique_slabs(candidates: impl IntoIterator<Item = DeckSlab>) -> BTreeMap<SectionId, DeckSlab> {
    let mut unique = BTreeMap::new();
    for slab in candidates {
        unique.entry(slab.section).or_insert(slab);
    }
    unique
}

// Slab method: clip the segment's parameter span against each axis pair.
fn segment_meets_box(from: Vec3, to: Vec3, min: Vec3, max: Vec3) -> bool {
    let delta = to - from;
    let mut span = (0.0_f32, 1.0_f32);
    (0..3).all(|axis| clip_axis(from[axis], delta[axis], min[axis], max[axis], &mut span))
}

fn clip_axis(start: f32, delta: f32, lo: f32, hi: f32, span: &mut (f32, f32)) -> bool {
    if delta == 0.0 {
        return (lo..=hi).contains(&start);
    }
    let (a, b) = ((lo - start) / delta, (hi - start) / delta);
    span.0 = span.0.max(a.min(b));
    span.1 = span.1.min(a.max(b));
    span.0 <= span.1
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{
        convert::{lean_rad, metres},
        pick::DeckSurface,
        soldier_retirement::{Action, Decision, Ending, Phase, Retirement, Signals},
    };
    use af_sim::{
        Sim,
        data::GameData,
        trace::{MatchSetup, Scenario},
    };

    // The Sink's north and south sections: 150 by 76 m and 150 by 74 m, flush at z = 206 m, with
    // the deck surface at 340 m.
    const NORTH: usize = 12;
    const SOUTH: usize = 13;

    fn match_start() -> Sim {
        Sim::new(
            GameData::builtin(),
            &MatchSetup {
                seed: 1,
                scenario: Scenario::default(),
            },
        )
        .unwrap()
    }

    fn slab_of(sim: &Sim, index: usize) -> Slab {
        let section = &sim.sections()[index];
        section_slab(&sim.islands()[usize::from(section.island.0)], section)
    }

    fn rest_root(slab: &Slab) -> Transform {
        // Same placement as scene::spawn_sections.
        let [x, y, z] = slab.centre;
        Transform::from_xyz(x, y + slab.size[1] / 2.0, z)
    }

    fn at_rest(sim: &Sim, index: usize) -> DeckSlab {
        let section = &sim.sections()[index];
        let island = &sim.islands()[usize::from(section.island.0)];
        let root = rest_root(&section_slab(island, section));
        DeckSlab::for_section(island, section, &root).unwrap()
    }

    /// Lean as sync renders a section that lost one pillar.
    fn leaning(sim: &Sim, index: usize) -> DeckSlab {
        let section = &sim.sections()[index];
        let island = &sim.islands()[usize::from(section.island.0)];
        let mut root = rest_root(&section_slab(island, section));
        root.rotation = Quat::from_rotation_x(lean_rad(section.half, 1, 3_000));
        DeckSlab::for_section(island, section, &root).unwrap()
    }

    fn moved(slab: &Slab, id: u8, by: Vec3) -> DeckSlab {
        let mut root = rest_root(slab);
        root.translation += by;
        DeckSlab::new(SectionId(id), slab, &root).unwrap()
    }

    fn sweep(from: [f32; 3], to: [f32; 3], margin: f32) -> SweptReach {
        SweptReach {
            from: Vec3::from(from),
            to: Vec3::from(to),
            margin,
        }
    }

    fn sections_in(decks: &[DeckSlab], reach: &SweptReach) -> Vec<SectionId> {
        slabs_in_reach(decks.iter().copied(), reach)
            .into_iter()
            .map(|slab| slab.section)
            .collect()
    }

    fn proxy_top_corners(deck: &DeckSlab) -> [Vec3; 4] {
        let pose = deck.body_pose();
        let half = deck.half_extents();
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, z)| pose.transform_point(Vec3::new(x * half.x, half.y, z * half.z)))
    }

    #[test]
    fn soldiers_surfaces_stationary_slot_inherits_translation_and_offset_turn() {
        let previous = at_rest(&match_start(), SOUTH);
        let current = DeckSlab {
            origin: previous.origin + Vec3::new(3.0, -2.0, 1.0),
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            ..previous
        };
        let stationary = Some(Vec2::ZERO);
        let offset = Vec2::new(4.0, 2.0);

        assert_eq!(
            previous.inherited_velocity_at(&previous, offset, stationary, 0.5),
            Vec3::ZERO
        );
        assert_eq!(
            current.inherited_velocity_at(&previous, Vec2::ZERO, stationary, 0.5),
            Vec3::new(6.0, -4.0, 2.0)
        );
        // The quarter turn takes local (4, 2) to world offset (2, 0, -4).
        let offset_velocity = current.inherited_velocity_at(&previous, offset, stationary, 0.5);
        assert!(offset_velocity.abs_diff_eq(Vec3::new(2.0, -4.0, -10.0), 1e-5));
    }

    #[test]
    fn soldiers_surfaces_moving_slot_inherits_accepted_travel_once() {
        let previous = at_rest(&match_start(), SOUTH);
        let current = DeckSlab {
            origin: previous.origin + Vec3::new(3.0, -2.0, 1.0),
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            ..previous
        };
        let offset = Vec2::new(4.0, 2.0);
        let travel = Some(Vec2::new(1.0, -1.0));

        // The previous offset was (3, 0, 3) and the turned offset is (2, 0, -4).
        let combined = current.inherited_velocity_at(&previous, offset, travel, 0.5);
        assert!(combined.abs_diff_eq(Vec3::new(4.0, -4.0, -12.0), 1e-5));

        // On an already turned deck, only the step contributes to velocity.
        let local_only = current.inherited_velocity_at(&current, offset, travel, 0.5);
        assert!(local_only.abs_diff_eq(Vec3::new(-2.0, 0.0, -2.0), 1e-5));
    }

    #[test]
    fn soldiers_surfaces_inheritance_rejects_invalid_duration_or_nonfinite_motion() {
        let deck = at_rest(&match_start(), SOUTH);
        let offset = Vec2::new(4.0, 2.0);
        let travel = Some(Vec2::new(8.0, 0.0));
        for seconds in [0.0, -0.5, f32::NAN, f32::INFINITY, f32::MIN_POSITIVE] {
            assert_eq!(
                deck.inherited_velocity_at(&deck, offset, travel, seconds),
                Vec3::ZERO,
                "duration: {seconds}"
            );
        }
        for (offset, travel) in [
            (Vec2::NAN, travel),
            (offset, Some(Vec2::splat(f32::INFINITY))),
        ] {
            assert_eq!(
                deck.inherited_velocity_at(&deck, offset, travel, 0.5),
                Vec3::ZERO
            );
        }
    }

    #[test]
    fn soldiers_surfaces_inheritance_resets_on_support_change_and_discontinuity() {
        let sim = match_start();
        let (north, south) = (at_rest(&sim, NORTH), at_rest(&sim, SOUTH));
        let offset = Vec2::new(4.0, 2.0);
        let travel = Some(Vec2::X * 0.25);
        assert_eq!(
            south.inherited_velocity_at(&north, offset, travel, 0.05),
            Vec3::ZERO
        );

        let relocated = DeckSlab {
            origin: south.origin + Vec3::splat(1_000.0),
            ..south
        };
        assert_eq!(
            relocated.inherited_velocity_at(&south, offset, None, 0.05),
            Vec3::ZERO
        );
        let descended = DeckSlab {
            origin: relocated.origin - Vec3::Y * 0.25,
            ..relocated
        };
        assert_eq!(
            descended.inherited_velocity_at(&relocated, offset, travel, 0.05),
            Vec3::new(5.0, -5.0, 0.0)
        );
    }

    #[test]
    fn soldiers_surfaces_rest_proxies_match_every_section_slab() {
        let sim = match_start();
        for (index, section) in sim.sections().iter().enumerate() {
            let island = &sim.islands()[usize::from(section.island.0)];
            let slab = section_slab(island, section);
            let deck = at_rest(&sim, index);
            let proxy = deck.body_pose();
            let size = deck.half_extents() * 2.0;
            assert_eq!(deck.section, section.id);
            assert!(proxy.translation.abs_diff_eq(Vec3::from(slab.centre), 1e-4));
            assert_eq!(proxy.rotation, Quat::IDENTITY);
            assert!(size.abs_diff_eq(Vec3::from(slab.size), 1e-5));
            for corner in proxy_top_corners(&deck) {
                assert!((corner.y - metres(island.deck_alt)).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn soldiers_surfaces_the_sinks_south_top_face_is_74_by_150_m_at_deck_height() {
        let sim = match_start();
        let south = at_rest(&sim, SOUTH);
        let expected = [
            Vec3::new(-75.0, 340.0, 206.0),
            Vec3::new(75.0, 340.0, 206.0),
            Vec3::new(75.0, 340.0, 280.0),
            Vec3::new(-75.0, 340.0, 280.0),
        ];
        for (corner, expected) in proxy_top_corners(&south).into_iter().zip(expected) {
            assert!(corner.abs_diff_eq(expected, 1e-4), "{expected}");
        }
        let centre = south.top_height(0.0, 243.0).unwrap();
        assert!((centre - 340.0).abs() < 1e-4);
    }

    #[test]
    fn soldiers_surfaces_top_footprint_follows_a_tilted_and_translated_deck() {
        let sim = match_start();
        let section = &sim.sections()[SOUTH];
        let island = &sim.islands()[usize::from(section.island.0)];
        let mut root = rest_root(&section_slab(island, section));
        root.translation += Vec3::new(3.0, -7.0, -2.0);
        root.rotation = Quat::from_rotation_x(3.0_f32.to_radians());
        let deck = DeckSlab::for_section(island, section, &root).unwrap();
        let face = DeckSurface {
            island: island.id,
            centre: Vec2::ZERO,
            half: Vec2::new(75.0, 37.0),
        };

        let local_corners = [(-75.0, -37.0), (75.0, -37.0), (75.0, 37.0), (-75.0, 37.0)];
        let expected = local_corners.map(|(x, z)| root.transform_point(Vec3::new(x, 0.0, z)));
        for (corner, expected) in proxy_top_corners(&deck).into_iter().zip(expected) {
            assert!(corner.abs_diff_eq(expected, 1e-3), "{expected}");
            let height = deck.top_height(expected.x, expected.z).unwrap();
            assert!((height - expected.y).abs() < 1e-3, "{expected}");
        }

        // Heights agree with the picking code that reads the same rendered root.
        let inside = [(3.0, 241.0), (50.0, 260.0), (-60.0, 230.0), (77.9, 241.0)];
        for (x, z) in inside.into_iter().chain([(3.0, 277.8), (3.0, 204.2)]) {
            let mine = deck.top_height(x, z).unwrap();
            let theirs = face.height_at(&root, x, z).unwrap();
            assert!((mine - theirs).abs() < 1e-3, "{x},{z}");
        }
        // The leaning face stops short of both level Z rims. The shifted east rim is x = 78.
        let outside = [(78.0005, 241.0), (-72.1, 241.0), (3.0, 278.0), (3.0, 204.0)];
        for (x, z) in outside {
            assert_eq!(deck.top_height(x, z), None, "{x},{z}");
            assert_eq!(face.height_at(&root, x, z), None, "{x},{z}");
        }

        // An oriented edge still clips the footprint inside its world-axis bounds.
        root.rotation = Quat::from_rotation_y(0.5) * root.rotation;
        let turned = DeckSlab::for_section(island, section, &root).unwrap();
        for (x, z) in local_corners {
            let corner = root.transform_point(Vec3::new(x, 0.0, z));
            let height = turned.top_height(corner.x, corner.z).unwrap();
            assert!((height - corner.y).abs() < 1e-3, "{corner}");
            let point = sweep(corner.to_array(), corner.to_array(), 0.0);
            assert_eq!(slabs_in_reach([turned], &point), [turned]);
        }
        let inside = root.transform_point(Vec3::new(74.9, 0.0, 0.0));
        let outside = root.transform_point(Vec3::new(75.1, 0.0, 0.0));
        assert!(turned.top_height(inside.x, inside.z).is_some());
        assert_eq!(turned.top_height(outside.x, outside.z), None);
    }

    #[test]
    fn soldiers_surfaces_a_flush_seam_has_no_hole_and_keeps_each_section_once() {
        let sim = match_start();
        let (north, south) = (at_rest(&sim, NORTH), at_rest(&sim, SOUTH));
        assert_eq!(north.top_height(0.0, 205.99), Some(340.0));
        assert_eq!(south.top_height(0.0, 205.99), None);
        assert_eq!(north.top_height(0.0, 206.0), Some(340.0));
        assert_eq!(south.top_height(0.0, 206.0), Some(340.0));
        assert_eq!(north.top_height(0.0, 206.01), None);
        assert_eq!(south.top_height(0.0, 206.01), Some(340.0));

        let seam = sweep([0.0, 341.0, 206.0], [0.0, 339.0, 206.0], 0.0);
        assert_eq!(
            slabs_in_reach([south, north, south, north], &seam),
            [north, south]
        );
        assert_eq!(slabs_in_reach([north, south], &seam), [north, south]);
    }

    #[test]
    fn soldiers_surfaces_leaning_neighbours_open_a_gap_with_no_support() {
        let sim = match_start();
        let north = leaning(&sim, NORTH);
        let south = leaning(&sim, SOUTH);
        // Each seam edge draws back about 5 cm and lifts about 2 m.
        assert_eq!(north.top_height(0.0, 206.0), None);
        assert_eq!(south.top_height(0.0, 206.0), None);
        assert!(north.top_height(0.0, 205.9).unwrap() > 341.0);
        assert!(south.top_height(0.0, 206.1).unwrap() > 341.0);

        // A body crossing the gap still finds both plates in its reach.
        let over_gap = sweep([0.0, 345.0, 206.0], [0.0, 338.0, 206.0], 0.5);
        assert_eq!(slabs_in_reach([south, north], &over_gap), [north, south]);
    }

    #[test]
    fn soldiers_surfaces_the_rim_ends_support_and_no_floor_is_invented() {
        let sim = match_start();
        let decks = [at_rest(&sim, NORTH), at_rest(&sim, SOUTH)];
        let top = |x, z| decks.iter().find_map(|deck| deck.top_height(x, z));
        for (x, z) in [(75.0, 150.0), (-75.0, 250.0), (0.0, 130.0), (0.0, 280.0)] {
            assert!(top(x, z).is_some(), "rim {x},{z} is still deck");
        }
        assert!(top(75.0, 280.0).is_some());
        for (x, z) in [
            (75.01, 150.0),
            (-75.01, 250.0),
            (0.0, 129.99),
            (0.0, 280.01),
            (75.01, 280.01),
            (120.0, 205.0),
        ] {
            assert_eq!(top(x, z), None, "{x},{z} is past the rim");
        }
    }

    #[test]
    fn soldiers_surfaces_reach_takes_only_slabs_the_sweep_can_touch() {
        let sim = match_start();
        let (north, south) = (at_rest(&sim, NORTH), at_rest(&sim, SOUTH));
        let far = moved(&slab_of(&sim, NORTH), 99, Vec3::new(1_000.0, 0.0, 0.0));
        let decks = [far, south, north];
        let (n, s, f) = (north.section, south.section, far.section);
        let cases = [
            // Standing over the north plate only.
            ([0.0, 341.0, 150.0], [0.0, 340.2, 150.0], 0.5, vec![n]),
            // Hovering beyond the margin.
            ([0.0, 342.0, 150.0], [0.0, 341.0, 150.0], 0.5, vec![]),
            // Walking across the seam at deck height.
            ([0.0, 340.05, 200.0], [0.0, 340.05, 212.0], 0.1, vec![n, s]),
            // A fast fall through the plate's thickness.
            ([0.0, 345.0, 150.0], [0.0, 330.0, 150.0], 0.0, vec![n]),
            // A fast diagonal crossing over the seam, reaching both plates in one step.
            ([-40.0, 345.0, 150.0], [40.0, 335.0, 270.0], 0.5, vec![n, s]),
            // Past the east rim.
            ([80.0, 340.2, 150.0], [90.0, 340.2, 150.0], 0.5, vec![]),
            // Under the plate.
            ([0.0, 335.0, 150.0], [0.0, 320.0, 150.0], 0.5, vec![]),
            // Over a distant plate, in the same list.
            (
                [1_000.0, 341.0, 150.0],
                [1_000.0, 340.2, 150.0],
                0.5,
                vec![f],
            ),
        ];
        for (from, to, margin, expected) in cases {
            let found = sections_in(&decks, &sweep(from, to, margin));
            assert_eq!(found, expected, "{from:?} to {to:?}");
        }
    }

    #[test]
    fn soldiers_surfaces_reach_uses_only_the_first_pose_for_an_id() {
        let sim = match_start();
        let (north, south) = (at_rest(&sim, NORTH), at_rest(&sim, SOUTH));
        let drop = Vec3::new(0.0, -2.0, 0.0);
        let lowered = moved(&slab_of(&sim, SOUTH), south.section.0, drop);
        assert_eq!(lowered.section, south.section);
        assert_ne!(lowered, south);

        // This sweep passes through both poses of the south plate and misses the north plate.
        let over_south = sweep([0.0, 341.0, 240.0], [0.0, 336.0, 240.0], 1.0);
        let found = slabs_in_reach([south, north, lowered, south], &over_south);
        assert_eq!(found, [south]);
        let found = slabs_in_reach([lowered, south], &over_south);
        assert_eq!(found, [lowered]);

        let over_old_height = sweep([0.0, 341.0, 240.0], [0.0, 339.0, 240.0], 0.0);
        assert!(slabs_in_reach([lowered, south], &over_old_height).is_empty());
    }

    #[test]
    fn soldiers_surfaces_registry_unions_overlapping_sweeps_in_section_order() {
        let sim = match_start();
        let (north, south) = (&sim.sections()[NORTH], &sim.sections()[SOUTH]);
        let island = &sim.islands()[usize::from(south.island.0)];
        let north_root = rest_root(&section_slab(island, north));
        let south_root = rest_root(&section_slab(island, south));
        let duplicate_root = south_root.with_translation(south_root.translation + Vec3::Y * 10.0);
        let mut registry = DeckSlabRegistry::default();
        registry.refresh([
            (island, south, &south_root),
            (island, north, &north_root),
            (island, south, &duplicate_root),
        ]);

        let north_only = sweep([0.0, 342.0, 150.0], [0.0, 338.0, 150.0], 0.0);
        let south_only = sweep([0.0, 342.0, 250.0], [0.0, 338.0, 250.0], 0.0);
        let seam = sweep([0.0, 343.0, 206.0], [0.0, 337.0, 206.0], 0.5);
        let expected = [at_rest(&sim, NORTH), at_rest(&sim, SOUTH)];
        assert_eq!(registry.slabs_in_reach(&[south_only, north_only]), expected);
        assert_eq!(
            registry.slabs_in_reach(&[north_only, seam, south_only, seam]),
            expected
        );

        let over_duplicate = sweep([0.0, 351.0, 250.0], [0.0, 349.0, 250.0], 0.0);
        let past_rim = sweep([76.0, 342.0, 206.0], [76.0, 338.0, 206.0], 0.5);
        let invalid = SweptReach {
            margin: f32::NAN,
            ..seam
        };
        assert!(
            registry
                .slabs_in_reach(&[over_duplicate, past_rim, invalid])
                .is_empty()
        );
        assert!(registry.slabs_in_reach(&[]).is_empty());
        assert_eq!(registry.slabs_in_reach(&[invalid, seam]), expected);
        assert_eq!(registry.get(south.id), Some(&expected[1]));
    }

    #[test]
    fn soldiers_surfaces_registry_replaces_previous_snapshot_and_clears_on_reset() {
        let sim = match_start();
        let (north, south) = (&sim.sections()[NORTH], &sim.sections()[SOUTH]);
        let island = &sim.islands()[usize::from(south.island.0)];
        let north_root = rest_root(&section_slab(island, north));
        let south_root = rest_root(&section_slab(island, south));
        let mut registry = DeckSlabRegistry::default();
        registry.refresh([(island, north, &north_root), (island, south, &south_root)]);
        let north_reach = sweep([0.0, 341.0, 150.0], [0.0, 339.0, 150.0], 0.0);
        let south_reach = sweep([0.0, 341.0, 250.0], [0.0, 339.0, 250.0], 0.0);
        assert_eq!(registry.slabs_in_reach(&[north_reach]).len(), 1);

        // A missing root and an invalid current pose both remove prior entries.
        let invalid_root = south_root.with_translation(Vec3::NAN);
        registry.refresh([(island, south, &invalid_root)]);
        assert_eq!(registry.get(north.id), None);
        assert_eq!(registry.get(south.id), None);
        assert!(
            registry
                .slabs_in_reach(&[north_reach, south_reach])
                .is_empty()
        );

        registry.refresh([(island, north, &north_root), (island, south, &south_root)]);
        registry.clear();
        assert_eq!(registry.get(north.id), None);
        assert_eq!(registry.get(south.id), None);
        assert!(
            registry
                .slabs_in_reach(&[north_reach, south_reach])
                .is_empty()
        );

        // In the next match this ID can refer to a section at a different pose.
        let next_root = south_root.with_translation(south_root.translation + Vec3::Y * 10.0);
        registry.refresh([(island, south, &next_root)]);
        let next_slab = DeckSlab::for_section(island, south, &next_root).unwrap();
        assert_eq!(registry.get(south.id), Some(&next_slab));
        assert!(
            registry
                .slabs_in_reach(&[north_reach, south_reach])
                .is_empty()
        );
    }

    #[test]
    fn soldiers_surfaces_a_falling_plate_follows_its_pose_then_leaves_reach_when_gone() {
        let sim = match_start();
        let section = sim.sections()[SOUTH];
        let island = &sim.islands()[usize::from(section.island.0)];
        let rest = at_rest(&sim, SOUTH);
        let north = at_rest(&sim, NORTH);
        let mut root = rest_root(&section_slab(island, &section));
        root.translation.y -= 30.0;
        root.rotation = Quat::from_rotation_x(3.0_f32.to_radians());
        let falling = Section {
            state: SectionState::Falling {
                alt: 3_099_000,
                speed: 1_000,
            },
            ..section
        };
        let gone = Section {
            state: SectionState::Gone,
            ..section
        };
        let fallen = DeckSlab::for_section(island, &falling, &root).unwrap();
        assert!(DeckSlab::for_section(&sim.islands()[0], &section, &root).is_none());
        assert_eq!(fallen.top_height(0.0, 243.0), Some(310.0));
        let at_old_height = sweep([0.0, 341.0, 243.0], [0.0, 339.0, 243.0], 0.5);
        let at_new_height = sweep([0.0, 311.0, 243.0], [0.0, 309.0, 243.0], 0.5);
        assert_eq!(slabs_in_reach([rest, north], &at_old_height), [rest]);
        assert!(slabs_in_reach([fallen, north], &at_old_height).is_empty());
        assert_eq!(slabs_in_reach([fallen, north], &at_new_height), [fallen]);

        // The lowered, tilted plate still supplies a finite contact but cannot admit rest.
        let contact = fallen.top_section_at(75.0, 250.0);
        assert_eq!(contact, Some(section.id));
        let rest_time = Duration::from_millis(600);
        let decision = Retirement::default().advance(Signals {
            elapsed: rest_time,
            supported_rest: rest_time,
            contact,
            sections: &[falling],
            paused: false,
            immersed: false,
        });
        assert_eq!(decision.phase, Phase::Active);
        assert_eq!(decision.action, Action::None);

        let removed = DeckSlab::for_section(island, &gone, &root);
        assert!(removed.is_none());
        let remaining: Vec<_> = [Some(north), removed].into_iter().flatten().collect();
        assert!(slabs_in_reach(remaining.iter().copied(), &at_new_height).is_empty());
        assert!(
            remaining
                .iter()
                .all(|deck| deck.top_height(0.0, 243.0).is_none())
        );
        assert_eq!(remaining[0].top_height(0.0, 150.0), Some(340.0));
    }

    #[test]
    fn soldiers_surfaces_a_rim_miss_blocks_freeze_on_a_leaning_slab() {
        let sim = match_start();
        let stable = leaning(&sim, SOUTH);
        let (x, z) = (75.0, 250.0);
        let rim = stable.top_section_at(x, z);
        let beyond_rim = stable.top_section_at(x + 0.01, z);
        assert_eq!(rim, Some(stable.section));
        assert_eq!(beyond_rim, None);
        assert!(stable.top_height(x, z).unwrap() < 340.0);

        let mut retirement = Retirement::default();
        let rest_time = Duration::from_millis(600);
        let interval = Duration::from_millis(1);
        let just_short = rest_time - interval;
        let signals = Signals {
            elapsed: just_short,
            supported_rest: just_short,
            contact: rim,
            sections: sim.sections(),
            paused: false,
            immersed: false,
        };
        assert_eq!(retirement.advance(signals).phase, Phase::Active);

        let decision = retirement.advance(Signals {
            elapsed: interval,
            supported_rest: rest_time,
            contact: beyond_rim,
            ..signals
        });
        assert_eq!(decision.phase, Phase::Active);
        assert_eq!(decision.action, Action::None);

        let decision = retirement.advance(Signals {
            elapsed: rest_time,
            supported_rest: rest_time,
            ..signals
        });
        assert_eq!(decision.phase, Phase::Frozen);
        assert_eq!(decision.action, Action::Freeze(stable.section));
    }

    #[test]
    fn soldiers_surfaces_frozen_anchor_survives_culling_but_not_removal_while_paused() {
        let sim = match_start();
        let north = sim.sections()[NORTH];
        let south = sim.sections()[SOUTH];
        let island = &sim.islands()[usize::from(south.island.0)];
        let south_deck = at_rest(&sim, SOUTH);
        let south_root = rest_root(&section_slab(island, &south));
        let north_slab = section_slab(island, &north);
        let mut north_root = rest_root(&north_slab);
        north_root.translation.z += 2.0;
        let north_deck = DeckSlab::for_section(island, &north, &north_root).unwrap();
        let (x, z) = (0.0, 207.0);
        let reach = sweep([x, 341.0, z], [x, 339.0, z], 0.5);
        let mut registry = DeckSlabRegistry::default();
        registry.refresh([(island, &north, &north_root), (island, &south, &south_root)]);
        assert_eq!(registry.slabs_in_reach(&[reach]), [north_deck, south_deck]);
        assert_eq!(south_deck.top_height(x, z), Some(340.0));
        assert_eq!(north_deck.top_height(x, z), Some(340.0));

        let mut retirement = Retirement::default();
        let rest_time = Duration::from_millis(600);
        let stable_sections = [north, south];
        let decision = retirement.advance(Signals {
            elapsed: rest_time,
            supported_rest: rest_time,
            contact: south_deck.top_section_at(x, z),
            sections: &stable_sections,
            paused: false,
            immersed: false,
        });
        assert_eq!(decision.phase, Phase::Frozen);
        assert_eq!(decision.action, Action::Freeze(south.id));

        let alt = 3_100_000;
        let descending = Section {
            state: SectionState::Falling { alt, speed: 1_000 },
            ..south
        };
        let mut root = rest_root(&section_slab(island, &south));
        root.translation.y = metres(alt);
        root.rotation = Quat::from_rotation_x(lean_rad(south.half, 1, 3_000));
        let lowered = DeckSlab::for_section(island, &descending, &root).unwrap();
        assert_eq!(lowered.top_section_at(x, z), Some(south.id));
        registry.refresh([(island, &north, &north_root), (island, &descending, &root)]);
        let nearby = registry.slabs_in_reach(&[reach]);
        assert_eq!(nearby, [north_deck]);
        assert_eq!(registry.get(south.id), Some(&lowered));
        let down = sweep([x, 315.0, z], [x, 305.0, z], 0.0);
        assert_eq!(registry.slabs_in_reach(&[down]), [lowered]);

        let descending_sections = [north, descending];
        let paused = Signals {
            elapsed: Duration::from_secs(3),
            supported_rest: Duration::ZERO,
            contact: nearby[0].top_section_at(x, z),
            sections: &descending_sections,
            paused: true,
            immersed: false,
        };
        assert_eq!(paused.contact, Some(north.id));
        assert_eq!(
            retirement.advance(paused),
            Decision {
                phase: Phase::Frozen,
                opacity: 1.0,
                action: Action::None,
            }
        );

        let gone = Section {
            state: SectionState::Gone,
            ..south
        };
        registry.refresh([(island, &north, &north_root), (island, &gone, &root)]);
        assert_eq!(registry.get(south.id), None);
        assert_eq!(registry.slabs_in_reach(&[reach, down]), [north_deck]);
        let removed_sections = [north, gone];
        let removed = retirement.advance(Signals {
            sections: &removed_sections,
            ..paused
        });
        assert_eq!(
            removed,
            Decision {
                phase: Phase::Gone(Ending::SupportLost),
                opacity: 0.0,
                action: Action::None,
            }
        );
        assert_eq!(retirement.advance(paused), removed);
    }

    #[test]
    fn soldiers_surfaces_refuse_invalid_roots_slabs_and_sweeps() {
        let sim = match_start();
        let slab = slab_of(&sim, SOUTH);
        let root = rest_root(&slab);
        let id = SectionId(13);
        assert!(DeckSlab::new(id, &slab, &root).is_some());
        for bad in [
            root.with_translation(Vec3::NAN),
            root.with_rotation(Quat::from_xyzw(0.0, 0.0, 0.0, 2.0)),
            root.with_scale(Vec3::splat(2.0)),
        ] {
            assert!(DeckSlab::new(id, &slab, &bad).is_none());
        }
        for size in [
            [0.0, 4.0, 74.0],
            [150.0, 4.0, f32::NAN],
            [150.0, -4.0, 74.0],
        ] {
            let empty = Slab {
                centre: slab.centre,
                size,
            };
            assert!(DeckSlab::new(id, &empty, &root).is_none());
        }

        let deck = at_rest(&sim, NORTH);
        assert_eq!(deck.top_height(0.0, f32::NAN), None);
        for reach in [
            sweep([f32::NAN, 341.0, 150.0], [0.0, 340.0, 150.0], 0.5),
            sweep([0.0, 341.0, 150.0], [0.0, f32::INFINITY, 150.0], 0.5),
            sweep([0.0, 341.0, 150.0], [0.0, 340.0, 150.0], -0.5),
            sweep([0.0, 341.0, 150.0], [0.0, 340.0, 150.0], f32::NAN),
        ] {
            assert!(slabs_in_reach([deck], &reach).is_empty());
        }
        let sane = sweep([0.0, 341.0, 150.0], [0.0, 340.0, 150.0], 0.5);
        assert_eq!(slabs_in_reach([deck], &sane), [deck]);
    }
}

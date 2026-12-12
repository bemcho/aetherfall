//! Conversions from simulation units to Bevy's world axes.

use af_sim::{
    CELL_LEN, CellRect, Half, LEN_PER_M, Len, Pos2, Pos3,
    map::{Island, Section},
};
use bevy::math::Vec3;

// Deck plates are 4 m thick below the playable surface.
const DECK_THICKNESS_M: f32 = 4.0;

pub struct Slab {
    pub centre: [f32; 3],
    pub size: [f32; 3],
}

pub fn to_world(pos: Pos3) -> Vec3 {
    Vec3::new(metres(pos.x), metres(pos.alt), metres(pos.y))
}

pub fn lerp_world(prev: Pos3, now: Pos3, t: f32) -> Vec3 {
    to_world(prev).lerp(to_world(now), t)
}

pub fn metres(len: Len) -> f32 {
    len as f32 / LEN_PER_M as f32
}

pub fn lean_rad(half: Half, lost_pillars: usize, lean_mdeg: i32) -> f32 {
    if lost_pillars == 0 {
        return 0.0;
    }
    let angle = (lean_mdeg as f32 / 1_000.0).to_radians();
    match half {
        Half::North => -angle,
        Half::South => angle,
    }
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Island-local centre and size of a rectangle of cells, in simulation lengths.
pub fn cell_footprint(island: &Island, cells: CellRect) -> (Pos2, Pos2) {
    let size = Pos2 {
        x: Len::from(cells.cols) * CELL_LEN,
        y: Len::from(cells.rows) * CELL_LEN,
    };
    let centre = Pos2 {
        x: Len::from(cells.min.col) * CELL_LEN + (size.x - island.size.x) / 2,
        y: Len::from(cells.min.row) * CELL_LEN + (size.y - island.size.y) / 2,
    };
    (centre, size)
}

pub fn section_slab(island: &Island, section: &Section) -> Slab {
    let (centre, size) = cell_footprint(island, section.cells);
    Slab {
        centre: [
            metres(island.centre.x + centre.x),
            metres(island.deck_alt) - DECK_THICKNESS_M / 2.0,
            metres(island.centre.y + centre.y),
        ],
        size: [metres(size.x), DECK_THICKNESS_M, metres(size.y)],
    }
}

pub fn label_point(island: &Island) -> [f32; 3] {
    [
        metres(island.centre.x),
        metres(island.deck_alt) + 16.0,
        metres(island.centre.y),
    ]
}

pub fn badge_point(island: &Island, section: &Section) -> [f32; 3] {
    let (centre, _) = cell_footprint(island, section.cells);
    [
        metres(island.centre.x + centre.x),
        metres(island.deck_alt) + 6.0,
        metres(island.centre.y + centre.y),
    ]
}

pub fn part_offset(island: &Island, section: &Section, pos: Pos2) -> [f32; 2] {
    let (centre, _) = cell_footprint(island, section.cells);
    [metres(pos.x - centre.x), metres(pos.y - centre.y)]
}

pub fn drop_line(deck_m: f32, surface_m: f32) -> Option<(f32, f32)> {
    let length = deck_m - surface_m;
    (length > 0.0).then_some((surface_m + length / 2.0, length))
}

#[cfg(test)]
mod tests {
    use af_sim::{
        Sim,
        data::GameData,
        trace::{MatchSetup, Scenario},
    };

    use super::*;

    fn sim() -> Sim {
        Sim::new(
            GameData::builtin(),
            &MatchSetup {
                seed: 1,
                scenario: Scenario::default(),
            },
        )
        .unwrap()
    }

    #[test]
    fn a_plateaus_north_slab_is_150_by_76_m_and_its_south_slab_150_by_74() {
        let s = sim();
        let island = &s.islands()[6]; // The Sink
        let north = section_slab(island, &s.sections()[12]);
        assert_eq!(north.size, [150.0, 4.0, 76.0]);
        assert_eq!(north.centre, [0.0, 338.0, 205.0 - 75.0 + 38.0]);
        let south = section_slab(island, &s.sections()[13]);
        assert_eq!(south.size, [150.0, 4.0, 74.0]);
        assert_eq!(south.centre, [0.0, 338.0, 205.0 + 1.0 + 37.0]);
    }

    #[test]
    fn a_part_is_placed_from_its_sections_centre() {
        let s = sim();
        let pylon = s.anchors()[15].pos;
        assert_eq!(
            part_offset(&s.islands()[6], &s.sections()[13], pylon),
            [0.0, 37.5 - 38.0]
        );
    }

    #[test] // Req 104
    fn the_drop_line_runs_from_the_deck_to_the_surface_and_vanishes_when_the_deck_is_under() {
        assert_eq!(drop_line(340.0, 120.0), Some((230.0, 220.0)));
        assert_eq!(drop_line(340.0, 340.0), None);
        assert_eq!(drop_line(340.0, 360.0), None);
    }

    #[test] // Req 47
    fn a_lost_pillar_leans_its_section_3_degrees_outward() {
        let outward = 3.0_f32.to_radians();
        assert_eq!(lean_rad(Half::South, 0, 3_000), 0.0);
        assert_eq!(lean_rad(Half::South, 1, 3_000), outward);
        assert_eq!(lean_rad(Half::South, 2, 3_000), outward);
        assert_eq!(lean_rad(Half::North, 1, 3_000), -outward);
        assert_eq!(lean_rad(Half::North, 2, 3_000), -outward);
    }

    #[test]
    fn mix_is_linear() {
        assert_eq!(
            (mix(2.0, 4.0, 0.0), mix(2.0, 4.0, 0.5), mix(2.0, 4.0, 1.0)),
            (2.0, 3.0, 4.0),
        );
    }

    #[test]
    fn south_is_plus_z_and_altitude_is_up() {
        assert_eq!(
            to_world(Pos3 {
                x: -6_010_000,
                y: 10_000,
                alt: 4_600_000,
            }),
            Vec3::new(-601.0, 460.0, 1.0)
        );
    }

    #[test]
    fn a_view_is_placed_between_two_ticks() {
        let prev = Pos3 {
            x: -6_010_000,
            y: -10_000,
            alt: 4_600_000,
        };
        let now = Pos3 {
            x: -5_990_000,
            y: 10_000,
            alt: 4_620_000,
        };
        assert_eq!(lerp_world(prev, now, 0.0), to_world(prev));
        assert_eq!(lerp_world(prev, now, 1.0), to_world(now));
        assert_eq!(lerp_world(prev, now, 0.5), Vec3::new(-600.0, 461.0, 0.0));
    }

    #[test]
    fn hud_anchors_are_above_the_island_and_section_centres() {
        let s = sim();
        let island = &s.islands()[6];
        assert_eq!(label_point(island), [0.0, 356.0, 205.0]);
        assert_eq!(badge_point(island, &s.sections()[13]), [0.0, 346.0, 243.0]);
    }
}

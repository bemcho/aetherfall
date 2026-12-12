//! Deck intersections and distances in metres.

use af_sim::{IslandId, LEN_PER_M, Len, Pos2, map::Island};
use bevy::prelude::*;

#[derive(Clone, Copy, Debug)]
pub struct DeckRect {
    pub island: IslandId,
    pub centre: [f32; 2],
    pub half: [f32; 2],
    pub alt: f32,
}

pub fn deck_rect(island: &Island) -> DeckRect {
    let metres = |length: Len| length as f32 / LEN_PER_M as f32;
    DeckRect {
        island: island.id,
        centre: [metres(island.centre.x), metres(island.centre.y)],
        half: [metres(island.size.x) / 2.0, metres(island.size.y) / 2.0],
        alt: metres(island.deck_alt),
    }
}

#[derive(Clone, Copy, Debug)]
pub struct DeckHit {
    pub island: IslandId,
    pub local: [f32; 2],
    pub distance: f32,
}

/// A section's top face, with its unrotated centre in island coordinates.
#[derive(Component)]
pub(crate) struct DeckSurface {
    pub island: IslandId,
    pub centre: Vec2,
    pub half: Vec2,
}

impl DeckSurface {
    // Section roots translate and rotate without scaling. Signed distance lets
    // clearance probe vertically from either side of the tilted plane.
    fn intersect(&self, pose: &Transform, origin: Vec3, direction: Vec3) -> Option<DeckHit> {
        let inverse = pose.rotation.inverse();
        let start = inverse * (origin - pose.translation);
        let dir = inverse * direction;
        if dir.y >= 0.0 {
            return None;
        }
        let distance = -start.y / dir.y;
        let point = (start + dir * distance).xz();
        point.abs().cmple(self.half).all().then_some(DeckHit {
            island: self.island,
            local: (self.centre + point).to_array(),
            distance,
        })
    }

    pub fn height_at(&self, pose: &Transform, x: f32, z: f32) -> Option<f32> {
        let origin = Vec3::new(x, pose.translation.y, z);
        let hit = self.intersect(pose, origin, Vec3::NEG_Y)?;
        Some(origin.y - hit.distance)
    }
}

pub(crate) fn ray_to_deck<'a>(
    ray: Ray3d,
    surfaces: impl Iterator<Item = (&'a DeckSurface, &'a Transform)>,
) -> Option<DeckHit> {
    surfaces
        .filter_map(|(face, pose)| face.intersect(pose, ray.origin, *ray.direction))
        .filter(|hit| hit.distance >= 0.0)
        .min_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then_with(|| a.island.cmp(&b.island))
        })
}

/// Finds the closest rectangle to a map point. The map contains at least one deck.
pub fn nearest_deck(x: f32, y: f32, decks: &[DeckRect]) -> &DeckRect {
    let distance_squared = |deck: &DeckRect| {
        let dx = ((x - deck.centre[0]).abs() - deck.half[0]).max(0.0);
        let dy = ((y - deck.centre[1]).abs() - deck.half[1]).max(0.0);
        dx * dx + dy * dy
    };
    decks
        .iter()
        .min_by(|a, b| {
            distance_squared(a)
                .total_cmp(&distance_squared(b))
                .then_with(|| a.island.cmp(&b.island))
        })
        .expect("at least one deck")
}

pub fn to_pos2(local: [f32; 2]) -> Pos2 {
    let [x, y] = local.map(|metres| (metres * LEN_PER_M as f32).round() as Len);
    Pos2 { x, y }
}

#[cfg(test)]
pub(crate) mod tests {
    use af_sim::{
        Sim,
        data::GameData,
        trace::{MatchSetup, Scenario},
    };

    use super::*;

    #[test]
    fn a_deck_rect_is_the_island_in_metres() {
        let setup = MatchSetup {
            seed: 1,
            scenario: Scenario::default(),
        };
        let sim = Sim::new(GameData::builtin(), &setup).unwrap();
        let deck = deck_rect(&sim.islands()[0]);
        assert_eq!(deck.island, IslandId(0));
        assert_eq!(deck.centre, [-600.0, 0.0]);
        assert_eq!(deck.half, [130.0, 130.0]);
        assert_eq!(deck.alt, 460.0);
    }

    /// The seven decks of Cinder Strait, in table order (L3969–L3977).
    pub(crate) const DECKS: [DeckRect; 7] = [
        DeckRect {
            island: IslandId(0),
            centre: [-600.0, 0.0],
            half: [130.0, 130.0],
            alt: 460.0,
        },
        DeckRect {
            island: IslandId(1),
            centre: [-291.0, 0.0],
            half: [75.0, 75.0],
            alt: 420.0,
        },
        DeckRect {
            island: IslandId(2),
            centre: [-82.0, 0.0],
            half: [30.0, 30.0],
            alt: 380.0,
        },
        DeckRect {
            island: IslandId(3),
            centre: [82.0, 0.0],
            half: [30.0, 30.0],
            alt: 380.0,
        },
        DeckRect {
            island: IslandId(4),
            centre: [291.0, 0.0],
            half: [75.0, 75.0],
            alt: 420.0,
        },
        DeckRect {
            island: IslandId(5),
            centre: [600.0, 0.0],
            half: [130.0, 130.0],
            alt: 400.0,
        },
        DeckRect {
            island: IslandId(6),
            centre: [0.0, 205.0],
            half: [75.0, 75.0],
            alt: 340.0,
        },
    ];
    pub(crate) fn flat_hit(origin: [f32; 3], dir: [f32; 3], decks: &[DeckRect]) -> Option<DeckHit> {
        let faces: Vec<_> = decks
            .iter()
            .map(|deck| {
                (
                    DeckSurface {
                        island: deck.island,
                        centre: Vec2::ZERO,
                        half: Vec2::from_array(deck.half),
                    },
                    Transform::from_xyz(deck.centre[0], deck.alt, deck.centre[1]),
                )
            })
            .collect();
        let ray = Ray3d::new(
            Vec3::from_array(origin),
            Dir3::new(Vec3::from_array(dir)).unwrap(),
        );
        ray_to_deck(ray, faces.iter().map(|(face, pose)| (face, pose)))
    }

    const DOWN: [f32; 3] = [0.0, -1.0, 0.0];

    #[test]
    fn a_ray_straight_down_hits_the_deck_under_it() {
        let hit = flat_hit([-600.0, 1_000.0, 0.0], DOWN, &DECKS).unwrap();
        assert_eq!(hit.island, IslandId(0));
        assert_eq!(hit.local, [0.0, 0.0]);
        assert_eq!(hit.distance, 540.0);
    }

    #[test]
    fn a_ray_over_open_sky_hits_nothing() {
        assert!(flat_hit([0.0, 1_000.0, 0.0], DOWN, &DECKS).is_none());
        assert!(flat_hit([-600.0, 400.0, 0.0], [0.0, 1.0, 0.0], &DECKS).is_none());
        assert!(flat_hit([-600.0, 460.0, 0.0], [1.0, 0.0, 0.0], &DECKS).is_none());
        assert!(flat_hit([-600.0, 400.0, 0.0], DOWN, &DECKS).is_none());
    }

    #[test]
    fn the_deck_edge_counts_and_one_metre_past_it_does_not() {
        let hit = flat_hit([-470.0, 1_000.0, 0.0], DOWN, &DECKS).unwrap();
        assert_eq!(hit.island, IslandId(0));
        assert_eq!(hit.local, [130.0, 0.0]);
        assert!(flat_hit([-469.0, 1_000.0, 0.0], DOWN, &DECKS).is_none());
    }

    #[test]
    fn the_nearer_of_two_decks_wins() {
        let lower = DeckRect {
            island: IslandId(5),
            alt: 400.0,
            ..DECKS[0]
        };
        let hit = flat_hit([-600.0, 1_000.0, 0.0], DOWN, &[lower, DECKS[0]]).unwrap();
        assert_eq!(hit.island, IslandId(0));
        assert_eq!(hit.distance, 540.0);
    }

    #[test]
    fn the_sixty_degree_view_line_hits_its_focus() {
        let (sin, cos) = 60.0_f32.to_radians().sin_cos();
        let origin = [-600.0, 460.0 + 300.0 * sin, 300.0 * cos];
        let hit = flat_hit(origin, [0.0, -sin, -cos], &DECKS).unwrap();
        assert_eq!(hit.island, IslandId(0));
        assert!(hit.local.iter().all(|coordinate| coordinate.abs() < 1e-2));
    }

    #[test]
    fn the_nearest_deck_is_by_distance_to_its_rectangle() {
        assert_eq!(nearest_deck(0.0, 205.0, &DECKS).island, IslandId(6));
        assert_eq!(nearest_deck(-600.0, 0.0, &DECKS).island, IslandId(0));
        // The point is closer to Bellwether's centre and Stillhold's edge.
        assert_eq!(nearest_deck(-444.0, 0.0, &DECKS).island, IslandId(0));
        let mut decks = DECKS;
        decks.reverse();
        assert_eq!(nearest_deck(0.0, 0.0, &decks).island, IslandId(2));
    }

    #[test]
    fn metres_round_to_the_nearest_unit() {
        assert_eq!(
            to_pos2([69.0, -0.5]),
            Pos2 {
                x: 690_000,
                y: -5_000
            }
        );
        assert_eq!(to_pos2([0.000_16, -0.000_16]), Pos2 { x: 2, y: -2 });
    }
}

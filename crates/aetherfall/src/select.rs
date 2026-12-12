//! Squad picking in deck metres and logical screen pixels.

use af_sim::SquadId;
use bevy::math::Vec2;

const PICK_REACH_M: f32 = 3.0;
const PICK_SLACK_PX: f32 = 10.0;

pub(crate) struct Candidate {
    pub id: SquadId,
    /// Squared logical pixel gap and squared camera distance in metres.
    pub screen: Option<(f32, f32)>,
    /// Only available on the island intersected by the pointer ray.
    pub ground_squared: Option<f32>,
}

pub(crate) fn pick(squads: impl Iterator<Item = Candidate>) -> Option<SquadId> {
    squads
        .filter_map(|squad| {
            if let Some((gap, camera)) = squad.screen
                && gap <= PICK_SLACK_PX.powi(2)
            {
                return Some((gap, camera, squad.id));
            }
            // Ground hits rank after all outlines, then by deck distance and ID.
            let ground = squad.ground_squared?;
            (ground <= PICK_REACH_M.powi(2)).then_some((f32::INFINITY, ground, squad.id))
        })
        .min_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| a.2.cmp(&b.2))
        })
        .map(|(_, _, id)| id)
}

/// Distance to the filled silhouette is zero anywhere inside the projected mesh.
pub(crate) fn outline_distance_squared(hit: Vec2, vertices: &mut [Vec2]) -> Option<f32> {
    vertices.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y)));
    let mut outline = Vec::new();
    // Trace the two chains of the convex hull, removing collinear and interior points.
    extend_outline(&mut outline, vertices.iter().copied());
    extend_outline(&mut outline, vertices.iter().rev().skip(1).copied());
    if outline.len() < 4 {
        return None;
    }

    let mut inside = true;
    let mut nearest = f32::INFINITY;
    for edge in outline.windows(2) {
        let start = edge[0];
        let segment = edge[1] - start;
        if segment == Vec2::ZERO {
            continue;
        }
        let offset = hit - start;
        inside &= segment.perp_dot(offset) >= 0.0;
        let t = (segment.dot(offset) / segment.length_squared()).clamp(0.0, 1.0);
        nearest = nearest.min(hit.distance_squared(start + t * segment));
    }
    Some(if inside { 0.0 } else { nearest })
}

fn extend_outline(outline: &mut Vec<Vec2>, points: impl Iterator<Item = Vec2>) {
    let start = outline.len().saturating_sub(1);
    for point in points {
        while outline.len() >= start + 2 {
            let a = outline[outline.len() - 2];
            let b = outline[outline.len() - 1];
            if (b - a).perp_dot(point - b) > 0.0 {
                break;
            }
            outline.pop();
        }
        outline.push(point);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ground_fallback_uses_reach_then_distance_and_id() {
        let pick_at = |x: f32| {
            pick([(2, 2.0), (1, 0.0)].into_iter().map(|(id, at)| Candidate {
                id: SquadId(id),
                screen: None,
                ground_squared: Some((x - at).powi(2)),
            }))
        };
        assert_eq!(pick_at(1.4), Some(SquadId(2)));
        assert_eq!(pick_at(1.0), Some(SquadId(1)));
        assert_eq!(pick_at(5.0), Some(SquadId(2)));
        assert_eq!(pick_at(5.1), None);
    }

    #[test]
    fn outlines_rank_by_gap_then_camera_distance_then_id_even_off_deck() {
        let candidates = [
            (1, 0.0, 900.0, Some(0.0)),
            (2, 1.0, 100.0, None),
            (4, 0.0, 400.0, None),
            (3, 0.0, 400.0, None),
        ];
        let picked = pick(
            candidates
                .into_iter()
                .map(|(id, gap, camera, ground_squared)| Candidate {
                    id: SquadId(id),
                    screen: Some((gap, camera)),
                    ground_squared,
                }),
        );
        assert_eq!(picked, Some(SquadId(3)));
    }
}

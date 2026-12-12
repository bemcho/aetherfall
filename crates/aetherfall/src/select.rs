//! Squad picking in deck metres and logical screen pixels.

use bevy::math::Vec2;

const PICK_REACH_M: f32 = 3.0;
const PICK_SLACK_PX: f32 = 10.0;

/// Finds the nearest eligible squad on the hit deck, breaking ties by ID.
pub(crate) fn pick<E: Ord, Shape>(
    hit: [f32; 2],
    squads: impl Iterator<Item = (E, [f32; 2], Shape)>,
    mut hits_outline: impl FnMut(Shape) -> bool,
) -> Option<E> {
    squads
        .filter_map(|(id, at, shape)| {
            let distance_squared = Vec2::from_array(hit).distance_squared(Vec2::from_array(at));
            (distance_squared <= PICK_REACH_M.powi(2) || hits_outline(shape))
                .then_some((id, distance_squared))
        })
        .min_by(|(a_id, a_distance), (b_id, b_distance)| {
            a_distance
                .total_cmp(b_distance)
                .then_with(|| a_id.cmp(b_id))
        })
        .map(|(id, _)| id)
}

/// Tests the convex silhouette of the projected mesh with screen-space slack.
pub(crate) fn hits_outline(hit: Vec2, vertices: &mut [Vec2]) -> bool {
    vertices.sort_unstable_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y)));
    let mut outline = Vec::new();
    // Trace the two chains of the convex hull, removing collinear and interior points.
    extend_outline(&mut outline, vertices.iter().copied());
    extend_outline(&mut outline, vertices.iter().rev().skip(1).copied());
    if outline.len() < 4 {
        return false;
    }

    let mut inside = true;
    for edge in outline.windows(2) {
        let start = edge[0];
        let segment = edge[1] - start;
        if segment == Vec2::ZERO {
            continue;
        }
        let offset = hit - start;
        inside &= segment.perp_dot(offset) >= 0.0;
        let t = (segment.dot(offset) / segment.length_squared()).clamp(0.0, 1.0);
        if hit.distance_squared(start + t * segment) <= PICK_SLACK_PX.powi(2) {
            return true;
        }
    }
    inside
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
    use af_sim::SquadId;

    use super::*;

    #[test]
    fn the_nearest_squad_within_reach_is_picked() {
        // Put the higher ID first to exercise the tie-break independently of input order.
        let squads = [
            (SquadId(2), [2.0, 0.0], false),
            (SquadId(1), [0.0, 0.0], false),
        ];
        let pick_at = |hit| pick(hit, squads.into_iter(), |screen_hit| screen_hit);
        assert_eq!(pick_at([1.4, 0.0]), Some(SquadId(2)));
        assert_eq!(pick_at([1.0, 0.0]), Some(SquadId(1)));
        assert_eq!(pick_at([5.0, 0.0]), Some(SquadId(2)));
        assert_eq!(pick_at([9.0, 9.0]), None);
    }

    #[test]
    fn screen_hits_outside_deck_reach_keep_the_distance_and_id_order() {
        let squads = [
            (SquadId(3), [0.0, -4.0], true),
            (SquadId(2), [4.0, 0.0], true),
            (SquadId(1), [4.0, 4.0], true),
        ];
        assert_eq!(
            pick([0.0, 0.0], squads.into_iter(), |screen_hit| screen_hit),
            Some(SquadId(2))
        );
    }
}

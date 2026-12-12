//! Squad picking in deck metres and logical screen pixels.

use af_sim::SquadId;
use bevy::math::{Rect, Vec2};

pub(crate) const DRAG_PIXELS: f32 = 4.0;

pub(crate) struct OnScreen {
    pub squad: SquadId,
    pub at: Vec2,
}

pub(crate) fn is_drag(from: Vec2, to: Vec2) -> bool {
    from.distance_squared(to) >= DRAG_PIXELS.powi(2)
}

pub(crate) fn box_select(bounds: Rect, squads: &[OnScreen]) -> Vec<SquadId> {
    squads
        .iter()
        .filter(|s| bounds.contains(s.at))
        .map(|s| s.squad)
        .collect()
}

const PICK_REACH_M: f32 = 3.0;
const PICK_SLACK_PX: f32 = 10.0;

pub(crate) struct Candidate {
    pub id: SquadId,
    /// Squared logical pixel gap and squared camera distance in metres.
    pub screen: Option<(f32, f32)>,
    /// None for silhouette-only picks at close range or when the ray misses every deck.
    pub ground_squared: Option<f32>,
}

pub(crate) fn pick(squads: impl Iterator<Item = Candidate>) -> Option<SquadId> {
    squads
        .filter_map(|squad| {
            let outline = squad
                .screen
                .filter(|&(gap, _)| gap <= PICK_SLACK_PX.powi(2));
            // A neighbouring squad's allowance must never steal a visible hit.
            if let Some((0.0, camera)) = outline {
                return Some((false, camera, 0.0, squad.id));
            }
            if let Some(ground) = squad.ground_squared {
                return (ground <= PICK_REACH_M.powi(2) || outline.is_some())
                    .then_some((true, ground, 0.0, squad.id));
            }
            outline.map(|(gap, camera)| (true, camera, gap, squad.id))
        })
        .min_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.total_cmp(&b.1))
                .then_with(|| a.2.total_cmp(&b.2))
                .then_with(|| a.3.cmp(&b.3))
        })
        .map(|(_, _, _, id)| id)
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
    fn box_select_includes_centres_on_the_border_in_either_direction() {
        let a = Vec2::new(50.0, 60.0);
        let b = Vec2::new(150.0, 120.0);
        let squads = [
            OnScreen {
                squad: SquadId(1),
                at: a,
            },
            OnScreen {
                squad: SquadId(2),
                at: b,
            },
            OnScreen {
                squad: SquadId(3),
                at: b + Vec2::X,
            },
        ];
        for bounds in [Rect::from_corners(a, b), Rect::from_corners(b, a)] {
            assert_eq!(box_select(bounds, &squads), [SquadId(1), SquadId(2)]);
        }
    }

    #[test]
    fn ground_pick_uses_reach_then_distance_and_id() {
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
    fn direct_hits_win_then_allowances_rank_by_ground() {
        let candidate = |id, ground, gap| Candidate {
            id: SquadId(id),
            ground_squared: Some(ground),
            screen: Some((gap, 100.0)),
        };
        let squads = [candidate(1, 25.0, 0.0), candidate(2, 16.0, 100.0)];
        assert_eq!(pick(squads.into_iter()), Some(SquadId(1)));
        let squads = [candidate(1, 25.0, 1.0), candidate(2, 16.0, 100.0)];
        assert_eq!(pick(squads.into_iter()), Some(SquadId(2)));
        let squads = [candidate(2, 9.0, 1.0), candidate(1, 9.0, 121.0)];
        assert_eq!(pick(squads.into_iter()), Some(SquadId(1)));
    }

    #[test]
    fn over_sky_rank_allowances_by_camera_then_gap_then_id() {
        let squads = [
            (1, 0.5, 900.0),
            (2, 100.0, 400.0),
            (4, 1.0, 400.0),
            (3, 1.0, 400.0),
            (5, 101.0, 100.0),
        ];
        let picked = pick(squads.into_iter().map(|(id, gap, camera)| Candidate {
            id: SquadId(id),
            screen: Some((gap, camera)),
            ground_squared: None,
        }));
        assert_eq!(picked, Some(SquadId(3)));
    }
}

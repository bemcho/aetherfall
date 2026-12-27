use std::{
    fmt,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use bevy::{
    prelude::*,
    shape::{Aabb3d, IntersectsVolume, Ray3d, RayCast3d},
    tasks::{AsyncComputeTaskPool, Task},
};
use gt_collision::{SolidMesh, SolidMeshError};

use super::{
    super::{art::city, layout::TableLayout},
    walker::WalkRules,
};

#[derive(Resource)]
pub(super) struct Square {
    pub(super) mesh: SolidMesh,
    pub(super) bounds: Rect,
    /// What the rooms behind the house's front reach over.
    pub(super) rooms: Option<Extent>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Extent {
    pub(super) low: Vec3,
    pub(super) high: Vec3,
}

/// Where the hall ends and the passages begin.
const HALL_NORTH: f32 = -39.2;
/// How far the eye may stand from the person, in real metres: the walls are near in there.
const HALL_REACH_M: f32 = 5.;
const PASSAGE_REACH_M: f32 = 1.6;

impl Square {
    /// The square ends at the glass of the house's front: what lies beyond it, as far as the rooms
    /// reach, is indoors.
    pub(super) fn is_indoors(&self, at: Vec3) -> bool {
        self.rooms.is_some_and(|Extent { low, high }| {
            at.z < self.bounds.min.y && at.cmpge(low).all() && at.cmple(high).all()
        })
    }

    /// Whether the straight way from one place to the other leads through the house's rooms.
    pub(super) fn leads_indoors(&self, from: Vec3, to: Vec3) -> bool {
        let Some((Extent { low, high }, (way, length))) =
            self.rooms.zip(Dir3::new_and_length(to - from).ok())
        else {
            return false;
        };
        let rooms = Aabb3d {
            min: low.into(),
            max: high.with_z(high.z.min(self.bounds.min.y)).into(),
        };
        RayCast3d::new(from, way, length).intersects(&rooms)
    }

    /// The eye's farthest distance from a person at `at`, in real metres, where a room limits it.
    pub(super) fn reach_m(&self, at: Vec3) -> Option<f32> {
        self.is_indoors(at).then_some(if at.z > HALL_NORTH {
            HALL_REACH_M
        } else {
            PASSAGE_REACH_M
        })
    }

    pub(super) fn load(root: f32) -> Task<Result<Self, SolidError>> {
        AsyncComputeTaskPool::get().spawn(async move {
            let path = std::env::var_os("AETHERFALL_WALK_SOLID")
                .map(PathBuf::from)
                .or_else(|| {
                    gt_settings::data_folder(crate::GAME_ID)
                        .ok()
                        .map(|dir| dir.join("walk/square.solid"))
                })
                .ok_or(SolidError::NoFolder)?;
            read_solid(&path, city::installed_register_digest(), root)
        })
    }

    pub(super) fn paving(&self, ray: Ray3d, rules: WalkRules, table: &TableLayout) -> Option<Vec3> {
        let reach = crate::camera::FAR_M;
        let way = self.mesh.ball_way(ray.origin, ray.get_point(reach), 0.01);
        let hit = ray.get_point(way * reach);
        if way >= 1.0 || !self.bounds.contains(hit.xz()) {
            return None;
        }
        let (y, normal) = self.mesh.floor(hit, 0.05, 0.05)?;
        if normal.y < rules.limits().steepest_rad.cos() {
            return None;
        }
        // A flat roof can take a capsule too. Start only at the street level.
        if table.street_grid.is_some()
            && (table.ground_height_m(hit.xz().to_array()) - y).abs() > rules.limits().up_m
        {
            return None;
        }
        let feet = hit.with_y(y);
        self.mesh.is_clear(feet, rules.body()).then_some(feet)
    }

    #[cfg(test)]
    pub(super) fn flat(at: Vec3) -> Self {
        let x = Vec3::X * 100.;
        let z = Vec3::Z * 100.;
        Self {
            mesh: SolidMesh::new(&[
                [at - x - z, at + x + z, at + x - z],
                [at - x - z, at - x + z, at + x + z],
            ])
            .unwrap(),
            bounds: Rect::from_center_size(at.xz(), Vec2::splat(200.)),
            rooms: None,
        }
    }
}

#[derive(Debug)]
pub(super) enum SolidError {
    NoFolder,
    Missing(PathBuf),
    WrongCity,
    Damaged,
    Mesh(SolidMeshError),
}

impl fmt::Display for SolidError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoFolder => f.write_str("Walk needs the game data folder."),
            Self::Missing(path) => write!(f, "Walk cannot open {}.", path.display()),
            Self::WrongCity => f.write_str("The walking square belongs to another city."),
            Self::Damaged => f.write_str("The walking square is damaged."),
            Self::Mesh(error) => write!(f, "The walking square is unusable ({error})."),
        }
    }
}

impl std::error::Error for SolidError {}

const HEADER: usize = 44;
const ROOMS_COUNT: usize = 4;
const FACE: usize = 36;
const MAX_BYTES: usize = HEADER + ROOMS_COUNT + 1_500_000 * FACE;

fn read_solid(path: &Path, register: &str, root: f32) -> Result<Square, SolidError> {
    let file = File::open(path).map_err(|_| SolidError::Missing(path.into()))?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SolidError::Damaged)?;
    decode(&bytes, register, root)
}

fn decode(bytes: &[u8], register: &str, root: f32) -> Result<Square, SolidError> {
    if bytes.len() < HEADER || bytes.len() > MAX_BYTES {
        return Err(SolidError::Damaged);
    }
    let (header, room_faces) = match (&bytes[..8], bytes.get(HEADER..HEADER + ROOMS_COUNT)) {
        (b"AFSOLID1", _) => (HEADER, 0),
        (b"AFSOLID2", Some(count)) => (
            HEADER + ROOMS_COUNT,
            u32::from_le_bytes(count.try_into().unwrap()) as usize,
        ),
        _ => return Err(SolidError::Damaged),
    };
    let count = u32::from_le_bytes(bytes[40..HEADER].try_into().unwrap()) as usize;
    if count.checked_mul(FACE) != Some(bytes.len() - header) {
        return Err(SolidError::Damaged);
    }
    if bytes[8..40].iter().enumerate().any(|(i, &byte)| {
        register
            .get(2 * i..2 * i + 2)
            .and_then(|hex| u8::from_str_radix(hex, 16).ok())
            != Some(byte)
    }) {
        return Err(SolidError::WrongCity);
    }
    let mut words = bytes[header..]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| f32::from_le_bytes(*word));
    let mut faces = Vec::with_capacity(count);
    for _ in 0..count {
        faces.push(std::array::from_fn(|_| {
            Vec3::new(
                words.next().unwrap(),
                words.next().unwrap() + root,
                words.next().unwrap(),
            )
        }));
    }
    let (bounds, rim_faces) = rim(&faces).ok_or(SolidError::Damaged)?;
    let rooms = match room_faces {
        0 => None,
        _ => {
            let end = count - rim_faces;
            let start = end.checked_sub(room_faces).ok_or(SolidError::Damaged)?;
            Some(extent(&faces[start..end]))
        }
    };
    let mesh = SolidMesh::new(&faces).map_err(SolidError::Mesh)?;
    Ok(Square {
        mesh,
        bounds,
        rooms,
    })
}

fn extent(faces: &[[Vec3; 3]]) -> Extent {
    let corners = faces.iter().flatten().copied();
    Extent {
        low: corners.clone().fold(Vec3::INFINITY, Vec3::min),
        high: corners.fold(Vec3::NEG_INFINITY, Vec3::max),
    }
}

// AFSOLID1 keeps crossing faces whole. Only its last four runs of upright quads
// follow the cut exactly, in west, east, north, south order. AFSOLID2 has the rooms just before them.
fn rim(faces: &[[Vec3; 3]]) -> Option<(Rect, usize)> {
    let mut quads = faces.rchunks_exact(2).peekable();
    let mut count = 0;
    let mut edges = [0.; 4];
    for (index, axis) in [2, 2, 0, 0].into_iter().enumerate() {
        let edge = quads.peek()?[0][0][axis];
        let mut found = false;
        while let Some(&[[a, b, c], [d, e, f]]) = quads.peek() {
            if a[axis] != edge
                || b[axis] != edge
                || a != d
                || c != e
                || b.xz() != c.xz()
                || a.xz() != f.xz()
                || c.y <= b.y
                || f.y <= a.y
            {
                break;
            }
            quads.next();
            count += 2;
            found = true;
        }
        if !found {
            return None;
        }
        edges[index] = edge;
    }
    let [south, north, east, west] = edges;
    (west < east && north < south).then(|| (Rect::new(west, north, east, south), count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Scratch;

    fn file() -> Vec<u8> {
        file_with_rooms(&[])
    }

    fn file_with_rooms(rooms: &[[Vec3; 3]]) -> Vec<u8> {
        let p = Vec3::new;
        let mut faces = vec![[p(-99., 0., -99.), p(99., 0., 99.), p(99., 0., -99.)]];
        faces.extend(rooms);
        for (a, b) in [
            (p(-8., 0., 16.), p(-8., 0., -3.)),
            (p(5., 0., -3.), p(5., 0., 16.)),
            (p(-8., 0., -3.), p(5., 0., -3.)),
            (p(5., 0., 16.), p(-8., 0., 16.)),
        ] {
            let up = Vec3::Y * 3.;
            faces.extend([[a, b, b + up], [a, b + up, a + up]]);
        }
        let mut bytes = if rooms.is_empty() {
            b"AFSOLID1".to_vec()
        } else {
            b"AFSOLID2".to_vec()
        };
        bytes.extend([0; 32]);
        bytes.extend((faces.len() as u32).to_le_bytes());
        if !rooms.is_empty() {
            bytes.extend((rooms.len() as u32).to_le_bytes());
        }
        for v in faces.into_iter().flatten() {
            bytes.extend(v.to_array().into_iter().flat_map(f32::to_le_bytes));
        }
        bytes
    }

    #[test]
    fn a_file_of_another_city_is_refused() {
        assert!(matches!(
            decode(&file(), &"ff".repeat(32), 0.),
            Err(SolidError::WrongCity)
        ));
    }

    #[test]
    fn a_cut_file_is_damaged() {
        let mut bytes = file();
        bytes.pop();
        assert!(matches!(
            decode(&bytes, &"00".repeat(32), 0.),
            Err(SolidError::Damaged)
        ));
    }

    #[test]
    fn indoors_begins_behind_the_glass_and_ends_with_the_rooms() {
        let p = Vec3::new;
        // The threshold lies on this side of the glass, the hall on the other.
        let threshold = [p(-2., 0., -3.), p(2., 0., -3.), p(2., 0., -1.)];
        let hall = [p(-6., 0., -60.), p(4., 0., -60.), p(4., 9., -3.)];
        let bytes = file_with_rooms(&[threshold, hall]);
        let square = decode(&bytes, &"00".repeat(32), 0.).unwrap();
        assert_eq!(square.bounds, Rect::new(-8., -3., 5., 16.));
        let rooms = Extent {
            low: p(-6., 0., -60.),
            high: p(4., 9., -1.),
        };
        assert_eq!(square.rooms, Some(rooms));
        for (at, indoors) in [
            (p(0., 0., -2.), false),
            (p(0., 0., -4.), true),
            (p(0., 0., -61.), false),
            (p(0., 10., -4.), false),
            (p(-7., 0., -4.), false),
        ] {
            assert_eq!(square.is_indoors(at), indoors, "{at}");
        }
        assert_eq!(square.reach_m(p(0., 0., 5.)), None);
        assert_eq!(square.reach_m(p(0., 0., -5.)), Some(HALL_REACH_M));
        assert_eq!(square.reach_m(p(0., 0., -50.)), Some(PASSAGE_REACH_M));
    }

    #[test]
    fn more_room_triangles_than_the_file_holds_are_damage() {
        let hall = [Vec3::ZERO, Vec3::X, Vec3::Z];
        let mut bytes = file_with_rooms(&[hall]);
        bytes[HEADER..HEADER + ROOMS_COUNT].copy_from_slice(&99_u32.to_le_bytes());
        assert!(matches!(
            decode(&bytes, &"00".repeat(32), 0.),
            Err(SolidError::Damaged)
        ));
    }

    #[test]
    fn a_missing_file_names_its_path() {
        let scratch = Scratch::new("foot-solid");
        let path = scratch.0.join("missing");
        assert!(matches!(read_solid(&path,"",0.),Err(SolidError::Missing(p)) if p==path));
    }

    #[test]
    fn the_rim_defines_the_square_and_the_root_is_applied_once() {
        let square = decode(&file(), &"00".repeat(32), 120.).unwrap();
        assert_eq!(square.bounds, Rect::new(-8., -3., 5., 16.));
        let (y, _) = square.mesh.floor(Vec3::new(1., 120., 0.), 1., 1.).unwrap();
        assert!((y - 120.).abs() < 0.001);
    }
}

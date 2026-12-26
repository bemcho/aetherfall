use std::{
    fmt,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use bevy::{
    prelude::*,
    shape::Ray3d,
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
}

impl Square {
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
const FACE: usize = 36;
const MAX_BYTES: usize = HEADER + 1_500_000 * FACE;

fn read_solid(path: &Path, register: &str, root: f32) -> Result<Square, SolidError> {
    let file = File::open(path).map_err(|_| SolidError::Missing(path.into()))?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| SolidError::Damaged)?;
    decode(&bytes, register, root)
}

fn decode(bytes: &[u8], register: &str, root: f32) -> Result<Square, SolidError> {
    if bytes.len() < HEADER || bytes.len() > MAX_BYTES || &bytes[..8] != b"AFSOLID1" {
        return Err(SolidError::Damaged);
    }
    let count = u32::from_le_bytes(bytes[40..HEADER].try_into().unwrap()) as usize;
    if count.checked_mul(FACE) != Some(bytes.len() - HEADER) {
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
    let mut words = bytes[HEADER..]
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
    let bounds = rim(&faces).ok_or(SolidError::Damaged)?;
    let mesh = SolidMesh::new(&faces).map_err(SolidError::Mesh)?;
    Ok(Square { mesh, bounds })
}

// AFSOLID1 keeps crossing faces whole. Only its last four runs of upright quads
// follow the cut exactly, in west, east, north, south order.
fn rim(faces: &[[Vec3; 3]]) -> Option<Rect> {
    let mut quads = faces.rchunks_exact(2).peekable();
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
            found = true;
        }
        if !found {
            return None;
        }
        edges[index] = edge;
    }
    let [south, north, east, west] = edges;
    (west < east && north < south).then(|| Rect::new(west, north, east, south))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Scratch;

    fn file() -> Vec<u8> {
        let p = Vec3::new;
        let mut faces = vec![[p(-99., 0., -99.), p(99., 0., 99.), p(99., 0., -99.)]];
        for (a, b) in [
            (p(-8., 0., 16.), p(-8., 0., -3.)),
            (p(5., 0., -3.), p(5., 0., 16.)),
            (p(-8., 0., -3.), p(5., 0., -3.)),
            (p(5., 0., 16.), p(-8., 0., 16.)),
        ] {
            let up = Vec3::Y * 3.;
            faces.extend([[a, b, b + up], [a, b + up, a + up]]);
        }
        let mut bytes = b"AFSOLID1".to_vec();
        bytes.extend([0; 32]);
        bytes.extend((faces.len() as u32).to_le_bytes());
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

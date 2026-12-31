//! Where the island's own surface ends every look from above, as a coarse grid. The sun's shadow
//! maps leave out what throws its shadow only past that end (`preview_light/caster_planes.rs`).
//!
//! The island is no closed body. Where other parts stand on it, it has only its underside, and
//! what is seen between those parts lies deeper than the ground beside them. So a cell tells which
//! of its faces it has, and it is trusted only as far as the faces over and under every half metre
//! of it bear that out.
//!
//! **What goes unnoticed.** In level and sloping faces, a gap narrower than [`COLUMN_M`]. Upright
//! faces are not looked at, so an opening in an upright wall of the island goes unnoticed at any
//! size, and a look that enters by it can go on past the end told here. Today's island has such
//! openings. In today's city other opaque parts, mostly the cliff, stopped every such look that was
//! tried, but nothing in the game checks that they do. So a new city release needs the check against
//! the real city again: some opaque part must stop every look before its beam's end.

use std::ops::RangeInclusive;

use bevy::{
    gltf::gltf::{self, material::AlphaMode},
    math::Affine3A,
    prelude::*,
    shape::Aabb3d,
};

use super::{MOST_CELLS, Triangle, TurningParts, append_faces};

const CELL_M: f32 = 8.0;
const COLUMN_M: f32 = 0.5;
const COLUMNS_A_SIDE: i32 = 16;
/// Thinner rock may be two faces of one step that hardly miss each other.
const LEAST_ROCK_M: f32 = 2.0;
/// How far past its edges a face still counts, so that two faces leave no gap along their edge.
const EDGE_SHARE: f32 = 1e-4;
/// The lowest place that takes the sun's shadows, from the island's origin: the foot of the real
/// waterfall, `BOX_LOW` of home_waterfall.wesl. The city's own parts end at -154 m.
const WATER_FOOT_M: f32 = -330.0;

/// One opaque face of the island, in the world.
#[derive(Clone, Copy)]
pub(super) struct Face {
    corners: Triangle,
    two_sided: bool,
}

impl Face {
    fn normal(&self) -> Vec3 {
        let [a, b, c] = self.corners;
        (b - a).cross(c - a)
    }
}

/// The opaque faces of the island's GLB, standing as `placed`; none where it cannot be read. What
/// turns is left out: it covers one place now and another later.
pub(super) fn island_faces(
    glb: &super::PartModel<'_>,
    placed: Affine3A,
    turning: &TurningParts,
) -> Option<Vec<Face>> {
    let scene = glb.scene()?;
    let mut faces = Vec::new();
    for node in scene.nodes() {
        add_node(&node, placed, &glb.binary, turning, &mut faces)?;
    }
    Some(faces)
}

fn add_node(
    node: &gltf::Node,
    parent: Affine3A,
    binary: &[u8],
    turning: &TurningParts,
    faces: &mut Vec<Face>,
) -> Option<()> {
    if node
        .name()
        .is_some_and(|name| turning.axis_of(name).is_some())
    {
        return Some(());
    }
    let local = Mat4::from_cols_array_2d(&node.transform().matrix());
    let standing = parent * Affine3A::from_mat4(local);
    for primitive in node.mesh().into_iter().flat_map(|mesh| mesh.primitives()) {
        let material = primitive.material();
        let triangles = primitive.mode() == gltf::mesh::Mode::Triangles;
        if !triangles || material.alpha_mode() != AlphaMode::Opaque {
            continue;
        }
        let two_sided = material.double_sided();
        append_faces(&primitive, binary, standing, faces, |corners| Face {
            corners,
            two_sided,
        })?;
    }
    for child in node.children() {
        add_node(&child, standing, binary, turning, faces)?;
    }
    Some(())
}

/// The heights between which a cell is solid under every one of its columns.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rock {
    bottom_m: f32,
    top_m: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cell {
    /// Some column has no face of the island.
    Open,
    /// Every column has one, the lowest of them at `lowest_m`.
    Covered { lowest_m: f32, rock: Option<Rock> },
}

/// What a look has passed so far on its way down, the best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Way {
    /// Only rock lay under it: it is still over the island's top or has met it.
    OverRock,
    /// Somewhere the island had only its underside: it may be in the hollow over that.
    OverGaps,
    /// Somewhere the island was open: it may be under it.
    BesideTheIsland,
}

#[derive(Debug, PartialEq)]
pub(crate) struct Ground {
    first: IVec2,
    size: IVec2,
    cells: Vec<Cell>,
    /// Summed-area table of open cells (x) and gaps (y), with a zero top row
    /// and left column. Derived from the cells, never stored in the disk cache.
    openings: Vec<UVec2>,
    highest_m: f32,
    lowest_m: f32,
    /// Once a look has passed a gap, it must be below every face to be hidden.
    /// This is the highest of those per-cell limits, including the island foot.
    highest_floor_m: f32,
}

impl Ground {
    fn from_cells(
        first: IVec2,
        size: IVec2,
        cells: Vec<Cell>,
        highest_m: f32,
        lowest_m: f32,
    ) -> Self {
        let width = size.x as usize;
        let stride = width + 1;
        let mut openings = vec![UVec2::ZERO; stride * (size.y as usize + 1)];
        let mut highest_floor_m = lowest_m;
        for (z, row) in cells.chunks_exact(width).enumerate() {
            let mut count = UVec2::ZERO;
            for (x, cell) in row.iter().enumerate() {
                match cell {
                    Cell::Open => count.x += 1,
                    Cell::Covered { lowest_m, rock } => {
                        highest_floor_m = highest_floor_m.max(*lowest_m);
                        count.y += u32::from(rock.is_none());
                    }
                }
                let above = z * stride + x + 1;
                openings[above + stride] = openings[above] + count;
            }
        }
        Self {
            first,
            size,
            cells,
            openings,
            highest_m,
            lowest_m,
            highest_floor_m,
        }
    }

    pub(super) fn encoded_capacity(&self) -> usize {
        24 + self.cells.len() * 13
    }

    pub(super) fn encode(&self, bytes: &mut Vec<u8>) {
        super::cache::put_grid(bytes, self.first, self.size);
        bytes.extend(self.highest_m.to_le_bytes());
        bytes.extend(self.lowest_m.to_le_bytes());
        for &cell in &self.cells {
            match cell {
                Cell::Open => bytes.push(0),
                Cell::Covered { lowest_m, rock } => {
                    bytes.push(if rock.is_some() { 2 } else { 1 });
                    bytes.extend(lowest_m.to_le_bytes());
                    if let Some(rock) = rock {
                        bytes.extend(rock.bottom_m.to_le_bytes());
                        bytes.extend(rock.top_m.to_le_bytes());
                    }
                }
            }
        }
    }

    pub(super) fn decode(input: &mut super::cache::Input) -> Option<Self> {
        let (first, size, count) =
            input.grid(MOST_CELLS / (COLUMNS_A_SIDE * COLUMNS_A_SIDE) as usize)?;
        let highest_m = input.height()?;
        let lowest_m = input.height()?;
        let mut cells = Vec::with_capacity(count);
        for _ in 0..count {
            cells.push(match input.take()? {
                [0] => Cell::Open,
                [1] => Cell::Covered {
                    lowest_m: input.height()?,
                    rock: None,
                },
                [2] => Cell::Covered {
                    lowest_m: input.height()?,
                    rock: Some(Rock {
                        bottom_m: input.height()?,
                        top_m: input.height()?,
                    }),
                },
                _ => return None,
            });
        }
        Some(Self::from_cells(first, size, cells, highest_m, lowest_m))
    }

    /// The ground of an island with its origin at `origin_m`, in a city whose lowest corner is at
    /// `city_foot_m`. None without a face, or with faces too far apart for a city.
    pub(super) fn of(faces: &[Face], origin_m: f32, city_foot_m: f32) -> Option<Self> {
        let columns = Columns::of(faces)?;
        let highest_m = faces
            .iter()
            .flat_map(|face| face.corners)
            .fold(f32::MIN, |highest, corner| highest.max(corner.y));
        let size = columns.size / COLUMNS_A_SIDE;
        let cells = (0..size.y)
            .flat_map(|south| (0..size.x).map(move |east| IVec2::new(east, south)))
            .map(|cell| columns.cell(cell))
            .collect();
        Some(Self::from_cells(
            columns.first / COLUMNS_A_SIDE,
            size,
            cells,
            highest_m,
            city_foot_m.min(origin_m + WATER_FOOT_M),
        ))
    }

    /// Nothing of the island stands higher.
    pub(crate) fn highest_m(&self) -> f32 {
        self.highest_m
    }

    /// Nothing that takes a shadow lies lower.
    pub(crate) fn lowest_m(&self) -> f32 {
        self.lowest_m
    }

    pub(crate) fn highest_floor_m(&self) -> f32 {
        self.highest_floor_m
    }

    /// The way of a look through this space.
    pub(crate) fn way_through(&self, space: &Aabb3d) -> Way {
        if space.min.y > self.highest_m {
            return Way::OverRock;
        }
        let cell = |xz: Vec2| (xz / CELL_M).floor().as_ivec2() - self.first;
        let low = cell(space.min.xz());
        let high = cell(space.max.xz());
        if low.min_element() < 0 || high.cmpge(self.size).any() {
            return Way::BesideTheIsland;
        }
        // Both corner cells count, even when the box ends exactly on a grid line.
        // Subtract the counts north of the box from the same strip through its last row.
        let strip = |row: i32| {
            let start = (row * (self.size.x + 1)) as usize;
            self.openings[start + high.x as usize + 1] - self.openings[start + low.x as usize]
        };
        let count = strip(high.y + 1) - strip(low.y);
        if count.x != 0 {
            Way::BesideTheIsland
        } else if count.y != 0 {
            Way::OverGaps
        } else {
            Way::OverRock
        }
    }

    /// Whether every look that came this way has ended before it is anywhere in this space.
    pub(crate) fn hides(&self, space: &Aabb3d, way: Way) -> bool {
        if space.max.y < self.lowest_m {
            return true;
        }
        if way == Way::BesideTheIsland {
            return false;
        }
        // One of the two conditions must hold over the entire box. Different
        // cells satisfying different conditions are not enough.
        let mut inside_rock = way == Way::OverRock;
        let mut below_faces = space.max.y < self.highest_floor_m;
        if !inside_rock && !below_faces {
            return false;
        }
        for cell in self.cells_under(space) {
            let Cell::Covered { lowest_m, rock } = cell else {
                return false;
            };
            below_faces &= space.max.y < lowest_m;
            inside_rock &=
                rock.is_some_and(|rock| space.max.y < rock.top_m && space.min.y > rock.bottom_m);
            if !inside_rock && !below_faces {
                return false;
            }
        }
        true
    }

    /// The cells over and under the space, open ones past the grid.
    fn cells_under(&self, space: &Aabb3d) -> impl Iterator<Item = Cell> {
        let cell_at = |along: f32| (along / CELL_M).floor() as i32;
        let east = cell_at(space.min.x)..=cell_at(space.max.x);
        let south = cell_at(space.min.z)..=cell_at(space.max.z);
        south.flat_map(move |z| east.clone().map(move |x| self.cell(IVec2::new(x, z))))
    }

    fn cell(&self, cell: IVec2) -> Cell {
        let at = cell - self.first;
        if at.cmplt(IVec2::ZERO).any() || at.cmpge(self.size).any() {
            return Cell::Open;
        }
        self.cells[(at.y * self.size.x + at.x) as usize]
    }
}

/// The island's faces over each other in one column of half a metre.
#[derive(Clone, Copy)]
struct Column {
    /// The lowest face that looks up.
    top_m: f32,
    /// The highest face under that one that looks down.
    bottom_m: f32,
    /// The lowest face that ends a look from above.
    lowest_m: f32,
}

impl Column {
    const EMPTY: Self = Self {
        top_m: f32::INFINITY,
        bottom_m: f32::NEG_INFINITY,
        lowest_m: f32::INFINITY,
    };
}

/// `size` columns from the column `first`, row by row; both are whole cells.
struct Columns {
    first: IVec2,
    size: IVec2,
    columns: Vec<Column>,
}

impl Columns {
    fn of(faces: &[Face]) -> Option<Self> {
        let corners = || faces.iter().flat_map(|face| face.corners);
        let low = corners().map(Vec3::xz).reduce(Vec2::min)?;
        let high = corners().map(Vec3::xz).reduce(Vec2::max)?;
        let first = (low / CELL_M).floor().as_ivec2() * COLUMNS_A_SIDE;
        let end = ((high / CELL_M).floor().as_ivec2() + IVec2::ONE) * COLUMNS_A_SIDE;
        let size = end - first;
        let count = usize::try_from(size.x)
            .ok()?
            .checked_mul(usize::try_from(size.y).ok()?)
            .filter(|&count| count <= MOST_CELLS)?;
        let mut columns = Self {
            first,
            size,
            columns: vec![Column::EMPTY; count],
        };
        // Every top first: which underside counts depends on it.
        for face in faces {
            columns.lower_the_tops(face);
        }
        for face in faces {
            columns.raise_the_bottoms(face);
        }
        Some(columns)
    }

    fn lower_the_tops(&mut self, face: &Face) {
        let looks_up = face.normal().y > 0.0;
        if !(looks_up || face.two_sided) {
            return;
        }
        self.for_each_column_under(face, |column, heights| {
            let height_m = *heights.start();
            column.lowest_m = column.lowest_m.min(height_m);
            if looks_up {
                column.top_m = column.top_m.min(height_m);
            }
        });
    }

    fn raise_the_bottoms(&mut self, face: &Face) {
        if face.normal().y >= 0.0 {
            return;
        }
        self.for_each_column_under(face, |column, heights| {
            if *heights.start() < column.top_m {
                column.bottom_m = column.bottom_m.max(*heights.end());
            }
        });
    }

    /// Calls `take` with every column whose middle the face covers and the heights of the face's
    /// plane over that column, as far as the face itself reaches.
    fn for_each_column_under(
        &mut self,
        face: &Face,
        mut take: impl FnMut(&mut Column, RangeInclusive<f32>),
    ) {
        let [a, b, c] = face.corners;
        let [from_a_to_b, from_a_to_c] = [b - a, c - a];
        let area = from_a_to_b.xz().perp_dot(from_a_to_c.xz());
        // Seen from above an upright face is a line.
        if area.abs() < 1e-9 {
            return;
        }
        let normal = face.normal();
        let swing_m = (normal.x.abs() + normal.z.abs()) / normal.y.abs() * COLUMN_M / 2.0;
        let lowest_m = a.y.min(b.y).min(c.y);
        let highest_m = a.y.max(b.y).max(c.y);
        let [low, high] = [
            a.xz().min(b.xz()).min(c.xz()),
            a.xz().max(b.xz()).max(c.xz()),
        ]
        .map(|corner| (corner / COLUMN_M).floor().as_ivec2() - self.first);
        for south in low.y..=high.y {
            for east in low.x..=high.x {
                let at = IVec2::new(east, south);
                let middle = ((self.first + at).as_vec2() + 0.5) * COLUMN_M;
                let from_a = middle - a.xz();
                let to_b = from_a.perp_dot(from_a_to_c.xz()) / area;
                let to_c = from_a_to_b.xz().perp_dot(from_a) / area;
                if to_b < -EDGE_SHARE || to_c < -EDGE_SHARE || to_b + to_c > 1.0 + EDGE_SHARE {
                    continue;
                }
                let height_m = a.y + from_a_to_b.y * to_b + from_a_to_c.y * to_c;
                let heights =
                    (height_m - swing_m).max(lowest_m)..=(height_m + swing_m).min(highest_m);
                take(
                    &mut self.columns[(south * self.size.x + east) as usize],
                    heights,
                );
            }
        }
    }

    /// The cell at `cell` cells from the first.
    fn cell(&self, cell: IVec2) -> Cell {
        let corner = cell * COLUMNS_A_SIDE;
        let columns = || {
            (corner.y..corner.y + COLUMNS_A_SIDE).flat_map(move |south| {
                let row = (south * self.size.x + corner.x) as usize;
                &self.columns[row..row + COLUMNS_A_SIDE as usize]
            })
        };
        if columns().any(|column| column.lowest_m == f32::INFINITY) {
            return Cell::Open;
        }
        let lowest_m = columns().fold(f32::INFINITY, |low, column| low.min(column.lowest_m));
        let whole = columns().all(|column| column.top_m.is_finite() && column.bottom_m.is_finite());
        let rock = Rock {
            bottom_m: columns().fold(f32::NEG_INFINITY, |high, column| high.max(column.bottom_m)),
            top_m: columns().fold(f32::INFINITY, |low, column| low.min(column.top_m)),
        };
        Cell::Covered {
            lowest_m,
            rock: (whole && rock.top_m - rock.bottom_m >= LEAST_ROCK_M).then_some(rock),
        }
    }
}

/// Islands for the tests of what looks at them.
#[cfg(test)]
pub(super) mod made {
    use super::*;

    /// A face that is seen from both sides, as all of the shipped island's are.
    pub(in super::super) fn face(corners: Triangle) -> Face {
        Face {
            corners,
            two_sided: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{made::face, *};

    const TOP_M: f32 = 100.0;
    const UNDERSIDE_M: f32 = 40.0;

    #[test]
    fn beam_queries_match_scanning_every_cell_across_grid_edges_and_gaps() {
        let rock = Cell::Covered {
            lowest_m: 5.0,
            rock: Some(Rock {
                bottom_m: 10.0,
                top_m: TOP_M,
            }),
        };
        let gap = Cell::Covered {
            lowest_m: UNDERSIDE_M,
            rock: None,
        };
        let ground = Ground::from_cells(
            IVec2::new(-2, -1),
            IVec2::new(4, 3),
            [
                [rock, gap, rock, rock],
                [rock, rock, rock, Cell::Open],
                [gap, rock, gap, rock],
            ]
            .concat(),
            TOP_M,
            WATER_FOOT_M,
        );
        let edges = [
            -16.01, -16.0, -8.001, -8.0, -0.01, 0.0, 7.99, 8.0, 15.99, 16.0,
        ];
        let spans = edges
            .iter()
            .enumerate()
            .flat_map(|(i, &low)| edges[i..].iter().map(move |&high| (low, high)));
        for (west, east) in spans.clone() {
            for (north, south) in spans.clone() {
                for height in [-331.0, 4.0, 5.0, 10.0, 30.0, 40.0, 99.0, 100.0, 101.0] {
                    let space = Aabb3d {
                        min: Vec3::new(west, height, north).into(),
                        max: Vec3::new(east, height + 1.0, south).into(),
                    };
                    assert_matches_scan(&ground, &space);
                }
            }
        }
    }

    fn assert_matches_scan(ground: &Ground, space: &Aabb3d) {
        let cells = || ground.cells_under(space);
        let expected = if space.min.y > ground.highest_m {
            Way::OverRock
        } else if cells().any(|cell| cell == Cell::Open) {
            Way::BesideTheIsland
        } else if cells().any(|cell| matches!(cell, Cell::Covered { rock: None, .. })) {
            Way::OverGaps
        } else {
            Way::OverRock
        };
        assert_eq!(ground.way_through(space), expected, "{space:?}");
        let inside_rock = cells().all(|cell| {
            matches!(cell, Cell::Covered { rock: Some(rock), .. }
            if space.max.y < rock.top_m && space.min.y > rock.bottom_m)
        });
        let below_faces = cells().all(|cell| {
            matches!(cell, Cell::Covered { lowest_m, .. }
            if space.max.y < lowest_m)
        });
        for way in [Way::OverRock, Way::OverGaps, Way::BesideTheIsland] {
            let hidden = space.max.y < ground.lowest_m
                || match way {
                    Way::OverRock => inside_rock || below_faces,
                    Way::OverGaps => below_faces,
                    Way::BesideTheIsland => false,
                };
            assert_eq!(ground.hides(space, way), hidden, "{way:?} {space:?}");
        }
    }

    /// A level square between two corners, looking up.
    fn floor(low: Vec2, high: Vec2, height_m: f32) -> [Triangle; 2] {
        let at = |x: f32, z: f32| Vec3::new(x, height_m, z);
        [
            [at(low.x, low.y), at(low.x, high.y), at(high.x, high.y)],
            [at(high.x, high.y), at(high.x, low.y), at(low.x, low.y)],
        ]
    }

    /// The same square looking down.
    fn ceiling(low: Vec2, high: Vec2, height_m: f32) -> [Triangle; 2] {
        floor(low, high, height_m).map(|[a, b, c]| [c, b, a])
    }

    fn ground_of(faces: impl IntoIterator<Item = Triangle>) -> Ground {
        let faces: Vec<Face> = faces.into_iter().map(face).collect();
        Ground::of(&faces, 0.0, 0.0).expect("faces make a ground")
    }

    /// Three cells in a row: rock, a gap with only its underside, and nothing at all but a face far
    /// to the east that keeps the grid that wide.
    fn rock_gap_and_nothing() -> Ground {
        let cell = |east: f32| (Vec2::new(east, 0.0), Vec2::new(east + CELL_M, CELL_M));
        let (rock, gap, far) = (cell(0.0), cell(CELL_M), cell(3.0 * CELL_M));
        ground_of(
            [
                floor(rock.0, rock.1, TOP_M),
                ceiling(rock.0, rock.1, UNDERSIDE_M),
                ceiling(gap.0, gap.1, UNDERSIDE_M),
                floor(far.0, far.1, TOP_M),
            ]
            .into_iter()
            .flatten(),
        )
    }

    /// A space 2 m wide round a point.
    fn round(east: f32, height_m: f32) -> Aabb3d {
        Aabb3d::new(Vec3::new(east, height_m, 4.0), Vec3::ONE)
    }

    #[test]
    fn a_floor_looks_up_and_a_ceiling_down() {
        let [low, high] = [Vec2::ZERO, Vec2::ONE];
        assert!(
            floor(low, high, 0.0)
                .map(face)
                .iter()
                .all(|face| face.normal().y > 0.0)
        );
        assert!(
            ceiling(low, high, 0.0)
                .map(face)
                .iter()
                .all(|face| face.normal().y < 0.0)
        );
    }

    #[test]
    fn a_cell_is_rock_a_gap_or_open() {
        let ground = rock_gap_and_nothing();
        let rock = Rock {
            bottom_m: UNDERSIDE_M,
            top_m: TOP_M,
        };
        assert_eq!(
            ground.cell(IVec2::ZERO),
            Cell::Covered {
                lowest_m: UNDERSIDE_M,
                rock: Some(rock)
            }
        );
        assert_eq!(
            ground.cell(IVec2::X),
            Cell::Covered {
                lowest_m: UNDERSIDE_M,
                rock: None
            }
        );
        assert_eq!(ground.cell(IVec2::X * 2), Cell::Open);
        for past_the_grid in [IVec2::NEG_X, IVec2::Y, IVec2::X * 4] {
            assert_eq!(ground.cell(past_the_grid), Cell::Open);
        }
    }

    #[test]
    fn a_look_ends_in_rock_and_under_a_gaps_floor_but_nowhere_beside_the_island() {
        let ground = rock_gap_and_nothing();
        let [rock, gap, open] = [4.0, 12.0, 20.0];

        assert_eq!(ground.way_through(&round(rock, 90.0)), Way::OverRock);
        assert!(ground.hides(&round(rock, 90.0), Way::OverRock));
        assert!(!ground.hides(&round(rock, TOP_M), Way::OverRock));
        assert!(!ground.hides(&round(rock, 90.0), Way::OverGaps));

        assert_eq!(ground.way_through(&round(gap, 90.0)), Way::OverGaps);
        assert!(!ground.hides(&round(gap, 90.0), Way::OverGaps));
        assert!(ground.hides(&round(gap, 30.0), Way::OverGaps));

        assert_eq!(ground.way_through(&round(open, 90.0)), Way::BesideTheIsland);
        assert!(!ground.hides(&round(rock, 30.0), Way::BesideTheIsland));
        assert!(ground.hides(&round(open, WATER_FOOT_M - 2.0), Way::BesideTheIsland));
    }

    #[test]
    fn over_the_highest_face_every_way_is_clear() {
        let ground = rock_gap_and_nothing();
        assert_eq!(ground.way_through(&round(20.0, TOP_M + 2.0)), Way::OverRock);
    }

    #[test]
    fn the_gap_limit_includes_rock_floors_and_the_island_foot() {
        let cells = vec![
            Cell::Open,
            Cell::Covered {
                lowest_m: 4.0,
                rock: None,
            },
            Cell::Covered {
                lowest_m: 12.0,
                rock: Some(Rock {
                    bottom_m: 13.0,
                    top_m: 30.0,
                }),
            },
        ];
        let make =
            |foot| Ground::from_cells(IVec2::ZERO, IVec2::new(3, 1), cells.clone(), 30.0, foot);
        let ground = make(-10.0);
        assert_eq!(ground.highest_floor_m(), 12.0);
        assert!(ground.hides(&round(20.0, 10.0), Way::OverGaps));
        assert!(!ground.hides(&round(20.0, 11.0), Way::OverGaps));
        assert!(ground.hides(&round(20.0, 20.0), Way::OverRock));
        assert_eq!(make(14.0).highest_floor_m(), 14.0);
    }

    #[test]
    fn a_hole_of_one_column_opens_its_cell() {
        let end = Vec2::splat(CELL_M);
        let hole = Vec2::new(3.0, 3.0);
        let past = hole + COLUMN_M;
        let faces = [
            floor(Vec2::ZERO, Vec2::new(end.x, hole.y), TOP_M),
            floor(Vec2::new(0.0, hole.y), Vec2::new(hole.x, end.y), TOP_M),
            floor(Vec2::new(past.x, hole.y), end, TOP_M),
            floor(Vec2::new(hole.x, past.y), Vec2::new(past.x, end.y), TOP_M),
        ];
        let ground = ground_of(faces.into_iter().flatten());
        assert_eq!(ground.cell(IVec2::ZERO), Cell::Open);
    }

    #[test]
    fn under_an_overhang_only_the_lower_rock_counts() {
        let [low, high] = [Vec2::ZERO, Vec2::splat(CELL_M)];
        let ground = ground_of(
            [
                floor(low, high, TOP_M),
                ceiling(low, high, 90.0),
                floor(low, high, 70.0),
                ceiling(low, high, UNDERSIDE_M),
            ]
            .into_iter()
            .flatten(),
        );
        // In the open space between the two a look from the side goes on.
        assert!(!ground.hides(&round(4.0, 80.0), Way::OverRock));
        assert!(ground.hides(&round(4.0, 60.0), Way::OverRock));
    }

    #[test]
    fn a_slope_counts_with_its_lowest_height_in_every_column() {
        let slope = |x: f32, z: f32| Vec3::new(x, TOP_M + x, z);
        let top = [
            [slope(0.0, 0.0), slope(0.0, CELL_M), slope(CELL_M, CELL_M)],
            [slope(CELL_M, CELL_M), slope(CELL_M, 0.0), slope(0.0, 0.0)],
        ];
        let under = ceiling(Vec2::ZERO, Vec2::splat(CELL_M), UNDERSIDE_M);
        let ground = ground_of(top.into_iter().chain(under));
        let Cell::Covered {
            rock: Some(rock), ..
        } = ground.cell(IVec2::ZERO)
        else {
            panic!("a slope over an underside is rock");
        };
        assert!((rock.top_m - TOP_M).abs() < 1e-3, "{}", rock.top_m);
    }

    #[test]
    fn a_face_seen_from_one_side_only_ends_no_look_from_the_other() {
        let faces = ceiling(Vec2::ZERO, Vec2::splat(CELL_M), UNDERSIDE_M).map(|corners| Face {
            corners,
            two_sided: false,
        });
        let ground = Ground::of(&faces, 0.0, 0.0).unwrap();
        assert_eq!(ground.cell(IVec2::ZERO), Cell::Open);
    }

    #[test]
    fn no_face_or_faces_far_apart_make_no_ground() {
        assert!(Ground::of(&[], 0.0, 0.0).is_none());
        let far_apart = face([Vec3::ZERO, Vec3::X, Vec3::new(1e5, 0.0, 1e5)]);
        assert!(Ground::of(&[far_apart], 0.0, 0.0).is_none());
    }

    #[test]
    fn the_lowest_place_is_the_waterfalls_foot_or_a_deeper_part_of_the_city() {
        let faces = floor(Vec2::ZERO, Vec2::ONE, 1_600.0).map(face);
        let lowest_m = |city_foot_m| Ground::of(&faces, 1_600.0, city_foot_m).unwrap().lowest_m();
        assert_eq!(lowest_m(1_450.0), 1_600.0 + WATER_FOOT_M);
        assert_eq!(lowest_m(1_000.0), 1_000.0);
    }

    #[test]
    fn the_real_waterfall_ends_where_the_ground_takes_it_to() {
        const MARCH: &str = include_str!("../../../../../assets/shaders/home_waterfall.wesl");
        let box_low = MARCH
            .lines()
            .find_map(|line| line.strip_prefix("const BOX_LOW: vec3<f32> = vec3<f32>("))
            .expect("the march has a lowest corner");
        let foot = box_low.split(", ").nth(1).expect("the corner has a height");
        assert_eq!(foot.parse::<f32>(), Ok(WATER_FOOT_M));
    }
}

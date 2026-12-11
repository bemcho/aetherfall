//! Integer quantities and conversions used by the simulation.

pub type Tick = u32;
pub type Len = i64;
pub type Speed = i32;
pub type MilliHp = i64;
pub type Aether60 = i64;
pub type Lp = i32;
pub type PerMille = i32;

pub const TICK_HZ: u32 = 20;
pub const LEN_PER_M: Len = 10_000;
pub const LEN_PER_DM: Len = 1_000;
pub const CELL_LEN: Len = metres(2);
pub const MILLI_PER_HP: MilliHp = 1_000;
pub const AETHER60_PER_AETHER: Aether60 = 60;
pub const DIAGONAL_PM: PerMille = 707;

pub const fn metres(m: i64) -> Len {
    m * LEN_PER_M
}

pub const fn decimetres(dm: i64) -> Len {
    dm * LEN_PER_DM
}

pub const fn seconds(s: u32) -> Tick {
    s * TICK_HZ
}

pub const fn hp(points: i64) -> MilliHp {
    points * MILLI_PER_HP
}

pub const fn aether(points: i64) -> Aether60 {
    points * AETHER60_PER_AETHER
}

pub const fn speed_from_mps(mps: i32) -> Speed {
    mps * (LEN_PER_M / TICK_HZ as Len) as Speed
}

pub const fn speed_from_dm_per_s(dm: i32) -> Speed {
    dm * (LEN_PER_DM / TICK_HZ as Len) as Speed
}

pub const fn hp_per_tick(hp_per_s: i64) -> MilliHp {
    hp(hp_per_s) / TICK_HZ as i64
}

pub fn mul_pm(value: i64, pm: PerMille) -> i64 {
    value * i64::from(pm) / 1_000
}

pub fn isqrt(n: u64) -> u64 {
    if n < 2 {
        return n;
    }

    // Start Newton iteration at a power of two above the root.
    let bits = u64::BITS - n.leading_zeros();
    let mut root = 1_u64 << bits.div_ceil(2);
    loop {
        let next = (root + n / root) / 2;
        if next >= root {
            return root;
        }
        root = next;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Pos2 {
    pub x: Len,
    pub y: Len,
}

impl Pos2 {
    pub fn dist2(self, other: Pos2) -> i64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        dx * dx + dy * dy
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Pos3 {
    pub x: Len,
    pub y: Len,
    pub alt: Len,
}

impl Pos3 {
    pub fn dist2(self, other: Pos3) -> i64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        let dz = self.alt - other.alt;
        dx * dx + dy * dy + dz * dz
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Dir8 {
    N,
    NE,
    E,
    SE,
    S,
    SW,
    W,
    NW,
}

impl Dir8 {
    #[expect(dead_code, reason = "first used by Task 6")]
    pub(crate) const ALL: [Dir8; 8] = [
        Self::N,
        Self::NE,
        Self::E,
        Self::SE,
        Self::S,
        Self::SW,
        Self::W,
        Self::NW,
    ];

    pub(crate) fn offset(self) -> (i32, i32) {
        match self {
            Self::N => (0, -1),
            Self::NE => (1, -1),
            Self::E => (1, 0),
            Self::SE => (1, 1),
            Self::S => (0, 1),
            Self::SW => (-1, 1),
            Self::W => (-1, 0),
            Self::NW => (-1, -1),
        }
    }
}

pub fn step_vector(dir: Dir8, speed: Speed) -> Pos2 {
    let (dx, dy) = dir.offset();
    let speed = i64::from(speed);
    let step = if dx != 0 && dy != 0 {
        mul_pm(speed, DIAGONAL_PM)
    } else {
        speed
    };

    Pos2 {
        x: i64::from(dx) * step,
        y: i64::from(dy) * step,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_convert_as_the_spec_states() {
        assert_eq!(metres(1), 10_000);
        assert_eq!(decimetres(1), 1_000);
        assert_eq!(seconds(15), 300);
        assert_eq!(speed_from_dm_per_s(15), 750);
        assert_eq!(speed_from_dm_per_s(16), 800);
        assert_eq!(speed_from_mps(4), 2_000);
        assert_eq!(hp_per_tick(10), 500);
        assert_eq!(hp_per_tick(40), 2_000);
        assert_eq!(hp(3_000), 3_000_000);
        assert_eq!(aether(1), 60);
        assert_eq!(CELL_LEN, metres(2));
    }

    #[test]
    fn multiplying_truncates_toward_zero() {
        assert_eq!(mul_pm(8_000, 350), 2_800);
        assert_eq!(mul_pm(7, 500), 3);
        assert_eq!(mul_pm(-7, 500), -3);
    }

    #[test]
    fn the_integer_root_is_the_floor() {
        for (n, root) in [
            (0, 0),
            (1, 1),
            (15, 3),
            (16, 4),
            (17, 4),
            (u64::MAX, 4_294_967_295),
        ] {
            assert_eq!(isqrt(n), root);
        }
    }

    #[test]
    fn a_squared_distance_across_the_map_fits() {
        let a = Pos2 {
            x: -30_000_000,
            y: 0,
        };
        let b = Pos2 {
            x: 30_000_000,
            y: 0,
        };
        assert_eq!(a.dist2(b), 3_600_000_000_000_000);
        let a = Pos3 {
            x: 0,
            y: 0,
            alt: 30_000,
        };
        let b = Pos3 {
            x: 40_000,
            y: 0,
            alt: 0,
        };
        assert_eq!(a.dist2(b), 2_500_000_000);
    }

    #[test]
    fn the_eight_step_vectors_are_the_committed_table() {
        let expected = [
            (0, -2_000),
            (1_414, -1_414),
            (2_000, 0),
            (1_414, 1_414),
            (0, 2_000),
            (-1_414, 1_414),
            (-2_000, 0),
            (-1_414, -1_414),
        ];
        for (dir, (x, y)) in [
            Dir8::N,
            Dir8::NE,
            Dir8::E,
            Dir8::SE,
            Dir8::S,
            Dir8::SW,
            Dir8::W,
            Dir8::NW,
        ]
        .into_iter()
        .zip(expected)
        {
            assert_eq!(step_vector(dir, 2_000), Pos2 { x, y });
        }
        assert_eq!(
            step_vector(Dir8::SW, 3_711),
            Pos2 {
                x: -2_623,
                y: 2_623
            }
        );
    }
}

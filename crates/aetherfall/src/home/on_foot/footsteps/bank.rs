//! The approved walking takes and the voices of the square.
use bevy::prelude::*;
use gt_synth::XorShift64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ground {
    Paving,
    Stairs,
    Grass,
    Earth,
}

/// A draw swaps the chosen clip into the last slot. The next draw excludes it.
struct Pool(Vec<Handle<AudioSource>>);

impl Pool {
    fn take(&mut self, random: &mut XorShift64) -> Handle<AudioSource> {
        let last = self.0.len() - 1;
        let index = (random.next_f32() * last as f32) as usize;
        self.0.swap(index, last);
        self.0[last].clone()
    }
}

#[derive(Resource)]
pub(super) struct Bank {
    random: XorShift64,
    paving: Pool,
    stairs: Pool,
    grass: Pool,
    earth: Pool,
    crowd: Pool,
}

impl Bank {
    pub(super) fn new(sources: &mut Assets<AudioSource>) -> Self {
        macro_rules! takes {
            ($prefix:literal, $($n:literal),+) => {
                Pool(vec![$(sources.add(AudioSource {
                    bytes: include_bytes!(concat!("../../../../../../assets/audio/", $prefix, "-", $n, ".ogg"))
                        .as_slice().into(),
                })),+])
            };
        }
        // The current city has no confirmed plank or loose gravel footing.
        // Keep those recordings in the registry without loading them at startup.
        Self {
            random: XorShift64::new(0x7812_0abc),
            paving: takes!("footsteps/paving", 1, 2, 3, 4, 5, 6),
            stairs: takes!("footsteps/stairs", 1, 2, 3, 4, 5, 6, 7, 8),
            grass: takes!("footsteps/grass", 1, 2, 3, 4, 5, 6),
            earth: takes!("footsteps/earth", 1, 2, 3, 4, 5, 6, 7, 8),
            crowd: takes!("crowd/murmur", 1, 2, 3),
        }
    }

    pub(super) fn step(&mut self, ground: Ground) -> (Handle<AudioSource>, f32) {
        let pool = match ground {
            Ground::Paving => &mut self.paving,
            Ground::Stairs => &mut self.stairs,
            Ground::Grass => &mut self.grass,
            Ground::Earth => &mut self.earth,
        };
        (pool.take(&mut self.random), self.random.range(0.98, 1.02))
    }

    pub(super) fn conversation(&mut self) -> Handle<AudioSource> {
        self.crowd.take(&mut self.random)
    }

    pub(super) fn pause_s(&mut self) -> f32 {
        self.random.range(2., 6.)
    }
}

/// Only two court cells have verified turf and earth cues. Other floors,
/// including a bridge over the same ground, keep the ordinary stone sound.
/// Coordinates and the recorded heights are relative to the city root.
pub(super) fn surface_at(at: Vec3) -> Ground {
    const SIDE: usize = 128;
    const DATA: &[u8; 2 * SIDE * SIDE * 2] =
        include_bytes!("../../../../../../assets/audio/footstep-courts.bin");
    let (page, west) = if at.x < 0. { (0, -96.) } else { (1, 64.) };
    let x = (at.x - west) * 4.;
    let z = (at.z - 160.) * 4.;
    if !(0. ..SIDE as f32).contains(&x) || !(0. ..SIDE as f32).contains(&z) {
        return Ground::Paving;
    }
    let index = 2 * ((page * SIDE + z as usize) * SIDE + x as usize);
    let code = i16::from_le_bytes([DATA[index], DATA[index + 1]]);
    if code == 0 || (f32::from(code).abs() - at.y * 128.).abs() > 4. {
        Ground::Paving
    } else if code > 0 {
        Ground::Grass
    } else {
        Ground::Earth
    }
}

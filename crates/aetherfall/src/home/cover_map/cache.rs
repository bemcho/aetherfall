//! The two finished maps (city or gardens) and one intermediate garden grid.
//! All three include the island ground. The intermediate grid has no crowns,
//! clearance or slope, so another planting can reuse only the checked parts.
//! Fixed filenames bound disk use. Losing a file only costs a rebuild.

use std::{io, path::PathBuf, time::Instant};

use crate::home::cache_file;
use bevy::prelude::*;
use sha2::{Digest, Sha256};

use super::{Ground, HeightMap, MOST_CELLS, PartFile, Read, Scenery, TurningParts, is_replacement};

/// Bump for a change to the format or geometry rules, including which materials,
/// levels and swept faces count, sampling, clearance, slope or ground coverage.
// Ground now includes both the island and its separate paving seams.
const VERSION: &[u8] = b"aetherfall-camera-map-v2";
/// The height grid needs four bytes per cell. The island has at most one cell per
/// 256 columns, with a tag and at most three heights per cell.
const MAX_BYTES: usize = MOST_CELLS * 4 + MOST_CELLS / 256 * 13 + 128;

pub(super) use crate::home::cache_file::folder;

pub(super) fn matches_file(part: &PartFile, bytes: &[u8]) -> bool {
    part.digest
        .as_ref()
        .is_some_and(|digest| *digest == format!("{:x}", Sha256::digest(bytes)))
}

pub(super) struct Cache {
    pub(super) finished: Entry,
    pub(super) before_crowns: Option<Entry>,
}

pub(super) struct Entry {
    path: PathBuf,
    key: [u8; 32],
}

impl Cache {
    pub(super) fn new(folder: PathBuf, scenery: &Scenery, turning: &TurningParts) -> Option<Self> {
        let mut hash = Sha256::new();
        hash.update(VERSION);
        hash.update(scenery.parts.len().to_le_bytes());
        for part in &scenery.parts {
            let digest = part.digest.as_ref()?;
            if digest.len() != 64 {
                return None;
            }
            hash.update(digest);
            let path = part.path.to_string();
            hash.update(path.len().to_le_bytes());
            hash.update(path);
            for value in part.placed.to_cols_array() {
                hash.update(value.to_le_bytes());
            }
        }
        // Preserve the finished keys. The intermediate grid has its own tag
        // in place of the crown count and still depends on the turning axes.
        let before_crowns = (!scenery.crowns.is_empty()).then(|| {
            let mut parts = hash.clone();
            parts.update(b"before-crowns");
            Entry::new(folder.join("camera-garden-parts.bin"), parts, turning)
        });
        hash.update(scenery.crowns.len().to_le_bytes());
        for crown in &scenery.crowns {
            for value in crown
                .middle
                .into_iter()
                .chain([crown.radius_m, crown.half_height_m])
            {
                hash.update(value.to_le_bytes());
            }
        }
        let gardens = !scenery.crowns.is_empty()
            || scenery.parts.iter().any(|part| is_replacement(&part.path));
        let path = folder.join(if gardens {
            "camera-gardens.bin"
        } else {
            "camera-city.bin"
        });
        Some(Self {
            finished: Entry::new(path, hash, turning),
            before_crowns,
        })
    }
}

impl Entry {
    fn new(path: PathBuf, mut hash: Sha256, turning: &TurningParts) -> Self {
        for (node, axis) in turning.axes() {
            hash.update(node.len().to_le_bytes());
            hash.update(node);
            for value in axis.to_array() {
                hash.update(value.to_le_bytes());
            }
        }
        Self {
            path,
            key: hash.finalize().into(),
        }
    }

    pub(super) fn load(&self, started: Instant) -> Option<Read> {
        let payload = cache_file::read(&self.path, MAX_BYTES)?;
        let mut input = Input(&payload);
        if input.take::<32>()? != self.key {
            return None;
        }
        let triangles = usize::try_from(u64::from_le_bytes(input.take()?)).ok()?;
        let (first, size, count) = input.grid(MOST_CELLS)?;
        let ground = Ground::decode(&mut input)?;
        if input.0.len() != count * 4 {
            return None;
        }
        let heights: Vec<_> = input
            .0
            .as_chunks::<4>()
            .0
            .iter()
            .map(|word| f32::from_le_bytes(*word))
            .collect();
        if heights.iter().any(|value| !value.is_finite()) {
            return None;
        }
        Some(Read {
            map: HeightMap {
                first,
                size,
                heights,
            },
            ground: Some(ground),
            triangles,
            seconds: started.elapsed().as_secs_f32(),
        })
    }

    pub(super) fn save(&self, read: &Read) {
        if let Some(ground) = &read.ground
            && let Err(error) = self.store(&read.map, ground, read.triangles)
        {
            debug!(
                "Home camera map cache: could not store {}: {error}",
                self.path.display()
            );
        }
    }

    pub(super) fn store(
        &self,
        map: &HeightMap,
        ground: &Ground,
        triangles: usize,
    ) -> io::Result<()> {
        let mut payload =
            Vec::with_capacity(map.heights.len() * 4 + ground.encoded_capacity() + 56);
        payload.extend(self.key);
        payload.extend((triangles as u64).to_le_bytes());
        put_grid(&mut payload, map.first, map.size);
        ground.encode(&mut payload);
        for height in &map.heights {
            payload.extend(height.to_le_bytes());
        }
        cache_file::store(&self.path, "camera", &payload)
    }
}

pub(super) fn put_grid(bytes: &mut Vec<u8>, first: IVec2, size: IVec2) {
    for value in [first.x, first.y, size.x, size.y] {
        bytes.extend(value.to_le_bytes());
    }
}

/// All dimensions are checked before allocating either grid.
pub(super) struct Input<'a>(&'a [u8]);

impl Input<'_> {
    pub(super) fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (word, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*word)
    }

    pub(super) fn height(&mut self) -> Option<f32> {
        let value = f32::from_le_bytes(self.take()?);
        value.is_finite().then_some(value)
    }

    pub(super) fn grid(&mut self, limit: usize) -> Option<(IVec2, IVec2, usize)> {
        let mut pair = || {
            Some(IVec2::new(
                i32::from_le_bytes(self.take()?),
                i32::from_le_bytes(self.take()?),
            ))
        };
        let first = pair()?;
        let size = pair()?;
        let count = i64::from(size.x) * i64::from(size.y);
        if size.min_element() <= 0
            || count > limit as i64
            || first.as_i64vec2().abs().max_element() > MOST_CELLS as i64
        {
            return None;
        }
        Some((first, size, count as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        home::cover_map::{CoverMap, Crown},
        tests::Scratch,
    };
    use std::fs::{self, File};

    fn landscape() -> Scenery {
        Scenery {
            parts: vec![PartFile {
                path: "city://modules/detail/island.glb".into(),
                placed: default(),
                digest: Some("a".repeat(64)),
            }],
            crowns: vec![Crown {
                middle: [4., 7., -3.],
                radius_m: 2.,
                half_height_m: 3.,
            }],
        }
    }

    #[test]
    fn a_changed_crown_replaces_only_the_garden_cache() {
        let scratch = Scratch::new("cover-cache-crowns");
        let turning = TurningParts::shipped();
        let cache = |scene: &Scenery| Cache::new(scratch.0.clone(), scene, &turning).unwrap();
        let mut scene = landscape();
        let gardens = cache(&scene);
        let parts = gardens.before_crowns.unwrap();
        scene.crowns[0].radius_m += 0.001;
        let wider = cache(&scene);
        assert_ne!(gardens.finished.key, wider.finished.key);
        assert_eq!(gardens.finished.path, wider.finished.path);
        assert_eq!(parts.key, wider.before_crowns.unwrap().key);
        assert_ne!(parts.path, gardens.finished.path);
        scene.crowns.clear();
        let bare = cache(&scene);
        assert!(bare.before_crowns.is_none());
        assert_ne!(bare.finished.path, gardens.finished.path);
        assert_ne!(bare.finished.key, parts.key);
        scene.parts[0].path = "gardens://replacements/detail/island.glb".into();
        assert_eq!(cache(&scene).finished.path, gardens.finished.path);
        assert_ne!(cache(&scene).finished.key, bare.finished.key);
    }

    #[test]
    fn a_second_writer_leaves_a_busy_cache_alone_then_recovers_an_interrupted_write() {
        let scratch = Scratch::new("camera-cache-lock");
        let entry = Cache::new(scratch.0.clone(), &landscape(), &TurningParts::shipped())
            .unwrap()
            .finished;
        let island = CoverMap::of_island(&[[Vec3::ZERO, Vec3::Z, Vec3::X]]);
        let map = island.standing().unwrap();
        let ground = island.ground.as_ref().unwrap();
        entry.store(map, ground, 1).unwrap();
        let lock = File::options()
            .write(true)
            .open(scratch.0.join("camera.lock"))
            .unwrap();
        lock.try_lock().unwrap();
        let temp = scratch.0.join("camera.tmp");
        fs::write(&temp, b"partial").unwrap();
        assert!(entry.store(map, ground, 2).is_err());
        assert_eq!(fs::read(&temp).unwrap(), b"partial");
        assert_eq!(entry.load(Instant::now()).unwrap().triangles, 1);
        drop(lock);
        entry.store(map, ground, 2).unwrap();
        assert!(!temp.exists());
        assert_eq!(entry.load(Instant::now()).unwrap().triangles, 2);
    }

    #[test]
    fn truncated_damaged_or_oversized_grids_are_cache_misses() {
        let scratch = Scratch::new("cover-cache-damage");
        let entry = Cache::new(scratch.0.clone(), &landscape(), &TurningParts::shipped())
            .unwrap()
            .finished;
        let island = CoverMap::of_island(&[[Vec3::ZERO, Vec3::Z, Vec3::X]]);
        let map = island.standing().unwrap();
        let ground = island.ground.as_ref().unwrap();
        entry.store(map, ground, 1).unwrap();
        assert!(entry.load(Instant::now()).is_some());
        let bytes = fs::read(&entry.path).unwrap();
        let rejects = |bytes: &[u8]| {
            fs::write(&entry.path, bytes).unwrap();
            assert!(entry.load(Instant::now()).is_none());
        };
        rejects(&bytes[..22]);
        rejects(&bytes[..bytes.len() - 1]);
        let mut bad = bytes.clone();
        *bad.last_mut().unwrap() ^= 1;
        rejects(&bad);
        // Even a matching checksum cannot authorise an impossible grid.
        let broken = |index: usize, value: [u8; 4]| {
            let mut bad = bytes.clone();
            bad[index..index + 4].copy_from_slice(&value);
            let digest = Sha256::digest(&bad[32..]);
            bad[..32].copy_from_slice(&digest);
            rejects(&bad);
        };
        let width = 32 + 32 + 8 + 8;
        broken(width, i32::MAX.to_le_bytes());
        broken(width + 16, 0_i32.to_le_bytes());
        broken(bytes.len() - 4, f32::NAN.to_le_bytes());
        entry.store(map, ground, 1).unwrap();
        assert!(entry.load(Instant::now()).is_some());
    }
}

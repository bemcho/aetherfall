//! Cache only the result of simplifying the geometry. The loader still gathers
//! all vertex streams from the current file, including skin weights and joints.
use std::path::Path;

use bevy::prelude::*;
use sha2::{Digest, Sha256};

use super::{RELATIVE_ERROR, reduce};
use crate::home::cache_file;

// Bump for a change to the binary format, meshoptimizer or the reduction steps.
const VERSION: &[u8] = b"surveyor-v1-meshopt-0.6.2-lock-border";
// The shipped model uses about 3.3 MiB. A larger reduction can still be used uncached.
const MAX_BYTES: usize = 16 << 20;
const HEADER_BYTES: usize = 32 + 4; // geometry key, then the index count
const CHECKSUM_BYTES: usize = 32;
type Reduction = (Vec<u32>, Vec<u32>);

pub(super) fn reduction(
    path: Option<&Path>,
    positions: &[[f32; 3]],
    indices: &[u32],
    target: usize,
) -> Option<Reduction> {
    let Some(path) = path else {
        return reduce(positions, indices, target);
    };
    let key = geometry_key(positions, indices, target);
    if let Some(bytes) = cache_file::read(path, MAX_BYTES)
        && let Some(result) = decode(&bytes, key, positions.len(), indices.len())
    {
        if !super::valid_geometry(positions, indices) {
            return None;
        }
        info!("Walk figure: restored surveyor geometry from cache");
        return Some(result);
    }

    let (draw, order) = reduce(positions, indices, target)?;
    let payload_len = HEADER_BYTES + size_of_val(draw.as_slice()) + size_of_val(order.as_slice());
    if payload_len <= MAX_BYTES - CHECKSUM_BYTES {
        let mut payload = Vec::with_capacity(payload_len);
        payload.extend(key);
        payload.extend((draw.len() as u32).to_ne_bytes());
        payload.extend_from_slice(bytemuck::cast_slice(&draw));
        payload.extend_from_slice(bytemuck::cast_slice(&order));
        if let Err(error) = cache_file::store(path, "surveyor", &payload) {
            debug!("Walk figure: could not store surveyor geometry: {error}");
        }
    }
    Some((draw, order))
}

fn geometry_key(positions: &[[f32; 3]], indices: &[u32], target: usize) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(VERSION);
    hash.update(target.to_ne_bytes());
    hash.update(RELATIVE_ERROR.to_ne_bytes());
    hash.update(positions.len().to_ne_bytes());
    hash.update(bytemuck::cast_slice::<_, u8>(positions));
    hash.update(bytemuck::cast_slice::<_, u8>(indices));
    hash.finalize().into()
}

fn decode(
    bytes: &[u8],
    key: [u8; 32],
    vertices: usize,
    original_indices: usize,
) -> Option<Reduction> {
    let (stored, rest) = bytes.split_first_chunk::<32>()?;
    if *stored != key {
        return None;
    }
    let (count, data) = rest.split_first_chunk::<4>()?;
    let count = u32::from_ne_bytes(*count) as usize;
    let (words, tail) = data.as_chunks::<4>();
    let (indices, order) = words.split_at_checked(count)?;
    if !tail.is_empty()
        || count == 0
        || count >= original_indices
        || !count.is_multiple_of(3)
        || order.is_empty()
        || order.len() > vertices
        || order.len() > count
    {
        return None;
    }
    let bounded = |words: &[[u8; 4]], limit: usize| {
        words
            .iter()
            .map(|&word| u32::from_ne_bytes(word))
            .map(|index| ((index as usize) < limit).then_some(index))
            .collect::<Option<Vec<_>>>()
    };
    Some((bounded(indices, order.len())?, bounded(order, vertices)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::Scratch;
    use std::fs;

    #[test]
    fn same_size_changes_and_new_targets_invalidate_the_reduction() {
        let positions = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]];
        let indices = [0, 1, 2];
        let key = geometry_key(&positions, &indices, 1);
        assert_ne!(key, geometry_key(&positions, &indices, 2));
        assert_ne!(key, geometry_key(&positions, &[0, 2, 1], 1));
        let mut moved = positions;
        moved[1][0] = 1.01;
        assert_ne!(key, geometry_key(&moved, &indices, 1));
    }

    #[test]
    fn reject_invalid_counts_and_out_of_bounds_references_even_with_a_good_checksum() {
        let key = [7u8; 32];
        let payload = |words: &[u32]| {
            let mut bytes = key.to_vec();
            bytes.extend_from_slice(bytemuck::cast_slice(words));
            bytes
        };
        let valid = payload(&[3, 0, 1, 2, 4, 0, 3]);
        assert_eq!(
            decode(&valid, key, 5, 6),
            Some((vec![0, 1, 2], vec![4, 0, 3]))
        );
        assert!(decode(&valid, [0; 32], 5, 6).is_none());
        assert!(decode(&valid[..valid.len() - 1], key, 5, 6).is_none());
        for words in [
            &[0, 0][..],
            &[u32::MAX, 0, 1],
            &[2, 0, 1, 0, 1],
            &[3, 0, 1, 2, 1, 2],
            &[3, 0, 1, 2, 1, 2, 5],
        ] {
            assert!(decode(&payload(words), key, 5, 6).is_none());
        }
    }

    #[test]
    fn damage_and_a_busy_writer_fall_back_to_the_same_reduction() {
        let scratch = Scratch::new("surveyor-cache");
        let path = scratch.0.join("surveyor.bin");
        let (points, indices) = super::super::tests::grid();
        let run = || reduction(Some(&path), &points, &indices, 50).unwrap();
        let fresh = run();
        let expected = fs::read(&path).unwrap();
        assert_eq!(run(), fresh);
        let mut damaged = expected.clone();
        *damaged.last_mut().unwrap() ^= 1;
        fs::write(&path, &damaged).unwrap();
        let lock = fs::File::options()
            .write(true)
            .open(scratch.0.join("surveyor.lock"))
            .unwrap();
        lock.try_lock().unwrap();
        assert_eq!(run(), fresh);
        assert_eq!(fs::read(&path).unwrap(), damaged);
        drop(lock);
        assert_eq!(run(), fresh);
        assert_eq!(fs::read(&path).unwrap(), expected);
    }
}

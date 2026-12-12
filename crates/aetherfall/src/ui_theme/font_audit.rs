use std::collections::HashSet;

use bevy::{prelude::*, text::ComputedTextBlock};

// Match the shipped static faces even when the asset root has been overridden.
const BUNDLED_FACES: &[(&str, u16, &[u8])] = &[
    (
        "Space Grotesk",
        600,
        include_bytes!("../../../../assets/fonts/SpaceGrotesk-SemiBold.ttf"),
    ),
    (
        "Inter",
        400,
        include_bytes!("../../../../assets/fonts/Inter-Regular.ttf"),
    ),
    (
        "Inter",
        500,
        include_bytes!("../../../../assets/fonts/Inter-Medium.ttf"),
    ),
    (
        "IBM Plex Mono",
        500,
        include_bytes!("../../../../assets/fonts/IBMPlexMono-Medium.ttf"),
    ),
];

#[derive(Debug, PartialEq, Eq)]
enum Face {
    Bundled { family: &'static str, weight: u16 },
    UnknownFallback,
}

fn identify_face(bytes: &[u8], index: u32) -> Face {
    // Each approved file contains a single face at index zero.
    if index == 0 {
        for &(family, weight, bundled) in BUNDLED_FACES {
            if bytes == bundled {
                return Face::Bundled { family, weight };
            }
        }
    }
    Face::UnknownFallback
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct RunKey {
    entity: Entity,
    line: usize,
    run: usize,
    blob: u64,
    index: u32,
}

#[derive(Default)]
pub(super) struct FontAudit {
    seen: HashSet<RunKey>,
}

impl FontAudit {
    fn observe(&mut self, key: RunKey, bytes: &[u8]) -> Option<Face> {
        self.seen
            .insert(key)
            .then(|| identify_face(bytes, key.index))
    }
}

// Last runs after Bevy's PostUpdate text layout and visibility propagation.
pub(super) fn audit_runs(
    blocks: Query<(
        Entity,
        &ComputedTextBlock,
        &ComputedNode,
        &InheritedVisibility,
    )>,
    mut audit: Local<FontAudit>,
) {
    for (entity, block, node, visibility) in &blocks {
        if !visibility.get() || node.is_empty() || block.needs_rerender(false, false) {
            continue;
        }
        for (line_index, line) in block.buffer().lines().enumerate() {
            for (run_index, run) in line.runs().enumerate() {
                if !run
                    .visual_clusters()
                    .any(|cluster| cluster.glyphs().next().is_some())
                {
                    continue;
                }

                let font = run.font();
                let blob = font.data.id();
                let index = font.index;
                let key = RunKey {
                    entity,
                    line: line_index,
                    run: run_index,
                    blob,
                    index,
                };
                match audit.observe(key, font.data.data()) {
                    Some(Face::Bundled { family, weight }) => info!(
                        "Font audit run entity={entity} line={line_index} run={run_index} face={family:?} weight={weight} index={index}"
                    ),
                    Some(Face::UnknownFallback) => warn!(
                        "Font audit run entity={entity} line={line_index} run={run_index} face=unknown-fallback blob={blob} index={index}"
                    ),
                    None => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_four_bundled_static_faces_by_bytes() {
        for ((_, _, bytes), (family, weight)) in BUNDLED_FACES.iter().zip([
            ("Space Grotesk", 600),
            ("Inter", 400),
            ("Inter", 500),
            ("IBM Plex Mono", 500),
        ]) {
            let resolved = bytes.to_vec();
            assert_eq!(
                identify_face(&resolved, 0),
                Face::Bundled { family, weight }
            );
        }
    }

    #[test]
    fn reports_unknown_bytes_and_collection_indices_as_fallback() {
        let (_, _, bytes) = BUNDLED_FACES[1];
        assert_eq!(identify_face(bytes, 1), Face::UnknownFallback);
        let mut unlisted = bytes.to_vec();
        unlisted[0] ^= 1;
        assert_eq!(identify_face(&unlisted, 0), Face::UnknownFallback);
    }

    #[test]
    fn reports_each_resolved_face_at_each_run_position_once() {
        let mut world = World::new();
        let mut audit = FontAudit::default();
        let key = RunKey {
            entity: world.spawn_empty().id(),
            line: 0,
            run: 0,
            blob: 1,
            index: 0,
        };
        let bytes = BUNDLED_FACES[1].2;
        assert_eq!(
            audit.observe(key, bytes),
            Some(Face::Bundled {
                family: "Inter",
                weight: 400
            })
        );
        assert_eq!(audit.observe(key, bytes), None);

        for other in [
            RunKey {
                entity: world.spawn_empty().id(),
                ..key
            },
            RunKey { line: 1, ..key },
            RunKey { run: 1, ..key },
            RunKey { blob: 2, ..key },
        ] {
            assert!(audit.observe(other, bytes).is_some());
        }

        let fallback = RunKey { index: 1, ..key };
        assert_eq!(audit.observe(fallback, bytes), Some(Face::UnknownFallback));
        assert_eq!(audit.observe(fallback, bytes), None);
        assert_eq!(audit.observe(key, bytes), None);
    }
}

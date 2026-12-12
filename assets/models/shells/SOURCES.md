# Shell visual sources

This B032 record covers the source rig and earlier private probe exports. The
Aetherfall Shell directory contains this document only. The production paths
`assets/models/shells/high.glb` and `assets/models/shells/medium.glb` are absent,
including as Git LFS pointers.

## Pinned sources and attribution

M3R uses the Roadside Picnic Overwatch playable Stalker at commit
`3af00fa25038591d1a66489cadcba981ef020c4a` as the mesh, rig and animation
reference for both Shell derivatives. Scene 0 has one skinned mesh with 19
joints, 1,961,006 triangles, 1,027,297 position vertices and 14 named animation
clips. [Pinned playable GLB](https://github.com/bemcho/roadside-picnic-overwatch/blob/3af00fa25038591d1a66489cadcba981ef020c4a/assets/models/soldier/uhd/soldier_rigged.glb)

| Input | Bytes | SHA-256 |
|---|---:|---|
| Pinned Roadside `assets/models/soldier/uhd/soldier_rigged.glb` | 124,500,192 | `8dba9c5e7ae2bbde82694068d1168a6f55fa368ec53ceea969330d0e29faccc6` |
| RoadSide-Picnic archive `models/soldier/uhd/soldier.glb` | 66,582,504 | `f03c2f65741603c81b9252817909d1f9570805ae48b67604a6b1274091c65b52` |

Both local source files match these hashes. The playable export also matches
the pinned Git LFS pointer's SHA-256 and size.

The archive GLB identifies Tripo as its generator and tags the mesh and
material `d2b4c5cb-de4f-4f2b-a08d-8178ef9cac9a`. It supplies the black armour
reference, base colour and packed metallic/roughness JPEGs, and normal PNG.
The playable export embeds 4096 × 4096 KTX2 maps with 13 mips and Zstandard
supercompression. The colour uses BC7 sRGB, the metallic/roughness map uses
linear BC7, and the normal map uses BC5. Roadside's `tools/rig_stalker.py`
transfers weights from the archived singular medium source and bakes the
playable clips. The four five-clip guards under Roadside's plural
`assets/models/soldiers/medium/` use separate rigs.

The owner confirmed on 2026-12-12 that the Tripo models are theirs and
authorized their derivatives in Aetherfall Git and Git LFS. The owner remains
responsible for generation entitlement, derivative distribution under
Tripo's terms and the source images used. The generation receipt and input
images belong in the private source records. [Owner decision in todo-new.md](../../../todo-new.md#open-now)

Credit Emil Tomov for the Roadside playable Stalker, including the rig and
clips, and Tripo for source generation. Adapted Roadside code is copyright
(c) 2026 Emil Tomov under the MIT license. [Pinned Roadside license](https://github.com/bemcho/roadside-picnic-overwatch/blob/3af00fa25038591d1a66489cadcba981ef020c4a/LICENSE)

## Bind dimensions and clips

The source mesh is +Y up, +Z forward. Its bind bounds run from
`(-0.217497230, 0, -0.166075498)` to `(0.217497230, 0.977325022, 0.166075498)`.
Roadside's scale of 1.84 gives a height of about 1.79828 m. Aetherfall's
1.65 m target gives a visual child scale of about 1.688282, or 0.917544 of
Roadside's scale, and a width and depth of about 0.73439 m and 0.56076 m.
Keep the soles at the parent origin and the parent at unit scale.

The clip order is Crawl, Idle, Jump, Run, Walk, CrouchIdle, CrouchWalk,
JumpFall, JumpLand, Roll, RollBack, RollLeft, RollRight and Pickup.
Preserve the Roadside joint names, hierarchy, bind matrices, target
channels and clip timing.

## Earlier private probes

The earlier B032 asset work prepared these rest-mesh reductions for the B031
probe. Static inspection confirmed the 19-joint hierarchy, normalized weights,
byte-identical inverse binds and all 14 clip payloads. These are measurements
of private trial files outside the Aetherfall checkout. The 80,000-triangle
probe reused the playable KTX2 maps. The 6,000-triangle probe resized the
matching archive maps and re-encoded them as KTX2.

| Probe file | Triangles | KTX2 maps | Bytes | SHA-256 |
|---|---:|---|---:|---|
| `probe-80000.glb` | 80,000 | 3 × 4096², 13 mips | 35,068,488 | `abffe40e6dc9ddbbe051e76e55395d2cd4325fa157e7d8c75b720a57908ce8b8` |
| `probe-6000.glb` | 6,000 | 3 × 1024², 11 mips | 3,872,892 | `357d14286f7ed9eb55c130c779564b84835263fd738f33962351a277fb1da2e1` |

## Production verification

Production tier selection and capacity await B031's concurrent-fall
measurements. The private probe inspection covers file structure only.
For final exports, detach the compressed maps for Blender interchange, use
the matching archive maps for normal rebakes, and use Roadside's
`tools/compress_glb_textures.py` for the final mips and KTX2 encoding.
Hydrated asset loading, pose comparisons and capsule fallback verification
remain pending. Record the selected production exports' settings, byte
counts and SHA-256 hashes here after verification. Keep the original inputs
and trial files outside Aetherfall's Git history.

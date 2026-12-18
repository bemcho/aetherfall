# Rock City residents

The Aetherfall art team modelled, coloured, rigged and animated these original
figures locally in Blender 4.5 LTS for Home. Copyright © 2026 Emil Tomov.
The [Aetherfall asset licence](../../../LICENSE-ASSETS.md) covers all three
GLBs, including their meshes, materials, skins and animations.

Each export contains one mesh and one skin, with no external resources.
Units are metres, +Y is up, +Z is forward and the origin is at ground level.
Rest height spans the lowest and highest mesh vertices before animation.

| Export | Bytes | Primitives | Triangles | Joints | Rest height |
| --- | ---: | ---: | ---: | ---: | ---: |
| `rock-city-adult.glb` | 299,284 | 1 | 4,930 | 16 | 1.705 m |
| `rock-city-child.glb` | 325,324 | 1 | 5,558 | 16 | 1.15948 m |
| `rock-city-dog.glb` | 576,204 | 8 | 12,112 | 19 | 0.73699 m |

Mara (adult) and Jun (child) use vertex colours and the same joint names
with different proportions. The dog's quadruped skin includes three tail
joints. Its shoulder is about 0.5 m above the paws.

## In-place loops

| Figure | `Idle` | `Walk` | `Play` | Travel per walk cycle at authored scale |
| --- | ---: | ---: | ---: | ---: |
| Adult | 2 s | 1 s | 2 s | 0.75 m |
| Child | 2 s | 1 s | 2 s | 0.67 m |
| Dog | 3 s | 1 s | 2.5 s | about 0.217 m |

The dog's planted paw moves back 0.126 m over 0.58 s of ground contact.
That gives the travel above for a full one-second stride.

Both people also have `WalkTalkL`, `WalkListenL`, `WalkTalkR` and
`WalkListenR`. Each runs for 4 s over four walk cycles. L and R indicate
the companion's side from the walker's perspective. Keep the same stride
phase when changing roles.

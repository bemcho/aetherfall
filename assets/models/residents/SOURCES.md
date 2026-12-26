# Rock City residents

The [Aetherfall asset licence](../../../LICENSE-ASSETS.md) covers every GLB in
this folder, including its meshes, textures, materials, skins and animations.
Copyright © 2026 Emil Tomov. Units are metres, +Y is up, +Z is forward and the
origin is at ground level.

## The city's people and dogs

`f01` to `f06` (women), `m01` to `m06` (men), `child01`, `dog01` and `dog02`
are Tripo models made on the owner's account. Their joints and clips were made
locally. The people's four talking walks were carried over from
`rock-city-adult.glb` and `rock-city-child.glb`: each figure keeps its own walk
and takes only what those do differently while talking (chest, head, arms).

Each file holds one mesh, one skin and three 512 px textures. The textures are
PNG copies of the sources' JPEG ones, pixel for pixel, because the game's build
decodes PNG only; every other byte of the meshes, skins and clips is the
source's. Which figure is drawn, its rest height and the way one walk cycle
carries it stand in [`data/home/residents.ron`](../../../data/home/residents.ron).

| Clips | People | Dogs |
| --- | --- | --- |
| `Idle` 3 s, `Walk` 1 s, `Play` 2.5 s | yes | yes |
| `WalkTalkL`, `WalkListenL`, `WalkTalkR`, `WalkListenR`, 4 s each | yes | no |

A talking walk runs over four walk cycles. L and R are the companion's side
from the walker's view.

## The three first figures

`rock-city-adult.glb`, `rock-city-child.glb` and `rock-city-dog.glb` were
modelled, coloured, rigged and animated locally in Blender 4.5 LTS by the
Aetherfall art team. The game draws them no longer; they stay until the owner
has seen the new ones.

| Export | Bytes | Primitives | Triangles | Joints | Rest height |
| --- | ---: | ---: | ---: | ---: | ---: |
| `rock-city-adult.glb` | 299,284 | 1 | 4,930 | 16 | 1.705 m |
| `rock-city-child.glb` | 325,324 | 1 | 5,558 | 16 | 1.15948 m |
| `rock-city-dog.glb` | 576,204 | 8 | 12,112 | 19 | 0.73699 m |

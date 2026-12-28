# Rock City residents

The [Aetherfall asset licence](../../../LICENSE-ASSETS.md) covers every GLB in
this folder, including its meshes, textures, materials, skins and animations.
The people's walk is adapted from a recording under a licence of its own, named
below.
Copyright © 2026 Emil Tomov. Units are metres, +Y is up, +Z is forward and the
origin is at ground level.

## The city's people and dogs

`f01` to `f06` (women), `m01` to `m06` (men), `child01`, `dog01` and `dog02`
were generated on 16/12/2026 with the project owner's Tripo Pro subscription, then
fitted and rigged locally. `m04` is also the figure the player walks with. All clips
but the people's walk were made locally. The people's four talking walks have the legs of
their walk and the chest, head and arms carried over from `rock-city-adult.glb`
and `rock-city-child.glb`.

The people's walk is made from "Neutral", forward walk, of
[The 100STYLE Dataset - Ian Mason](https://zenodo.org/records/8127870), under the
[CC BY 4.0 licence](https://creativecommons.org/licenses/by/4.0/). Changed: one
step cycle averaged, fitted to each figure, steps lengthened, arms swing wider,
made to walk on the spot.

Each file holds one mesh, one skin and three 512 px textures. The textures are
the sources' own, packed as KTX2 with `ctt` 0.6.1: BC7 for colour and roughness,
BC5 for the relief. Each has three sizes (512, 256 and 128) and no smaller ones,
because the patches of the unwrapped body touch and would mix. A few points of the
relief were shortened so that the game can work out their height. `image/ktx2` is
not core glTF: Bevy opens it, Blender does not. The meshes are the source's, and
so are the skins but for the weights of the long coats and gowns, which were
mended for the longer steps. A small unpainted spot on the gown of `f01` was
painted over.
Which figure is drawn, its rest height and the way one walk cycle carries it stand
in [`data/home/residents.ron`](../../../data/home/residents.ron).

| Clips | People | Dogs |
| --- | --- | --- |
| `Idle` 3 s, `Walk` 1 s, `Play` 2.5 s | yes | yes |
| `WalkTalkL`, `WalkListenL`, `WalkTalkR`, `WalkListenR`, 4 s each | yes | no |
| `StopL`, `StopR` 0.8 s, `GoL`, `GoR` 0.85 s | yes | no |
| `TurnL90`, `TurnR90` 0.9 s, `TurnL180`, `TurnR180` 1.5 s | yes | no |

A talking walk runs over four walk cycles. L and R are the companion's side
from the walker's view.

`StopL` is the last step of a walk and `GoL` the first: L and R there are the foot
that stands or steps first. They are made from each figure's own `Walk` and `Idle`
and join them without a gap: `StopL` begins at the walk's 0 and `StopR` at 0.5,
`GoL` ends at 0.25 and `GoR` at 0.75, and the other ends are the first picture of
`Idle`. In the turns the figure steps round to its left or right while the game
turns it; they begin and end in the first picture of `Idle`.

## Clothing masks

`masks/` holds one mask for each of `f01` to `f06`, `m01` to `m06` and `child01`,
made by the Aetherfall art team (3d_assets, pack `clothes-colours`, 28/12/2026) on
the unchanged UVs of the models above. Red, green, blue and alpha select the coat,
the lower garment, the boots and the trim; skin and hair are in none of them, and
the four never add up to more than one. Each is 512 px, BC7 UNORM (linear data, not
sRGB) with three sizes, 512 to 128 px as the models' maps: in smaller ones the parts
of the UV layout run into each other. `f02`, `f04`, `m01`, `m02`, `m03` and `m04` are from the
pack's `v4`; the other seven are from its `v3`. The colours that go with them stand
in [`data/home/clothes.ron`](../../../data/home/clothes.ron). The
[Aetherfall asset licence](../../../LICENSE-ASSETS.md) covers the masks too.

## The three first figures

`rock-city-adult.glb`, `rock-city-child.glb` and `rock-city-dog.glb` were
modelled, coloured, rigged and animated locally in Blender 4.5 LTS by the
Aetherfall art team. The city's people and dogs no longer use them. The walk on
foot still falls back on `rock-city-adult.glb` when the player's own figure is
missing.

| Export | Bytes | Primitives | Triangles | Joints | Rest height |
| --- | ---: | ---: | ---: | ---: | ---: |
| `rock-city-adult.glb` | 299,284 | 1 | 4,930 | 16 | 1.705 m |
| `rock-city-child.glb` | 325,324 | 1 | 5,558 | 16 | 1.15948 m |
| `rock-city-dog.glb` | 576,204 | 8 | 12,112 | 19 | 0.73699 m |

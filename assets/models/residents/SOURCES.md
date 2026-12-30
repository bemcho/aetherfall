# Rock City residents

The [Aetherfall asset licence](../../../LICENSE-ASSETS.md) covers every GLB in
this folder, including its meshes, textures, materials, skins and animations.
The people's walk is adapted from a recording under a licence of its own, named
below.
Copyright © 2026 Emil Tomov. Units are metres, +Y is up, +Z is forward and the
origin is at ground level.

## The city's people and dogs

`f01` to `f11` (women), `m01` to `m09` (men), `child01` to `child06`, `dog01` and
`dog02` were generated with the project owner's Tripo Pro subscription, `f01` to `f06`,
`m01` to `m06`, `child01` and the dogs on 16/12/2026, then fitted and rigged. `m04` is
also the figure the player walks with. All clips but the people's walk were made
locally. The people's four talking walks have the legs of
their walk and the chest, head and arms carried over from `rock-city-adult.glb`
and `rock-city-child.glb`.

The dogs were mended on 30/12/2026, from the same two files and with nothing generated
anew. Their bodies were bent to one side, so that they walked askew: the spine was laid
straight along +Z and the middle of the four paws put near the origin. The weights of
the skin were worked out anew over the whole surface, so that the tail and the belly hold
together when a leg swings. `Walk` is new, with paws that stay near their place on the ground,
0.50 m in a cycle for `dog01` and 0.48 m for `dog02`. The meshes' triangles and unwrapping, the
textures and the keys of `Idle` and `Play` are as before. `reach_m` of a dog in the list named below
is wider than its walk (0.186 m and 0.181 m to a side), because what stops the player is
made as long as the dog from it. At one moment of a stride the lifted left heel of `dog01`
is 1.2 mm outside of that, and the tails of both reach out of it.

`f07` to `f11`, `m07` to `m09` and `child02` to `child06` came later (28/12/2026),
from the Aetherfall art team (3d_assets). Each of the eleven of them that are not
`child02` or `child03` has the clips of one of the earlier people, fitted to it. The
eight clips that `child02` and `child03` lacked are `child01`'s, with the thighs turned
out by at most 3.15 degrees. A few points at the upper rims of `f11`'s legs were moved
under the skirt. In the four turns of all thirteen the legs were worked out anew, so
that a foot which stands does not slide on their own, wider or narrower stance, and
the clips for a bench were added; the rest of each file is that of the packs. Their models come from these:

| Here | Pack | Name there |
| --- | --- | --- |
| `f07`, `f08`, `f09`, `f10`, `f11` | `people-maps-128/second-set/game` | `A1-mason`, `A3-gardener`, `A5-elder`, `B3-visitor`, `B5-reader` |
| `m07`, `m08`, `m09` | `people-maps-128/second-set/game` | `A2-smith`, `A4-scholar`, `B1-visitor` |
| `child04`, `child05`, `child06` | `people-maps-128/second-set/game` | `A6-boy`, `B2-girl`, `B4-boy` |
| `child02`, `child03` | `people-maps-128/children/game` | the same |

The lists of sums of the packs begin `a2a2914a` (`people-maps-128`) and, for the
corrected files that `child02` and `child03` were shortened from, `64793c2f`
(`children-refit-2/corrected`).

The people's walk is made from "Neutral", forward walk, of
[The 100STYLE Dataset - Ian Mason](https://zenodo.org/records/8127870), under the
[CC BY 4.0 licence](https://creativecommons.org/licenses/by/4.0/). Changed: one
step cycle averaged, fitted to each figure, steps lengthened, arms swing wider,
made to walk on the spot.

Each file holds one mesh, one skin and three textures. The textures are
the sources' own, packed as KTX2 with `ctt` 0.6.1: BC7 for colour and roughness,
BC5 for the relief. They are 512 px, but 1024 px for `f07` to `f11`, `m07` to `m09`
and `child04` to `child06`, and for the colour and relief of `child02` and `child03`.
Their sizes go down to 128 px and no smaller, because the patches of the unwrapped
body touch and would mix. A few points of the relief were shortened so that the game
can work out their height. `image/ktx2` is not core glTF: Bevy opens it, Blender does
not. The meshes of the earlier figures are the source's, and so are their skins but
for the weights of the long coats and gowns, which were mended for the longer steps, and the dogs'.
A small unpainted spot on the gown of `f01` was painted over, and a
small patch of colour on the calves of `f11` was repainted.
Which figure is drawn, its rest height and the way one walk cycle carries it stand
in [`data/home/residents.ron`](../../../data/home/residents.ron).

| Clips | People | Dogs |
| --- | --- | --- |
| `Idle` 3 s, `Walk` 1 s, `Play` 2.5 s | yes | yes |
| `WalkTalkL`, `WalkListenL`, `WalkTalkR`, `WalkListenR`, 4 s each | yes | no |
| `StopL`, `StopR` 0.8 s, `GoL`, `GoR` 0.85 s | yes | no |
| `TurnL90`, `TurnR90` 0.9 s, `TurnL180`, `TurnR180` 1.5 s | yes | no |
| `TurnRound` 1.5 s | all but `m05` | no |
| `SitDown.H` 2.2 s, `StandUp.H` 1.9 s | grown but `m05` | no |
| `Sit.H`, `SitListenL.H`, `SitListenR.H`, `SitTalkL.H`, `SitTalkR.H`, 6 s each | grown but `m05` | no |
| `BenchUp` 2 s, `BenchDown` 1.8 s | children | no |
| `BenchSit`, `BenchListenL`, `BenchListenR`, `BenchTalkL`, `BenchTalkR`, 6 s each | children | no |

A talking walk runs over four walk cycles. L and R are the companion's side
from the walker's view.

`StopL` is the last step of a walk and `GoL` the first: L and R there are the foot
that stands or steps first. They are made from each figure's own `Walk` and `Idle`
and join them without a gap: `StopL` begins at the walk's 0 and `StopR` at 0.5,
`GoL` ends at 0.25 and `GoR` at 0.75, and the other ends are the first picture of
`Idle`. In the turns the figure steps round to its left or right while the game
turns it; they begin and end in the first picture of `Idle`.

The clips for a bench are made for a seat 0.45 m high. `H` is `160`, `189` or `230`: the
clip fits a person drawn 1.60, 1.89 or 2.30 m tall, and heights between are a mix of two.
The share of the two is even in 1 / height, not in height. A child has one fit, for its own
height, and its feet hang. "Size" is how much larger a figure is drawn than its model.
`TurnRound` starts facing the bench, 0.26 m times the size before the seat's front edge.
While it plays, the game turns the figure by 180 degrees to its left and moves it 0.16 m
times the size towards the seat, both by u * u * (3 - 2 * u) of the clip's share u: with
another curve the standing foot slides. It ends 0.10 m times the size before the edge.
People drawn taller than 1.75 m do all this further from the bench, by 0.33 m for each
metre over that, or their backs go into the backrest. L and R are the companion's side
from the walker's view.

All sitting clips of one fit begin and end in the same pose, and the feet stay where they
are from `SitDown` to `StandUp`. `m05` has none of these clips: when he sits, his trousers
come through his robe. The game plays those of the grown people. The children's wait until
families sit together.

## Tidewarden field surveyor

The R22 city archive includes the on-foot surveyor in
`walk/figures/Tidewarden-Bevy.glb`. This Aetherfall adaptation of the
Roadside-Picnic player retains the Tripo mesh, normal map, 19-joint rig and
embedded animations. The costume colours, compass insignia and material
finish were remade for Aetherfall using painted projections and a texture bake.
Emil Tomov authorized the character for this game. The original source
asset and any third-party components keep their own terms.

The surveyor also uses `walk/figures/m04-moves.glb`, including its hand climb.
See the [movement credits](../../../LICENSE-ASSETS.md#what-this-licence-does-not-cover)
for the adapted 100STYLE walk and Quaternius run.

## Clothing masks

`masks/` holds one mask for each person's figure, made by the Aetherfall art team
(3d_assets, 28/12/2026) on the unchanged UVs of the models above: those of `f01` to
`f06`, `m01` to `m06` and `child01` to `child03` in pack `clothes-colours`, the
others in pack `second-set-dyes`. Red, green, blue and alpha select the coat,
the lower garment, the boots and the trim; skin and hair are in none of them, and
the four never add up to more than one. Each is 512 px, BC7 UNORM (linear data, not
sRGB) with three sizes, 512 to 128 px as the models' maps: in smaller ones the parts
of the UV layout run into each other. Of pack `clothes-colours`, `f02`, `f04`, `m01`,
`m02`, `m03` and `m04` are from its `v4`, `f01`, `f03`, `f05`, `f06`, `m05`, `m06` and
`child01` from its `v3`, and `child02` and `child03` are the `v3` child masks cut to
three sizes (`people-maps-128/children/game`). The masks of `second-set-dyes/game` are those that its
`dye-pins.csv` pairs with the models here; its list of sums begins `877547b4`. The
colours that go with them stand in
[`data/home/clothes.ron`](../../../data/home/clothes.ron). The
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

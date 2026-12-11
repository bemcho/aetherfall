# Font sources

All four fonts are under the SIL Open Font License 1.1; each family's license sits beside it, unmodified from upstream.

| File | SHA-256 | Source |
|---|---|---|
| `SpaceGrotesk-SemiBold.ttf` | `eadb6464121ef66b35bf479733742c522c388276e7fe59dd8497da3e51b8cdd5` | Generated (see the exception below) from Space Grotesk 2.0.0 `ttf/SpaceGrotesk[wght].ttf` (SHA-256 `acad6de1fc93436f5c0f1f4137751ef04f1aea3063e7036535970ffcfbd79f72`) in https://github.com/floriankarsten/space-grotesk/releases/download/2.0.0/SpaceGrotesk-2.0.0.zip |
| `Inter-Regular.ttf` | `40d692fce188e4471e2b3cba937be967878f631ad3ebbbdcd587687c7ebe0c82` | Inter 4.1, `extras/ttf/Inter-Regular.ttf` in https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip, unmodified |
| `Inter-Medium.ttf` | `97ad806f526e41546d46365bb3a393145f75b7b1568913db74549ad8b8dba872` | Inter 4.1, `extras/ttf/Inter-Medium.ttf` in the same archive, unmodified |
| `IBMPlexMono-Medium.ttf` | `98fbd727aae340b236955879dabed4d991aac9e8e90b3b2a67ce4a59221cc97c` | IBM Plex at commit `ba3013d72a8419a22c758cc51c44e04ac7ea565b`, `packages/plex-mono/fonts/complete/ttf/IBMPlexMono-Medium.ttf`, unmodified |

Licenses: `OFL-SpaceGrotesk.txt` is `OFL.txt` of the Space Grotesk 2.0.0 archive, `OFL-Inter.txt` is `LICENSE.txt` of the Inter 4.1 archive, `OFL-IBMPlexMono.txt` is `packages/plex-mono/LICENSE.txt` of IBM Plex at the commit above.

## Sourcing exception: Space Grotesk SemiBold

The 2.0.0 release ships static Light, Regular, Medium and Bold but no SemiBold, which the theme's `Heading` role (600) needs. The file is a static instance of the release's variable font. OFL 1.1 allows modified versions; this license names no Reserved Font Name, so the family name stays. Generated on 2026-12-12 with fontTools 4.61.1:

```python
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer
font = instancer.instantiateVariableFont(TTFont("SpaceGrotesk[wght].ttf"), {"wght": 600})
font["OS/2"].usWeightClass = 600
# name table (platforms 3/1/0x409 and 1/0/0): 1 "Space Grotesk SemiBold", 2 "Regular",
# 3 "2.000;Space Grotesk SemiBold (static wght 600 instance)", 4 "Space Grotesk SemiBold",
# 6 "SpaceGrotesk-SemiBold", 16 "Space Grotesk", 17 "SemiBold"
font.save("SpaceGrotesk-SemiBold.ttf")
```

# Font sources

All four fonts are under the SIL Open Font License 1.1; each family's license sits beside it, unmodified from upstream.

| File | SHA-256 | Source |
|---|---|---|
| `SpaceGrotesk-SemiBold.ttf` | `3c5ee85efffcce562bd0ec91a7d6fe07e1c80f827fff668c7775bfd6fb51bdc2` | Generated (see the exception below) from Space Grotesk 2.0.0 `ttf/SpaceGrotesk[wght].ttf` (SHA-256 `acad6de1fc93436f5c0f1f4137751ef04f1aea3063e7036535970ffcfbd79f72`) in https://github.com/floriankarsten/space-grotesk/releases/download/2.0.0/SpaceGrotesk-2.0.0.zip |
| `Inter-Regular.ttf` | `40d692fce188e4471e2b3cba937be967878f631ad3ebbbdcd587687c7ebe0c82` | Inter 4.1, `extras/ttf/Inter-Regular.ttf` in https://github.com/rsms/inter/releases/download/v4.1/Inter-4.1.zip, unmodified |
| `Inter-Medium.ttf` | `97ad806f526e41546d46365bb3a393145f75b7b1568913db74549ad8b8dba872` | Inter 4.1, `extras/ttf/Inter-Medium.ttf` in the same archive, unmodified |
| `IBMPlexMono-Medium.ttf` | `98fbd727aae340b236955879dabed4d991aac9e8e90b3b2a67ce4a59221cc97c` | IBM Plex at commit `ba3013d72a8419a22c758cc51c44e04ac7ea565b`, `packages/plex-mono/fonts/complete/ttf/IBMPlexMono-Medium.ttf`, unmodified |

Licenses: `OFL-SpaceGrotesk.txt` is `OFL.txt` of the Space Grotesk 2.0.0 archive, `OFL-Inter.txt` is `LICENSE.txt` of the Inter 4.1 archive, `OFL-IBMPlexMono.txt` is `packages/plex-mono/LICENSE.txt` of IBM Plex at the commit above.

## Sourcing exception: Space Grotesk SemiBold

The 2.0.0 release ships static Light, Regular, Medium and Bold but no SemiBold, which the theme's `Heading` role (600) needs. The file is a static instance of the release's variable font. OFL 1.1 allows modified versions; this license names no Reserved Font Name, so the family name stays. Generated on 2026-12-12 with fontTools 4.61.1 by this script, run as `python3 make_semibold.py 'SpaceGrotesk[wght].ttf' SpaceGrotesk-SemiBold.ttf`. It keeps the source's `head.modified` timestamp, so two runs give the byte-identical file above.

```python
"""Make SpaceGrotesk-SemiBold.ttf from Space Grotesk 2.0.0's variable font (reproducible)."""
import sys
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

NAMES = {1: "Space Grotesk SemiBold", 2: "Regular", 3: "2.000;Space Grotesk SemiBold (static wght 600 instance)",
         4: "Space Grotesk SemiBold", 6: "SpaceGrotesk-SemiBold", 16: "Space Grotesk", 17: "SemiBold"}

font = instancer.instantiateVariableFont(TTFont(sys.argv[1]), {"wght": 600})
font["OS/2"].usWeightClass = 600
name = font["name"]
for name_id in NAMES:
    name.removeNames(nameID=name_id)
for platform, encoding, language in ((3, 1, 0x409), (1, 0, 0)):
    for name_id, text in NAMES.items():
        name.setName(text, name_id, platform, encoding, language)
font.recalcTimestamp = False  # keep head.modified from the source, so the output hash is reproducible
font.save(sys.argv[2])
```

## Board 11 typography

These samples follow the CSS, visible capitalization and card bindings in
`project/Elevation.dc.html` from the 2026-12-11 research-screen mockups. Open
the dialog and send a notice to see the samples from those states. Sizes are
CSS pixels.

| Visible text | Board element | Packaged `UiFont` role | Board family | Weight | Size |
|---|---|---|---|---:|---:|
| Elevation and motion | Board heading | `Heading` | Space Grotesk | 600 | 28 |
| 0 · Flush | Elevation level heading | `Heading` | Space Grotesk | 600 | 18 |
| Storm cells on hot Jupiters | Card title | `Heading` | Space Grotesk | 600 | 17 |
| Break the seal on Long Count? | Dialog title | `Heading` | Space Grotesk | 600 | 24 |
| ELEVATION SCALE | Section caption | `Body` | Inter | 400 | 12 |
| hover, press, focus · ease out | Motion detail | `Body` | Inter | 400 | 13 |
| The Sink floods at 520 m. Move squads off the lower decks. | Notice detail | `Body` | Inter | 400 | 13 |
| Brass and slate, raised: light from above, layered shadows, short eased motion. Every effect maps to Bevy 0.20.1 UI. | Board subtitle | `Body` | Inter | 400 | 14 |
| Flat (approved mocks) | Header toggle | `BodyMedium` | Inter | 500 | 13 |
| Break the seal | Primary button | `BodyMedium` | Inter | 500 | 15 |
| Not enough Aether | Disabled button | `BodyMedium` | Inter | 500 | 15 |
| Real science | Card pill | `BodyMedium` | Inter | 500 | 12 |
| Peak tide in 20 s | Notice title | `BodyMedium` | Inter | 500 | 14 |
| 0 1 2 · 0 3 8 | Chip shadow sample | `Mono` | IBM Plex Mono | 500 | 12 |
| reduce · 0 | Motion key | `Mono` | IBM Plex Mono | 500 | 13 |
| 200 | Selected Long Count card cost and inline dialog price | `Mono` | IBM Plex Mono | 500 | 13 (card), 14 (dialog) |

All four family and weight pairs match the packaged faces listed above. The
mock's Google Fonts declaration also requests Space Grotesk 500 and Inter 600.
Both are unused on Board 11 and have no corresponding packaged role. The mock
declares web fonts by family and weight. Their binary identity with these
pinned files remains unverified.

`UiTheme::font(role, px)` takes the size at the call site. The current theme
supplies the shared `NoticeStyle` with the `Body` font handle. Board 11 calls
for two weights in that notice, with the title in Inter 500 and the detail in
Inter 400.

With local fontTools available, run the opt-in check and its focused tests from
the repository root.

```sh
python3 -B tools/check_board_fonts.py
python3 -B -m unittest discover -s tools -p test_check_board_fonts.py -v
```

The checker reads the packaged faces' family and subfamily names, OS/2
weights and Unicode cmaps. It verifies that the faces are static and that
every character in the table has a nonzero glyph mapping in its assigned
face. The samples are transcribed in the checker, so it runs offline with
only the packaged fonts and local tooling.

The existing `tools/check_font_audit.py` checks shaped Bevy runs from the
`AF_FONT_AUDIT=1` log. The earlier skeleton walk identified all four bundled
faces with no observed fallback in that walk. Shaping and face selection for
the final Board 11 specimens still need runtime evidence. M005 remains open.
U001 must still capture the pinned browser reference and verify the loaded
faces. The final pixel comparison against that reference remains pending
for U014.

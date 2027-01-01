"""Read-only integrity check for f09a4544 (default), --version 2c4e6706, --version
2c4e6706-r6-ktx2, --version 2c4e6706-r7-ktx2, --version 2c4e6706-r8-ktx2,
--version 2c4e6706-r8e1-ktx2, --version 2c4e6706-r9-ktx2, --version 2c4e6706-r10-ktx2,
--version 2c4e6706-r11-ktx2, --version 2c4e6706-r12-ktx2,
--version 2c4e6706-r13-ktx2, --version 2c4e6706-r14-ktx2, --version 2c4e6706-r15-ktx2,
--version 2c4e6706-r16-ktx2 (R17's city too), --version 2c4e6706-r18-ktx2,
--version 2c4e6706-r19-ktx2, --version 2c4e6706-r20-ktx2, --version 2c4e6706-r21-ktx2,
--version 2c4e6706-r22-ktx2 --version 2c4e6706-r23-ktx2 --version 2c4e6706-r24-ktx2 --version 2c4e6706-r25-ktx2 --version 2c4e6706-r26-ktx2
--version 2c4e6706-r27-ktx2 or --version 2c4e6706-r28-ktx2.
--version 2c4e6706-r8-draft judges an unsealed draft by R8's form and its own bytes and approves
nothing. A draft that holds relief maps or water/fall is judged by R8e's form, which also takes
the stone's grain maps and holds every base colour factor to 0 to 1. One that holds the part
tall-windows is judged by that form with the tall windows, and one that holds the part barrel-roofs
by that form with windows and roofs. One that also holds stair-lanterns, turned by a rotation, is
judged by the form with all three, one that holds flight-steps or city-lamps by R10's form, and one
that holds house-domes, stair-rails, short-steps or roof-garden by R11's. One that holds tower-domes
or great-doors is judged by R12's, where no level of a dome may close its windows, and one that holds side-rails
by R13's, one that holds the garden stairs or the people's places by R15's, and one that holds
island-seams by R18's. The windows, the roofs and the domes are the only parts whose nodes are turned by a
matrix. A draft, and every version after R9, may draw no more than it needs: its ground is cut into
cells, and every mesh named after a level or like a family of levels is one the game has a level
for."""

import argparse
from array import array
from collections import Counter, defaultdict
from functools import partial
import hashlib
import itertools
import json
import math
from pathlib import Path
import re
import struct
import sys
from types import MappingProxyType
from typing import Callable, Mapping, NamedTuple, Optional


ASSEMBLY = "assembly.json"
REGISTER = "release-f09a4544/parts.json"
PLACEMENT = "threshold/placement.json"
CROSSING = "navigation/crossing.json"
TREE = "navigation/street-tree.json"
GRID = "navigation/bank-cells.i16le"
FLOW = "water/flow.glb"
WATER = "water/water.json"
MAPS = "modules/maps.json"
REVIEW = "review.json"
CHECKPOINTS = "water/checkpoints.json"
SUMS = "SHA256SUMS"
CITY_FILES = 430
# Every RC-09 release pairs this many parts, each with a detail and a distance model.
RC_PARTS = 191
PINS = {
    SUMS: "f9f831b96b8e67751fcbfc5fc63aee22dc8d3f830240ce0ff86dfa05103699a2",
    ASSEMBLY: "1b05610f88fbc52319e8859285e0a76e501820568c31c86caff56a27652e6d3f",
    REGISTER: "dcb9bb06a82ab240cae10ed1aa7daea8bb9ce94d85a38eb9d17d5610f748cac8",
    PLACEMENT: "f09a4544c9f9e7b0d8193279c0cc744f891e90764c3e396df628b12306490161",
    CROSSING: "298db2eead92df9cfdf691cc0eb2ce528284fd1b23e416ccd350f8b0b36390e2",
    TREE: "3ae307ab1884c1185615c1043fb7047e9b4ce62916ee2f816d4948162bcf723b",
    GRID: "4eaf85da56d63b87df8103d0a8d2b2b662bbd0764f643ebf72a006dafc221649",
    FLOW: "b53ec23f5cddd928287531b49105078986f0e50498c590264f275a09912cbd58",
    REVIEW: "117f63b9b28306ca45fbe4b197d607de0d6b1b35e84da815bf332ef3db6455d6",
}
RC_REGISTER = "release-2c4e6706/parts.json"
RC_REGISTER_PIN = "bad92f2e04ddd14297f9df86a89a2fbb1cbc66b3dba87a3307b58bdd33f3bf5c"
RC_REGISTER_SIZE = 158882
RC_README = "README.md"
RC_README_PIN = "163600000161ecc4536c1dcad9b6c02df9b2eb5292c4c31a4c973301de15eb8a"
TABLE = "table_city.ron"
RC_TABLE = "b6e6d0708ee27ce3ade7e1797c5ca1ce24679986a63ad95e7b64cf9478d8c620"
DISTANCE_BOUNDS = "16cb35f6a088efb5a9780e02bf9eebe54923b95ab4a308d95347a24351478ca8"
RC_CANAL = {
    "island": "bcbfd99db063b8cae9f76a464d5d02f94ea3d20ffce21ac16d76783158290391",
    "rc-70-quays": "c6c3512cabe62dde593d359a5e938c821b4c9ed9e16ace20189eba8c0277398f",
}
RC09 = {
    "threshold/placement.json": "2c4e6706d343469df3bad4ab0c9d7a13975ff149dc685dc1b8c2d437c17ea769",
    "water/flow.glb": "b53ec23f5cddd928287531b49105078986f0e50498c590264f275a09912cbd58",
    "modules/maps.json": "83e272ce5b7ff0d62f6ec822fc63ce9b3f0e8af284eb110c19ecdb3d7e7ec2a8",
    "water/water.json": "805dae3866d6a748ec447b0644b31e123fc0cb992629a3ce9d11e808cbac3b28",
    "water/checkpoints.json": "faa31ef85e7d35c555db093b0fb4a30eed088ae02ef82cbdd9dda7f19d3d32e4",
    "heights.bin": "ff129580b7af35000ccf443c80b147217485c8c181c2b22d359df86f076b1ff1",
}
# The compressed releases by the pins of their own bytes: the retired R6, R7, R8,
# R8e1, R9, R10, R11, R12, R13, R14, R15, R16, R18, R19, R20, R21, R22, R23, R24, R25, R26, R27 and the installed R28. R7 differs from R6 in its placement, maps, register,
# island, street-slopes-and-retaining-edges and SHA256SUMS. R8 differs from R7 in many parts, 13 more
# maps, its floor and table, and keeps its water and quays. Their history is told on INSTALLED in crates/aetherfall/src/home/art/city.rs.
R6_KTX2_PINS = MappingProxyType({
    "threshold/placement.json": "ae0aecafed401cb86076dab64110be49a673330498b01e96058a9359b08582ef",
    "water/flow.glb": "b53ec23f5cddd928287531b49105078986f0e50498c590264f275a09912cbd58",
    "modules/maps.json": "7d580a16c1bfe92e8ddeda51c70d97c30fe546eb4aa55061a65f6b655ccd744b",
    "water/water.json": "805dae3866d6a748ec447b0644b31e123fc0cb992629a3ce9d11e808cbac3b28",
    "water/checkpoints.json": "faa31ef85e7d35c555db093b0fb4a30eed088ae02ef82cbdd9dda7f19d3d32e4",
    "heights.bin": "2f2b9d769af5281ca03a279cafc0e9b18abcc7b7be727865bd11c66f421bdc1e",
})
R6_KTX2_CANAL = MappingProxyType({
    "island": "2d56203970e14f415aad0d32c92394e8ee5c6bda09f743d254daa63ce4f6a852",
    "rc-70-quays": "d1ebec320407e8e2bb58de6ea0eea20a04ab91840a7a3bc6e9c94a0322873550",
})
R7_KTX2_PINS = MappingProxyType({
    **R6_KTX2_PINS,
    "threshold/placement.json": "0528dcd3ffba0f56ab3bc39a53f77ca4e8194c222784a74c70aa10f02d6dd5cf",
    "modules/maps.json": "bdea2700a08d2afb84e2c09104760b02a1cea5dd49ea409b7e3a197875b244f3",
})
R7_KTX2_CANAL = MappingProxyType({
    **R6_KTX2_CANAL,
    "island": "d160a202b08a004ff3bdd44f45fc101493fdecd4618cd71cb5c70e783842812a",
})
R8_KTX2_PINS = MappingProxyType({
    **R7_KTX2_PINS,
    "threshold/placement.json": "c02f06cb59eef6eb316870d3d43ac1e4df0040402b75871677a7c487747276f2",
    "modules/maps.json": "8fc0a2d7e46a6e09921507f07bd0b47df6fef26e679ad78af010f4427e800970",
    "heights.bin": "9c9e82f7c53e113a714d51e49fbf792aacc246042755d293ee56c1644c67f6a6",
})
R8_KTX2_CANAL = MappingProxyType({
    **R7_KTX2_CANAL,
    "island": "722a0fabad2741b76d640b0e6fe5fd57e08882d919b465173e0423c6a3544286",
})
R8E1_KTX2_PINS = MappingProxyType({
    **R8_KTX2_PINS,
    "threshold/placement.json": "c714d59311f9904ce129e258aa8880fb45ec448de0ba62c9597bc4f941da3588",
    "modules/maps.json": "326b51d51221eca953d69a953b7498fc7812253173e35592e077a984df7cd9f1",
    "water/fall/lamp-reach.ktx2": "74a935563ec4287c2e698c5ac80aa6dc72494e5e837ea2a11dabc15678a7f192",
    "water/fall/plumes.ktx2": "73264b28e06592d15723fca347756f145778f086e0c26f472360e9fec29f8950",
    "water/fall/shreds.ktx2": "f80ddbd9eeb018802923f2cedbe41609e10371fd8eac5353b942e27052eddc8a",
    "water/fall/stone-distance.ktx2": "31bfdb4e57187cfe211ecb77c84d6ce041a9d1d58c4b488f1edabda05be59cfa",
    "water/fall/web.ktx2": "97197155f703d331fcc8f223e10147b1c912aa1e35d782393a9510c772adfe92",
})
R8E1_KTX2_CANAL = MappingProxyType({
    "island": "be237b324ef416b1f5b1e6212cc9ca58183cd2c32343195dcf1e90cfb11bdfa9",
    "rc-70-quays": "7a183bca0230d003636dbfd534c11a96bef201d077471a4f8a6345285efbf366",
})
# R9 has R8e1's floor and water. Its places, maps, table, island and quays are its own.
R9_KTX2_PINS = MappingProxyType({
    **R8E1_KTX2_PINS,
    "threshold/placement.json": "1568e6132b3dc9c7ca262664b122c164e4d45f6d910e87c0b40724fc5bf6505c",
    "modules/maps.json": "3daebc9457b0c8e759180ae1458166501f9f654338108a421dcccb76f7378971",
})
R9_KTX2_CANAL = MappingProxyType({
    "island": "ccf886b3bb8f7abbefab4ad12c0dc3469741a8651797a2edd7ce05c4a9336459",
    "rc-70-quays": "6046717d594c9cb15001c2234bc566e1bf1cc26849896ae2b7bd81a0d78c03e1",
})
# R10 has R9's floor, water, table and quays. Its places, maps and island are its own.
R10_KTX2_PINS = MappingProxyType({
    **R9_KTX2_PINS,
    "threshold/placement.json": "32b2bc2bbbdeac680dd4b5d2399851604abf190e02bdfe08a2ee8ba807b80244",
    "modules/maps.json": "89e692434e5dc99f776b5e4cc4d029717a6510512bcc434cb23983d1a5888ffe",
})
R10_KTX2_CANAL = MappingProxyType({
    **R9_KTX2_CANAL,
    "island": "c5bff6b2480f194810e77c58c844dd11b557469c00e6d3692166710cfe209942",
})
# R11 has R10's floor, water and quays. Its places, maps, table and island are its own.
R11_KTX2_PINS = MappingProxyType({
    **R10_KTX2_PINS,
    "threshold/placement.json": "e842dfea72461a79a60d1987a3f71b30e27078f7590301acb0a2a74083d82a76",
    "modules/maps.json": "68f4c34a4f1d3fbb75dd80473a7be88badc7362d0dea7b496db061dcfe48c47e",
})
R11_KTX2_CANAL = MappingProxyType({
    **R10_KTX2_CANAL,
    "island": "fa9e112b9036651aeb7a3df799d17be850099ddbbf9e6735d2c53a81321eef1b",
})
# R12 has R11's floor, water and quays. Its places, maps, table and island are its own.
R12_KTX2_PINS = MappingProxyType({
    **R11_KTX2_PINS,
    "threshold/placement.json": "2ddffaf5b7d5622f618cc5a8de895d5dd84c6b1b83f970927764550da6dfb58f",
    "modules/maps.json": "1eb16ff1fcadfb2f9c7e45ba8c504b019cc7af998abc417dcf7d00e066f2d54e",
})
R12_KTX2_CANAL = MappingProxyType({
    **R11_KTX2_CANAL,
    "island": "d51978d83bd01d25f4359305de26ef6756dd9daeb3bc76bc65d05b0318aed71c",
})
# R13 has R12's water and quays. Its places, maps, floor, table and island are its own.
R13_KTX2_PINS = MappingProxyType({
    **R12_KTX2_PINS,
    "threshold/placement.json": "6767b514b0f911a577ad8b64e292eda30517df8eae641ab8833bb1f9cbb0c8d7",
    "modules/maps.json": "8dbcb1b69066df9d1a7c31fc568910dd053f00ff8d62db5db48a7cf2e2fb6e21",
    "heights.bin": "a8aae30a7ffe93e0dc62ffb1762c27553bb768e36e95e90908c02319d52db2d4",
})
R13_KTX2_CANAL = MappingProxyType({
    **R12_KTX2_CANAL,
    "island": "e15da1508be0bfc5914c7aedf2f549f4fc9327274b661d3c32f415fa3b5a352c",
})
# R14 has R13's maps, floor, table, water and quays. Its places and its island are its own.
R14_KTX2_PINS = MappingProxyType({
    **R13_KTX2_PINS,
    "threshold/placement.json": "abbba6c4edac0e3d047bb4a723ea7718fcd64d475baf90563d402bbdc0411982",
})
R14_KTX2_CANAL = MappingProxyType({
    **R13_KTX2_CANAL,
    "island": "bd212daf9571e2e1054795960cb153260a96b21124157d791b908311285ec129",
})
# R15 has R14's water and quays. Its places, maps, floor, table and island are its own.
R15_KTX2_PINS = MappingProxyType({
    **R14_KTX2_PINS,
    "threshold/placement.json": "98ba97d08562ca00d6f54e13b75a45a40d55b4f3e6d35a55c45ec36902f9d86b",
    "modules/maps.json": "2ff60f69697bb012be366180f137664d9bb2e6b0c355602cbd8b99598c5c02c9",
    "heights.bin": "1b5e3fdea936c623485240fb6973a595d76c8be1ae92638020a0d7191307c30b",
})
R15_KTX2_CANAL = MappingProxyType({
    **R14_KTX2_CANAL,
    "island": "de229a73c3994e886f26e4c52d20a56ce595e4ba9ab7c79fbf8793ee22066ddb",
})
# R16 has R15's floor, water, quays and island. Its places, maps and table are its own.
R16_KTX2_PINS = MappingProxyType({
    **R15_KTX2_PINS,
    "threshold/placement.json": "9733c3b40be8c97a024b117cfb9abc085f1f418feafa85c081adaaac8a5b0a37",
    "modules/maps.json": "e6ab05b76cd2f1aaba391ddfade1d95002d1fe5a091dac4e02ae9ec2e4321494",
})
# R17 is R16's city, file for file. R18 has its floor, maps, table, water and quays. Its places and
# its island are its own.
R18_KTX2_PINS = MappingProxyType({
    **R16_KTX2_PINS,
    "threshold/placement.json": "e4798785513c79ecaab0973da43e277476b32ac92e36ce0dcd8cbdb432f55b07",
})
R18_KTX2_CANAL = MappingProxyType({
    **R15_KTX2_CANAL,
    "island": "5fc27e6a631943369a0b7608afb542cc88741565dbcd76f8e53af8ae3af43436",
})
TIERS = ("detail", "distance")
# The only models of a compressed release whose images may be PNG.
STEAM_MODELS = frozenset(
    f"modules/{tier}/{part}.glb" for tier in TIERS
    for part in ("rc-67-lower-workshop-plume", "rc-73-upper-workshop-plume"))
RETIRED = ["rc-22-canal-and-falls", "rc-70-bridge-section"]
EXCLUSIONS = [
    "distance/*", "detail/understory", "water/*", "spray", "drifting leaves",
    "decorative planting and moss",
]
KTX2_EXCLUSIONS = (*EXCLUSIONS, "detail/rc-67-lower-workshop-plume",
                   "detail/rc-73-upper-workshop-plume")
UNITS = "metres, east/up/south. Add translation once. No scale or rotation."
MIB = 1024**2
MAP_LIMIT = 8 * MIB  # One shared map up to R7.
# The largest file of each kind. Anything else is JSON, a table or a grid.
SIZE_LIMITS = MappingProxyType({".glb": 128 * MIB, ".png": MAP_LIMIT, ".ktx2": MAP_LIMIT})
OTHER_LIMIT = 2 * MIB
ISLAND = "modules/detail/island.glb"
# The near island with borders, seams and ponds, in the form with roofs. R13's also holds the closed
# rocks, earth and edge stones of both garden courts: 227 MiB, R12's was 139. R14's is 255.6 MiB.
ISLAND_LIMIT = 256 * MIB
STEPS_LIMIT = 144 * MIB  # The near steps of the great stair, each stone a shape of its own.
R8_MAP_LIMIT = 24 * MIB
FALL_MAP_LIMIT = 48 * MIB  # One waterfall map, stored as it is.
DRAFT = "2c4e6706-r8-draft"
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
KTX2_SIGNATURE = b"\xabKTX 20\xbb\r\n\x1a\n"
KTX2_LEVEL_INDEX = 80  # The level index follows the identifier, the header and the other index.
KTX2_LEVEL = struct.Struct("<3Q")  # Byte offset, byte length and uncompressed byte length.
KTX2_STORED, KTX2_ZSTD = 0, 2  # Supercompression schemes.
R8_UNORM, R8G8_UNORM, R8G8B8A8_UNORM = 9, 16, 37  # VkFormat values, as are the BC ones.
BC4_UNORM, BC5_UNORM, BC7_UNORM, BC7_SRGB = 139, 141, 145, 146
ROLE_FORMATS = MappingProxyType({"colour": BC7_SRGB, "data": BC7_UNORM, "normal": BC5_UNORM})
SLOT_ROLES = MappingProxyType({
    "baseColorTexture": "colour", "emissiveTexture": "colour",
    "metallicRoughnessTexture": "data", "occlusionTexture": "data", "normalTexture": "normal",
})
MAP_NAME = r"[a-z0-9_-]+\.(?:png|ktx2)"
# The stones whose joints the game draws deep, by a relief map it finds by the family's name.
RELIEF_FAMILIES = ("ashlar", "worn-ashlar", "flags", "coping", "worn-coping")
RELIEF_SIDE = 4096  # joint_depth.wesl reads the reliefs as this wide and high.
RELIEF_BINDINGS = MappingProxyType({"reliefTexture": "linear"})
FALL_FOLDER = "water/fall"


class GrainMap(NamedTuple):
    """What one of the two maps of a stone grain is stored as."""
    side: int
    binding: str


GRAIN_RELIEF = GrainMap(2048, "grainReliefTexture")
GRAIN_SURFACE = GrainMap(1024, "grainSurfaceTexture")
# The maps of the stone's fine grain, which the game loads itself (home/art/stone/grain.rs).
BUILDING_GRAIN = MappingProxyType({"near-stone-relief.ktx2": GRAIN_RELIEF,
                                   "near-stone-surface.ktx2": GRAIN_SURFACE})
FLOOR_GRAIN = MappingProxyType({"floor-stone-relief.ktx2": GRAIN_RELIEF,
                                "floor-stone-surface.ktx2": GRAIN_SURFACE})
GRAIN_MAPS = MappingProxyType({**BUILDING_GRAIN, **FLOOR_GRAIN})
# How many files too many R8e's form still lists, to name them.
NAMED_EXTRAS = 100
DISTANCES = ("near", "middle", "far")  # What a thing with levels has one level for.
# The parts whose nodes are turned, the tall windows and the barrel roofs, and what each may stand.
WINDOW_PART = "tall-windows"
WINDOW_NAME = re.compile(r"(?P<house>[a-z0-9_-]+)\.window-[0-9]{2}")
WINDOW_SIZES = ((1.0, 1.0, 1.0), (1.0426, 1.0078, 1.0))  # Wide, high and deep.
# The houses whose walls are too small or too large for a window of those sizes. Their windows stand
# as wide as high and deep, from the smallest to the largest size given for the house.
SMALL_WALL_SIZES, DRUM_SIZES = (0.55, 1.05), (1.0, 1.3)
EVEN_WINDOW_HOUSES = MappingProxyType(dict.fromkeys((
    "garden-02-west-cloister", "garden-04-south-loggia", "garden-07-vine-terrace",
    "garden-10-lantern-loggia", "garden-15-copper-conservatory", "site-01-west-archive",
    "site-05-terrace-observatory", "site-06-canal-house", "site-17-orchard-lodge",
    "site-18-east-exchange", "site-20-north-watch", "site-21-north-rotunda"), SMALL_WALL_SIZES)
    | {"weigh-house": DRUM_SIZES})
# The houses whose windows fill arches and niches of their own, by the sizes of those windows.
FITTED_WINDOW_SIZES = MappingProxyType({
    "arcades": (1.07,), "great-stair": (0.88,), "infill": (0.5, 1.39), "side-stairs": (0.62,),
    "upper-court": (1.03, 1.55), "works-04-arched-forecourt-lights": (1.1, 1.2)})
ROOF_PART = "barrel-roofs"
ROOF_NAME = re.compile(r"(?P<house>[a-z0-9_-]+)\.roof-(?P<number>[0-9])")
ROOF_SIZES = ((1.0, 1.0, 1.0),)
# The cities up to R12 also have the roof of the old courtyard house, which R13 no longer holds.
ROOF_COUNTS = (30, 31)
# The most that the near, middle and far bounds of one roof differ on a side.
ROOF_LEVEL_SPREAD_M = 0.2
ROOFS_APART_M = 0.5  # Nearer than this, two roofs are one roof laid twice.
MATRIX_TOLERANCE = 1e-4
# The part of the owner's stair lanterns. Each node places one level mesh of one lantern, or the
# stone bracket under it, by a translation, an upright turn and one size.
LANTERN_PART = "stair-lanterns"
LANTERN_NAME = re.compile(
    r"(?P<mesh>stair-lantern-(?:(?P<head>head-)?(?P<distance>near|middle|far)|bracket))"
    r"-(?P<number>[0-9]{2})")
LANTERNS_TO_R12 = frozenset(range(1, 88))
# The owner took these out in R13. The others keep their numbers.
LANTERNS_GONE = frozenset({3, 6, 10, 14, 18, 22, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36})
LANTERN_SIZES = (0.5, 1.1)  # The smallest and the largest a lantern may stand.
LANTERNS_APART_M = 0.5  # Nearer than this, two lanterns are one lantern laid twice.
# The part of the domes on the houses' roofs. Its scene holds a node for each dome, with its levels
# below, and one for each pane of its drum, which the game lights as a window of the house.
DOME_PART = "house-domes"
DOME_NAME = re.compile(r"house-dome-(?P<place>(?:garden|rc|site)-[0-9]{2})(?:-(?P<number>[1-9]))?")
DOME_MESHES_A_LEVEL = 2  # The drum, and the copper above it.
DOMES_APART_M = 0.5  # Nearer than this, two domes are one dome laid twice.
PANE_MESH = "house-dome-pane"
# From 40 on. A house may have more tall windows than that: no_window_twice looks for both.
PANE_NAME = re.compile(r"(?P<house>[a-z0-9_-]+)\.window-(?:[4-9][0-9]|[1-9][0-9]{2})")
# The part of the same domes on the small towers, and on the two lanterns of the west works. Only
# these two have panes; the glass of the towers is part of their drums.
TOWER_DOME_PART = "tower-domes"
TOWER_DOME_NAME = re.compile(r"tower-dome-(?:(?P<number>[0-9]{2})"
                             r"|(?P<place>(?P<glazed>works)-[0-9]{2}|rc-[0-9]{2}))")
WORKS_PANE_NAME = re.compile(r"(?P<house>works-[a-z0-9_-]+)\.window-[0-9]{2}")
PANES_A_DOME = 20
# On a dome of size 1: a pane's size, how high its foot stands and how far from the dome's axis, on
# the low and on the tall drum.
PANE_SIZE = 0.43
PANE_FOOT_M = 1
PANE_RADII_M = (6.27, 6.9785)
PANE_OFF_M = 0.01  # The most a pane stands beside its place.
# On a dome of size 1: how high the middle of its glass stands, and how far from the axis its drum
# is looked at. On each side the look goes outward at these degrees beside the middle.
GLASS_MIDDLE_M = 2.28
DRUM_RADII_M = (3, 9)
LOOKS_DEGREES = (-3, 0, 3)
GLASS_MATERIAL = re.compile(r"\bglass\b", re.IGNORECASE)
# The parts of the great stair's three flights, of the lamps of streets, bridges and houses, of the
# short stairs' railings and steps, of the garden on a roof, and of the side stairs' railings.
STEP_PART = "flight-steps"
NEAR_STEPS = f"modules/detail/{STEP_PART}.glb"
LAMP_PART = "city-lamps"
RAIL_PART = "stair-rails"
SIDE_RAIL_PART = "side-rails"
SHORT_STEP_PART = "short-steps"
ROOF_GARDEN_PART = "roof-garden"
DOOR_PART = "great-doors"
GARDEN_STAIR_PART = "garden-stairs"
PLACES_PART = "people-places"
SEAM_PART = "island-seams"
UNTURNED = [0, 0, 0, 1]
ARCADE_BAYS = 19
# The only nodes of a part without turned copies that may hold others, by what they hold: the levels
# of one mesh, or nodes of just these names. They are the wheels of the engine halls, the bays of the
# north arcade, the compass on the vault's roof and, on the Weigh House, the sphere, the posts and
# the wall of its round upper part, and its front.
HOLDERS_OF_LEVELS = MappingProxyType({
    "north-flywheel": "flywheel-", "south-flywheel": "flywheel-",
    "armillary": "orbit-rails-", "sun": "sun-",
    "solar-cage": "starred-belt-", "top-posts": "top-post-", "drum-wall": "drum-wall-",
    "house-front": "house-front-", "vault-compass": "vault-compass-",
    **{f"arcade-bay-{number}": "arcade-bay-" for number in range(1, ARCADE_BAYS + 1)},
    **dict.fromkeys(("planet-11", "planet-16", "planet-21", "moon-21", "planet-33",
                     "wheel-33-1", "wheel-33-2", "wheel-33-3", "wheel-33-4"), "planet-")})
HOLDERS_OF_NODES = MappingProxyType({
    "orbit-11": frozenset({"planet-11"}), "orbit-16": frozenset({"planet-16"}),
    "orbit-21": frozenset({"planet-21", "moon-21"}),
    "orbit-33": frozenset({"planet-33", "wheels-33"}),
    "wheels-33": frozenset({"wheel-33-1", "wheel-33-2", "wheel-33-3", "wheel-33-4"})})
# The nodes that hold others beside a mesh of their own.
HOLDERS_WITH_A_MESH = frozenset({"armillary", "orbit-11", "orbit-16", "orbit-21", "solar-cage"})
# The families whose levels stand below a holder and nowhere else.
HELD_FAMILIES = frozenset(HOLDERS_OF_LEVELS.values())
# What stands in the Weigh House's rooms has nodes of its own, which the game hides: in the hall while
# the gate is open, in the rooms above while somebody is in the house. A node is named after the one
# it was taken from. Those of the front are each beside a level, whose mesh name they keep.
FRONT_OF_THE_GATE = "house-front"
BEHIND_THE_GATE = " | behind the gate"
IN_THE_ROOMS = " | in the rooms"
GROUPS_IN_THE_ROOMS = (BEHIND_THE_GATE, IN_THE_ROOMS)
# The holders that hold nothing in an older city, where a mesh of their own is all they have.
ONCE_ALONE = HOLDERS_WITH_A_MESH | {"north-flywheel", "south-flywheel"}
# The ground reaches over the whole city. Uncut, all of it is drawn when a corner is in view. A
# surface over both limits is uncut: R8e1 and R9's ground once cut have none, R9 as sealed has 54.
GROUND_PARTS = frozenset({"island", SEAM_PART, "understory", "cliff",
                          "street-slopes-and-retaining-edges"})
GROUND_SURFACE_TRIANGLES = 10_000
GROUND_SURFACE_WIDTH_M = 250
EVERY_DISTANCE = "every"  # What a mesh that always draws serves.
ONE_LEVEL_EACH = MappingProxyType({distance: distance for distance in DISTANCES})
# The meshes the game has levels for, as in its home/art/levels.rs: what the names of a family
# begin with, and by how they end the distance each serves. A mesh named otherwise is drawn at
# every distance.
LEVEL_FAMILIES = MappingProxyType({
    "stair-lantern-": {**ONE_LEVEL_EACH,
                       **{f"head-{distance}": distance for distance in DISTANCES},
                       "bracket": EVERY_DISTANCE},
    "tall-window-": {"near-a": "near", "near-b": "near", "near-c": "near",
                     "middle": "middle", "far": "far"},
    "barrel-roof-": ONE_LEVEL_EACH,
    "house-dome-": {**ONE_LEVEL_EACH, "pane": EVERY_DISTANCE},
    "kerb-": {"near": "near", "far": "far"},
    "flywheel-": ONE_LEVEL_EACH,
    "sun-": ONE_LEVEL_EACH,
    "planet-": ONE_LEVEL_EACH,
    "orbit-rails-": {"near": "near", "far": "far"},
    "starred-belt-": {"near": "near", "far": "far"},
    "top-post-": {"near": "near", "far": "far"},
    "drum-wall-": {"near": "near", "far": "far"},
    "house-front-": ONE_LEVEL_EACH,
    "arcade-bay-": ONE_LEVEL_EACH,
    "vault-compass-": ONE_LEVEL_EACH,
    "greenhouse-": {**{f"{piece}-{distance}": distance for distance in DISTANCES
                       for piece in ("column", "corner-post", "door", "finial", "lamp", "rib",
                                     "stair-post")},
                    **dict.fromkeys(("bars-all", "beams-all", "glass-all", "paving-all",
                                     "treads-all", "walls-all"), EVERY_DISTANCE)},
    "garden-stair-": {**ONE_LEVEL_EACH, "body": EVERY_DISTANCE},
    "place-furniture-": ONE_LEVEL_EACH,
    "place-climbing-": ONE_LEVEL_EACH,
    "place-gazebo-": ONE_LEVEL_EACH,
})


def level_meshes(family):
    """The meshes of a family by their full names, each with the distance it serves."""
    return MappingProxyType(
        {family + end: distance for end, distance in LEVEL_FAMILIES[family].items()})


LEVEL_MESHES = frozenset(itertools.chain.from_iterable(map(level_meshes, LEVEL_FAMILIES)))
# What only tells a mesh from its like, as in kerb-near-7. The game leaves it out of the name too.
MESH_NUMBER = re.compile(r"-[0-9]+\Z")
LEVEL_WORD = re.compile(rf"(?<![a-z0-9])(?:{'|'.join(DISTANCES)})(?![a-z0-9])", re.IGNORECASE)
# The releases that were sealed before a city was judged by what it draws.
SEALED_BEFORE_DRAWING_RULES = frozenset({
    "2c4e6706", "2c4e6706-r6-ktx2", "2c4e6706-r7-ktx2", "2c4e6706-r8-ktx2", "2c4e6706-r8e1-ktx2",
    "2c4e6706-r9-ktx2"})


class VolumeLayout(NamedTuple):
    """What one of the waterfall's 3D maps is stored as."""
    vk_format: int
    texel_bytes: int
    levels: int


# The maps of the real waterfall. No register names them, only SHA256SUMS.
FALL_MAPS = MappingProxyType({
    f"{FALL_FOLDER}/{name}.ktx2": layout for name, layout in (
        ("lamp-reach", VolumeLayout(R8G8B8A8_UNORM, 4, 1)),
        ("plumes", VolumeLayout(R8G8B8A8_UNORM, 4, 5)),
        ("shreds", VolumeLayout(R8G8B8A8_UNORM, 4, 5)),
        ("stone-distance", VolumeLayout(R8_UNORM, 1, 1)),
        ("web", VolumeLayout(R8G8_UNORM, 2, 5)),
    )})
# What an export adds to a node's name to tell the tiers apart: a copy number or the tier's word. A
# group in the rooms is named after its node, copy number and all.
TIER_MARK = re.compile(r"\.\d{3}(?=(?:%s)?$)|\b(?:detail|distance)\b"
                       % "|".join(map(re.escape, GROUPS_IN_THE_ROOMS)))
# Roofs of table_city.ron measured from something other than one placement part.
MEASURED_ROOFS = frozenset({"east-arcade-and-steps", "great-stair-annex", "inner-edge",
                            "inner-fragment", "west-arcade-slab"})
# The parts that hold a whole pond and the lantern tower in it. Their roof in the table is the
# tower alone, the box one clicks: the part's points higher than this above the deck.
POND_TOWERS = frozenset({"rc-50-west-stair-lantern", "rc-58-east-stair-lantern"})
# What the near model of each of them alone shows since R27: the stair, the lamp room, the terrace.
INSIDE_A_POND_TOWER = MappingProxyType({
    f"modules/detail/{part}.glb": re.compile(
        rf"tower-{part[3:5]}-(?:step-\d\d|wall-\d\d-\d\d|column-\d\d|foot|landing|way-in|sill"
        r"|terrace(?:-door-(?:west|east))?|rail-(?:bars|top|post-[12])|lamp-[123])")
    for part in sorted(POND_TOWERS)})
NOTHING = re.compile(r"(?!)")
TOWER_ABOVE_M = 14
# table_city.ron rounds roof heights to whole centimetres.
ROOF_HEIGHT_M = 0.01 + 1e-9
# A tiled part's roofs are cells of a 10 m grid, in the table's half-metres.
TILE_HALF_METRES = 20
ROOF = re.compile(
    r"\(place: [^,]+, footprint: \(min: \((-?\d+), (-?\d+)\), max: \((-?\d+), (-?\d+)\)\), "
    r"foot_alt_m: (-?\d+(?:\.\d+)?), alt_m: (-?\d+(?:\.\d+)?)\), // ([a-z0-9_-]+)")


class PartRules(NamedTuple):
    """How the model of one part is judged."""
    model_audit: Callable  # As Version.model_audit.
    boxes: Callable        # As Version.part_boxes.
    places: Callable       # As Version.tier_places.
    indices: Callable      # (GLB JSON): the indices its registered triangle count stands for.


class Version(NamedTuple):
    """One RC-09 release this checker knows: the pins of its own bytes and the rules of its form.
    R8_FORM, R8E_FORM, R8E_WINDOWS_FORM, R8E_ROOFS_FORM, R8E_LANTERNS_FORM, R10_FORM, R11_FORM,
    R12_FORM, R13_FORM, R15_FORM and R18_FORM hold the rules alone, their pins being None."""
    name: str
    # placement, flow, maps, water, checkpoints and heights; a draft of R8e's form pins the
    # waterfall's maps too.
    pins: Mapping
    register: str
    register_size: int
    readme: str
    table: str
    distance_bounds: str
    exclusions: tuple
    canal: Mapping           # the detail digests of island and rc-70-quays
    sums: Optional[str]      # the SHA256SUMS digest, or None: derived from the payloads only
    model_audit: Callable    # (raw GLB, name, what map_audit returned for each map name)
    map_audit: Callable      # (raw map, name): its format, where the models must match it
    table_audit: Callable    # (raw table, placement rows, IDs excluded from picking)
    map_count: int           # the shared maps modules/maps.json lists
    map_limit: int           # the largest shared map, in bytes
    part_boxes: Callable     # (GLB JSON, name): each primitive's POSITION box in the part's space
    tier_places: Callable    # (raw GLB, name): what the two tiers of a part must have alike
    relief_families: tuple = ()  # each has a relief map that no model names
    fall_maps: Mapping = MappingProxyType({})  # by name from the city's root, their layouts
    window_part: Optional[str] = None  # the part of turned windows, beside the RC_PARTS
    roof_part: Optional[str] = None  # the part of turned barrel roofs, beside them too
    lantern_part: Optional[str] = None  # the part of the stair lanterns, beside them too
    levelled_parts: frozenset = frozenset()  # the LEVELLED_KINDS it holds, beside them too
    dome_parts: frozenset = frozenset()  # the DOME_KINDS it holds, beside them too
    named_parts: frozenset = frozenset()  # the NAMED_KINDS it holds, beside them too
    seam_part: Optional[str] = None  # the part of the island's soft seams, beside them too

    @property
    def turned_parts(self):
        """The parts beside the RC_PARTS that hold copies of one TURNED_KINDS."""
        return frozenset(filter(None, (self.window_part, self.roof_part)))

    @property
    def added_parts(self):
        """Every part beside the RC_PARTS."""
        single = frozenset(filter(None, (self.lantern_part, self.seam_part)))
        return (self.turned_parts | single | self.levelled_parts | self.dome_parts
                | self.named_parts)

    @property
    def part_count(self):
        return RC_PARTS + len(self.added_parts)

    def rules_of(self, part, ids):
        """The rules for the model of `part` in a register whose part IDs are `ids`."""
        if part in self.turned_parts:
            boxes = partial(turned_boxes, kind=TURNED_KINDS[part],
                            houses=set(ids) - self.added_parts)
            return PartRules(ktx2_model, boxes, turned_places, placed_indices)
        if part in self.dome_parts:
            boxes = partial(dome_boxes, kind=DOME_KINDS[part], houses=set(ids) - self.added_parts)
            places = open_dome_places if self.shows_open_windows else turned_places
            return PartRules(ktx2_model, boxes, places, placed_indices)
        if part == self.lantern_part:
            return PartRules(r8_model, lantern_boxes, lantern_places, placed_indices)
        if part in self.levelled_parts:
            kind = LEVELLED_KINDS[part]
            return PartRules(r8_model, partial(levelled_boxes, kind=kind),
                             partial(levelled_places, kind=kind), placed_indices)
        if part in self.named_parts:
            kind = NAMED_KINDS[part]
            return PartRules(r8_model, partial(named_boxes, kind=kind),
                             partial(named_places, kind=kind), placed_indices)
        if part == self.seam_part:
            return PartRules(self.model_audit, self.part_boxes, seam_places, mesh_indices)
        return PartRules(self.model_audit, self.part_boxes, self.tier_places, mesh_indices)

    @property
    def file_count(self):
        """Every file of the release, SHA256SUMS included: its manifest lists all the others."""
        beside_the_pins = (RC_REGISTER, RC_README, TABLE, SUMS)
        return (len(TIERS) * self.part_count + self.map_count + len(self.pins)
                + len(beside_the_pins))

    @property
    def is_r8e(self):
        """R8e's form is the one with relief maps. Beyond its fields it takes the grain maps,
        holds base colour factors to glTF's range and names each file missing or too many."""
        return bool(self.relief_families)

    @property
    def is_judged_by_what_it_draws(self):
        return self.name not in SEALED_BEFORE_DRAWING_RULES

    @property
    def shows_open_windows(self):
        """From R12 on no level of a dome may close its windows. R11 is sealed with far levels
        that do."""
        return TOWER_DOME_PART in self.dome_parts

    @property
    def form_name(self):
        if self.seam_part:
            return "R18's form with the soft seams of paving and rock"
        if self.named_parts:
            return "R15's form with the garden stairs and the people's places"
        if SIDE_RAIL_PART in self.levelled_parts:
            return "R13's form with the side stairs' railings"
        if TOWER_DOME_PART in self.dome_parts:
            return "R12's form with the domes of the small towers and the doors"
        if self.dome_parts:
            return "R11's form with the houses' domes, the short stairs and the roof garden"
        if self.levelled_parts:
            return "R10's form with the stair's steps and the city lamps"
        if self.lantern_part:
            return "R8e's form with windows, roofs and stair lanterns"
        if self.roof_part:
            return "R8e's form with windows and roofs"
        if self.window_part:
            return "R8e's form with tall windows"
        return "R8e's form" if self.is_r8e else "R8's form"

    @property
    def grain_maps(self):
        return GRAIN_MAPS if self.is_r8e else {}

    @property
    def walk_limit(self):
        """Where rc_files gives up. R8e's form walks on past its count, so that a file too many
        is named as such and not whichever file happened to come last."""
        return self.file_count + (NAMED_EXTRAS if self.is_r8e else 0)


def unaudited(*_):
    """The original release is checked as it was reviewed, without the KTX2 audits."""


def original():
    """Release 2c4e6706 as first reviewed. Read at call time, so tests may pin their own."""
    return Version("2c4e6706", RC09, RC_REGISTER_PIN, RC_REGISTER_SIZE, RC_README_PIN, RC_TABLE,
                   DISTANCE_BOUNDS, tuple(EXCLUSIONS), RC_CANAL, None,
                   unaudited, unaudited, unaudited, 37, MAP_LIMIT, mesh_boxes, unaudited)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, f"duplicate key {key}")
        result[key] = value
    return result


def decode(raw):
    return json.loads(raw, object_pairs_hook=unique)


def load(path, limit=None):
    """The bytes of a plain file within its size limit, whatever they hold."""
    limit = limit or SIZE_LIMITS.get(path.suffix, OTHER_LIMIT)
    require(not path.is_symlink() and path.is_file(), f"unsafe file {path}")
    length = path.stat().st_size
    require(0 < length <= limit, f"size limit {path}")
    with path.open("rb") as stream:
        raw = stream.read(length + 1)
    require(len(raw) == length, f"size mismatch {path}")
    return raw


def read(path, digest, size=None, limit=None):
    raw = load(path, limit)
    if size is not None:
        require(type(size) is int and len(raw) == size, f"size mismatch {path}")
    require(hashlib.sha256(raw).hexdigest() == digest, f"SHA256 mismatch {path}")
    return raw


def inventory(city):
    # Only descend through known directories. Never resolve a manifest URI.
    dirs = {"navigation", "water", "modules", "threshold", "release-f09a4544",
            "modules/detail", "modules/distance", "modules/maps"}
    files = set()
    for folder in ["", *sorted(dirs)]:
        path = city / folder
        require(not path.is_symlink() and path.is_dir(), f"unsafe directory {path}")
        for item in path.iterdir():
            name = item.relative_to(city).as_posix()
            require(not item.is_symlink(), f"symlink {name}")
            if name not in dirs:
                require(item.is_file() and len(files) < CITY_FILES, f"unexpected entry {name}")
                files.add(name)
    require(len(files) == CITY_FILES and SUMS in files, "city inventory mismatch")
    return files


def vector(values):
    require(isinstance(values, list) and len(values) == 3 and all(
        type(x) in (float, int) and math.isfinite(x) for x in values
    ), "invalid vector")


def require_node_keys(doc, allowed, name):
    require(all(set(node) <= allowed for node in doc["nodes"]), f"unexpected node transform {name}")


def primitive_boxes(doc, mesh):
    """The POSITION accessor of each primitive, whose min and max are its box."""
    return [doc["accessors"][primitive["attributes"]["POSITION"]]
            for primitive in mesh["primitives"]]


def mesh_boxes(doc, name):
    """The form up to R7: no node moves its mesh, so every mesh's boxes are in the part's space."""
    require_node_keys(doc, {"mesh", "name"}, name)
    return [box for mesh in doc["meshes"] for box in primitive_boxes(doc, mesh)]


def moved(box, offset):
    return {side: [value + shift for value, shift in zip(box[side], offset, strict=True)]
            for side in ("min", "max")}


def is_holder(node):
    """Whether a node is one of the few that may hold others, and has a mesh only if it may."""
    name = node.get("name")
    return ("children" in node and (name in HOLDERS_OF_LEVELS or name in HOLDERS_OF_NODES)
            and ("mesh" in node) == (name in HOLDERS_WITH_A_MESH))


def child_nodes(doc):
    """The index of every node below another, as often as one holds it."""
    return [child for node in doc["nodes"] for child in node.get("children", [])]


def without_groups_in_the_hall(holder, nodes, meshes, levels, label):
    """`holder` with its levels alone. What stands in the hall is there once at most for a level."""
    require_children_are_nodes(holder, nodes, label)
    groups = [child for child in holder["children"]
              if str(nodes[child].get("name")).endswith(BEHIND_THE_GATE)]
    names = [nodes[group]["name"] for group in groups]
    require(len(set(names)) == len(names), f"{label}: groups of one name {names}")
    for group in groups:
        of_the_level = dict(nodes[group], name=nodes[group]["name"].removesuffix(BEHIND_THE_GATE))
        require_level(of_the_level, meshes, levels, label)
    drawn = [nodes[child].get("mesh") for child in holder["children"]]
    require(not groups or len(set(drawn)) == len(drawn), f"{label}: one mesh is drawn twice")
    return dict(holder, children=[child for child in holder["children"] if child not in groups])


def require_holder(holder, nodes, meshes, name):
    """A holder is stood by a translation at most, and holds what its name allows, no more, no
    less."""
    label = f"holder {holder['name']} {name}"
    kept = {"name", "children"} | ({"mesh"} if holder["name"] in HOLDERS_WITH_A_MESH else set())
    require(set(holder) - {"translation"} == kept,
            f"{label}: its node does not hold just a name, a translation and children")
    if holder["name"] in HOLDERS_OF_LEVELS:
        levels = level_meshes(HOLDERS_OF_LEVELS[holder["name"]])
        if holder["name"] == FRONT_OF_THE_GATE:
            holder = without_groups_in_the_hall(holder, nodes, meshes, levels, label)
        require_one_level_each(holder, nodes, meshes, levels, label)
        return
    require_children_are_nodes(holder, nodes, label)
    held = [nodes[child].get("name") for child in holder["children"]]
    require(sorted(held, key=str) == sorted(HOLDERS_OF_NODES[holder["name"]]),
            f"{label}: it holds {held}")


def require_held_levels(nodes, meshes, name):
    """A level that belongs below a holder is not placed beside it, where nothing would tell that
    another level is missing or that it is drawn twice."""
    held_meshes = frozenset().union(*map(level_meshes, HELD_FAMILIES))
    held = frozenset(child_nodes({"nodes": nodes}))
    loose = [mesh for index, node in enumerate(nodes) if "mesh" in node and index not in held
             for mesh in [meshes[node["mesh"]].get("name", "")]
             if MESH_NUMBER.sub("", mesh) in held_meshes]
    require(not loose, f"levels below no holder {name}: {loose}")


def require_held(nodes, name):
    """A node that belongs below a holder stands nowhere else, and a node named as a holder is one,
    the only one of its name."""
    names = Counter(node.get("name") for node in nodes)
    twice = [held for held in (*HOLDERS_OF_LEVELS, *HOLDERS_OF_NODES) if names[held] > 1]
    require(not twice, f"holders of one name {name}: {twice}")
    for index, node in enumerate(nodes):
        above = [other.get("name") for other in nodes if index in other.get("children", ())]
        wanted = [holder for holder, held in HOLDERS_OF_NODES.items() if node.get("name") in held]
        holds = {*HOLDERS_OF_LEVELS, *HOLDERS_OF_NODES} - ONCE_ALONE
        require(node.get("name") not in holds or is_holder(node),
                f"node {node.get('name')} {name} holds nothing")
        require(len(above) <= 1 and (not wanted or above == wanted),
                f"node {node.get('name')} {name} stands below {above}")


def node_offsets(doc, name):
    """Where each node stands in the part's space: a held one from its holder's place."""
    nodes, offsets = doc["nodes"], {}
    for holder in filter(is_holder, nodes):
        require_holder(holder, nodes, doc["meshes"], name)
    require_held(nodes, name)
    require_held_levels(nodes, doc["meshes"], name)

    def stand(index, place):
        node = nodes[index]
        own = node.get("translation", [0, 0, 0])
        vector(own)
        offsets[index] = [a + b for a, b in zip(place, own, strict=True)]
        for child in node.get("children", ()):
            stand(child, offsets[index])

    held = frozenset(child_nodes(doc))
    for index in range(len(nodes)):
        if index not in held:
            stand(index, [0, 0, 0])
    return offsets


def require_moved_nodes(nodes, meshes, name):
    """Every node but a holder places a mesh, stood by a translation and nothing else, and every
    mesh is placed, so that no geometry escapes the bounds."""
    alone = [node for node in nodes if not is_holder(node)]
    require_node_keys({"nodes": alone}, {"mesh", "name", "translation"}, name)
    placing = [node for node in nodes if not is_holder(node) or "mesh" in node]
    require(all("mesh" in node for node in placing), f"node without mesh {name}")
    require(all(type(node["mesh"]) is int for node in placing)
            and {node["mesh"] for node in placing} == set(range(len(meshes))),
            f"nodes and meshes do not match {name}")


def node_boxes(doc, name):
    """The form from R8: a node may stand its mesh away from the part's origin, by a translation
    and nothing else. A holder stands what it holds in the same way."""
    nodes, meshes = doc["nodes"], doc["meshes"]
    require_moved_nodes(nodes, meshes, name)
    offsets = node_offsets(doc, name)
    return [moved(box, offsets[index]) for index, node in enumerate(nodes) if "mesh" in node
            for box in primitive_boxes(doc, meshes[node["mesh"]])]


def turned_matrix(turn, size, place):
    """The column-major matrix of a copy of `size`, turned by `turn` about the upright axis and
    stood at `place`. It is right-handed."""
    wide, high, deep = size
    cos, sin = math.cos(turn), math.sin(turn)
    return (wide * cos, 0, wide * sin, 0, 0, high, 0, 0, -deep * sin, 0, deep * cos, 0, *place, 1)


def require_matrix(matrix, label):
    require(isinstance(matrix, list) and len(matrix) == 16
            and all(type(value) in (int, float) and math.isfinite(value) for value in matrix),
            f"{label}: matrix is not 16 finite numbers")


def require_upright_turn(matrix, sizes, label):
    require_matrix(matrix, label)
    turn = math.atan2(matrix[2], matrix[0])
    require(any(all(abs(found - wanted) <= MATRIX_TOLERANCE for found, wanted
                    in zip(matrix, turned_matrix(turn, size, matrix[12:15])))
                for size in sizes),
            f"{label}: not an upright turn of a known size")


def require_level(node, meshes, levels, label):
    require(set(node) == {"name", "mesh"},
            f"{label}: a level node holds more or less than a name and a mesh")
    require(type(node["mesh"]) is int and 0 <= node["mesh"] < len(meshes),
            f"{label}: no mesh {node['mesh']}")
    mesh = meshes[node["mesh"]].get("name")
    require(mesh in levels, f"{label}: {mesh} is no level")
    require(node["name"] == mesh, f"{label}: node {node['name']} places mesh {mesh}")


def require_children_are_nodes(top, nodes, label):
    require(all(type(child) is int and 0 <= child < len(nodes) for child in top["children"]),
            f"{label}: a child is no node")


def require_one_level_each(top, nodes, meshes, levels, label):
    """`top` holds one level for each distance `levels` knows, by the names of `levels`."""
    require_children_are_nodes(top, nodes, label)
    below = [nodes[child] for child in top["children"]]
    for level in below:
        require_level(level, meshes, levels, label)
    wanted = [distance for distance in DISTANCES if distance in levels.values()]
    require(sorted(levels[level["name"]] for level in below) == sorted(wanted),
            f"{label}: not one level for each of {', '.join(wanted)}")


def sizes_for(kind, house, matrix):
    """The sizes that a copy on `house` may have: the known ones, those fitted to the house, and on
    some houses its own height for all three, if that is no smaller and no larger than allowed."""
    if house not in kind.even_houses:
        return (*kind.sizes, *((size,) * 3 for size in kind.fitted_sizes.get(house, ())))
    low, high = kind.even_houses[house]
    even = low <= matrix[5] <= high
    return (*kind.sizes, (matrix[5],) * 3) if even else kind.sizes


def require_top_node(top, nodes, meshes, kind, houses):
    """A copy's top node: its house's name, its matrix, and one level for each distance."""
    label = f"{kind.noun} {top.get('name')}"
    require(set(top) == {"name", "matrix", "children"},
            f"{label}: its node does not hold just a name, a matrix and children")
    named = kind.name.fullmatch(top["name"])
    require(named and named["house"] in houses,
            f"{label}: not {kind.name_form} of a house of the register")
    require_matrix(top["matrix"], label)
    require_upright_turn(top["matrix"], sizes_for(kind, named["house"], top["matrix"]), label)
    require_one_level_each(top, nodes, meshes, kind.levels, label)


def scene_nodes(doc):
    """The indices of the nodes that the scene the game shows holds itself."""
    return doc["scenes"][doc.get("scene", 0)]["nodes"]


def require_turned_nodes(doc, name, kind, houses):
    """The scene holds each copy's top node, every other node is a level of exactly one copy,
    and every mesh is a level, placed or not."""
    nodes, meshes = doc["nodes"], doc["meshes"]
    shown = scene_nodes(doc)
    held, named = list(shown), set()
    for index in shown:
        top = nodes[index]
        require_top_node(top, nodes, meshes, kind, houses)
        require(top["name"] not in named, f"{kind.noun} {top['name']}: named twice")
        named.add(top["name"])
        held += top["children"]
    require(all(type(index) is int for index in held) and sorted(held) == list(range(len(nodes))),
            f"nodes are not each one {kind.noun} or one level of it {name}")
    for mesh in meshes:
        require(mesh.get("name") in kind.levels, f"{name}: mesh {mesh.get('name')} is no level")


def any_number_of_copies(doc, name):
    """The windows are as many as the walls take, and they share their meshes."""


def top_nodes(doc):
    """The top node of each copy of a part of turned nodes."""
    return [doc["nodes"][index] for index in scene_nodes(doc)]


def level_boxes(doc, top, child):
    """The box of each primitive of the level `child`, where the matrix of `top` puts it."""
    mesh = doc["meshes"][doc["nodes"][child]["mesh"]]
    return [box_through(top["matrix"], box) for box in primitive_boxes(doc, mesh)]


def require_every_roof(doc, name):
    """The city has one of the ROOF_COUNTS of barrel roofs."""
    roofs = len(scene_nodes(doc))
    require(roofs in ROOF_COUNTS,
            f"{roofs} roofs, not {' or '.join(map(str, ROOF_COUNTS))}: {name}")


def require_own_meshes(doc, name):
    """Each roof has three meshes of its own."""
    placed = sorted(node["mesh"] for node in doc["nodes"] if "mesh" in node)
    require(placed == list(range(len(doc["meshes"]))),
            f"each mesh is not of exactly one roof {name}")


def require_places_apart(doc):
    for one, other in itertools.combinations(top_nodes(doc), 2):
        apart = max(abs(here - there)
                    for here, there in zip(one["matrix"][12:15], other["matrix"][12:15]))
        require(apart > ROOFS_APART_M,
                f"roof {other['name']}: stands at the place of roof {one['name']}")


def require_numbers_from_zero(doc):
    numbers = defaultdict(set)
    for top in top_nodes(doc):
        named = ROOF_NAME.fullmatch(top["name"])
        numbers[named["house"]].add(int(named["number"]))
    for house, found in numbers.items():
        require(found == set(range(len(found))),
                f"{house}: its roofs are not numbered from 0 without gaps")


def spread(boxes):
    """The most that `boxes` differ on any of their six sides."""
    return max(max(values) - min(values)
               for side in ("min", "max") for values in zip(*(box[side] for box in boxes)))


def require_levels_alike(doc):
    """The three levels of each roof are one shape at one place."""
    for top in top_nodes(doc):
        bounds = [placed_bounds(level_boxes(doc, top, child), (0, 0, 0))
                  for child in top["children"]]
        require(spread(bounds) <= ROOF_LEVEL_SPREAD_M,
                f"roof {top['name']}: its levels' bounds differ by more than "
                f"{ROOF_LEVEL_SPREAD_M} m")


def require_roofs_together(doc, name):
    require_every_roof(doc, name)
    require_own_meshes(doc, name)
    require_places_apart(doc)
    require_numbers_from_zero(doc)
    require_levels_alike(doc)


class TurnedKind(NamedTuple):
    """What a part of turned nodes stands, each copy by a top node with its levels below."""
    noun: str               # one copy
    name_form: str          # how a top node's name reads
    name: re.Pattern        # that form, with the group `house`
    sizes: tuple            # wide, high and deep
    even_houses: Mapping    # where a copy may also have one size of its own for all three, and
                            # the smallest and the largest it may be
    fitted_sizes: Mapping   # where a copy may also be as wide as high and deep, by those sizes
    levels: Mapping         # each level mesh by the distance it serves
    require_together: Callable  # (GLB JSON, name): what is asked of all the copies


TURNED_KINDS = MappingProxyType({
    WINDOW_PART: TurnedKind("window", "HOUSE.window-NN", WINDOW_NAME, WINDOW_SIZES,
                            EVEN_WINDOW_HOUSES, FITTED_WINDOW_SIZES, level_meshes("tall-window-"),
                            any_number_of_copies),
    ROOF_PART: TurnedKind("roof", "HOUSE.roof-N", ROOF_NAME, ROOF_SIZES, MappingProxyType({}),
                          MappingProxyType({}), level_meshes("barrel-roof-"),
                          require_roofs_together),
})


def transformed(matrix, point):
    """`point` through the column-major `matrix`."""
    return [sum(matrix[4 * column + axis] * value for column, value in enumerate((*point, 1)))
            for axis in range(3)]


def box_through(matrix, box):
    """The box of the eight corners of `box` through `matrix`."""
    vector(box["min"])
    vector(box["max"])
    corners = [transformed(matrix, corner)
               for corner in itertools.product(*zip(box["min"], box["max"]))]
    return {side: [extreme(values) for values in zip(*corners)]
            for side, extreme in (("min", min), ("max", max))}


def stood_boxes(doc, index):
    """The box of each primitive below the top node `index`, where its matrix puts it."""
    top = doc["nodes"][index]
    return [box for child in top["children"] for box in level_boxes(doc, top, child)]


def turned_boxes(doc, name, kind, houses):
    """The form of a part of turned nodes: each level mesh stands where its copy's matrix puts
    it."""
    require_turned_nodes(doc, name, kind, houses)
    kind.require_together(doc, name)
    return [box for index in scene_nodes(doc) for box in stood_boxes(doc, index)]


class DomeKind(NamedTuple):
    """What a part of domes stands."""
    name_form: str     # how a dome's name reads
    name: re.Pattern   # that form, with the groups `place`, of its house if it names one, `number`
                       # and, where only some domes have panes, `glazed`
    count: int
    sizes: tuple       # the smallest and the largest
    pane: re.Pattern   # a pane's name, with the group `house`

    def names_house(self, name):
        return bool(self.name.fullmatch(name)["place"])

    def has_panes(self, name):
        named = self.name.fullmatch(name).groupdict()
        return bool(named.get("glazed", True))


DOME_KINDS = MappingProxyType({
    DOME_PART: DomeKind("house-dome-PLACE or house-dome-PLACE-N", DOME_NAME, 27, (0.3, 1.5),
                        PANE_NAME),
    TOWER_DOME_PART: DomeKind("tower-dome-NN or tower-dome-PLACE", TOWER_DOME_NAME, 82, (0.3, 3),
                              WORKS_PANE_NAME)})


def require_dome_name(name, kind):
    require(kind.name.fullmatch(name), f"dome {name}: not {kind.name_form}")


def house_of_dome(name, houses, kind):
    """The one house of `houses` at the place a dome's name tells."""
    require_dome_name(name, kind)
    place = kind.name.fullmatch(name)["place"]
    found = [house for house in houses if house.startswith(f"{place}-")]
    require(len(found) == 1,
            f"dome {name}: {len(found)} houses of the register are at {place}")
    return found[0]


def even_size(matrix, label):
    """The size of an upright copy that is as wide as it is high and deep."""
    require(isinstance(matrix, list) and len(matrix) == 16, f"{label}: matrix is not 16 numbers")
    size = matrix[5]
    require_upright_turn(matrix, ((size,) * 3,), label)
    return size


def require_dome(dome, doc, sizes, label):
    """A dome's node: one size, not turned, as its panes stand by the world's axes, and below it the
    meshes of each level, each another one, one shape at one place."""
    require(set(dome) == {"name", "matrix", "children"},
            f"{label}: its node does not hold just a name, a matrix and children")
    low, high = sizes
    require(low <= even_size(dome["matrix"], label) <= high,
            f"{label}: not of a size from {low} to {high}")
    require(max(abs(dome["matrix"][2]), abs(dome["matrix"][8])) <= MATRIX_TOLERANCE
            and dome["matrix"][0] > 0, f"{label}: turned")
    levels = level_meshes("house-dome-")
    require_children_are_nodes(dome, doc["nodes"], label)
    held, boxes = Counter(), defaultdict(list)
    for child in dome["children"]:
        level = doc["nodes"][child]
        require_level(level, doc["meshes"], levels, label)
        held[level["name"]] += 1
        boxes[level["name"]] += level_boxes(doc, dome, child)
    require(held == {f"house-dome-{distance}": DOME_MESHES_A_LEVEL for distance in DISTANCES},
            f"{label}: not {DOME_MESHES_A_LEVEL} meshes each for {', '.join(DISTANCES)}")
    require(len({doc["nodes"][child]["mesh"] for child in dome["children"]})
            == len(dome["children"]), f"{label}: places a mesh twice")
    bounds = [placed_bounds(found, (0, 0, 0)) for found in boxes.values()]
    require(spread(bounds) <= ROOF_LEVEL_SPREAD_M,
            f"{label}: its levels' bounds differ by more than {ROOF_LEVEL_SPREAD_M} m")


def require_pane(pane, doc, house, houses, label):
    """A pane's node, wherever it stands."""
    require(set(pane) == {"name", "matrix", "mesh"},
            f"{label}: its node does not hold just a name, a matrix and a mesh")
    require(house in houses, f"{label}: of no house of the register")
    require(type(pane["mesh"]) is int and 0 <= pane["mesh"] < len(doc["meshes"])
            and doc["meshes"][pane["mesh"]].get("name") == PANE_MESH,
            f"{label}: does not place the mesh {PANE_MESH}")
    even_size(pane["matrix"], label)


def place_of_pane(pane, dome, label):
    """On which side of its dome a pane stands, and on which of the PANE_RADII_M: in the middle of
    that side and looking outward."""
    size = dome["matrix"][5]
    require(abs(pane["matrix"][5] - PANE_SIZE * size) <= MATRIX_TOLERANCE,
            f"{label}: not of its dome's size")
    east, up, south = (there - here for there, here in
                       zip(pane["matrix"][12:15], dome["matrix"][12:15]))
    side = math.floor(math.atan2(east, south) / math.tau * PANES_A_DOME) % PANES_A_DOME
    turn = (side + 0.5) / PANES_A_DOME * math.tau
    outward = math.sin(turn), math.cos(turn)
    off = {radius: math.dist((east, up, south), (size * radius * outward[0], size * PANE_FOOT_M,
                                                 size * radius * outward[1]))
           for radius in PANE_RADII_M}
    radius = min(off, key=off.get)
    require(off[radius] <= PANE_OFF_M, f"{label}: not in its place on the dome")
    facing = (value / pane["matrix"][5] for value in (pane["matrix"][8], pane["matrix"][10]))
    require(math.dist(tuple(facing), outward) <= 2 * MATRIX_TOLERANCE,
            f"{label}: does not look away from its dome")
    return side, radius


def require_glazed(domes, panes, houses, kind):
    """Each dome that has panes has one on each side of its one drum, named after its house. A pane
    is of the dome whose axis is nearest for the dome's size."""
    glazed = {name: [] for name in domes if kind.has_panes(name)}
    for name, pane in panes.items():
        label = f"pane {name}"
        house = kind.pane.fullmatch(name)["house"]
        own = [dome for dome in glazed if house_of_dome(dome, houses, kind) == house]
        require(own, f"{label}: its house has no dome")
        nearest = min(own, key=lambda dome: math.dist(
            domes[dome]["matrix"][12:15], pane["matrix"][12:15]) / domes[dome]["matrix"][5])
        glazed[nearest].append(place_of_pane(pane, domes[nearest], label))
    for name, places in glazed.items():
        require(sorted(side for side, _ in places) == list(range(PANES_A_DOME)),
                f"dome {name}: not one pane on each of its {PANES_A_DOME} sides")
        require(len({radius for _, radius in places}) == 1,
                f"dome {name}: its panes stand on two drums")


def require_domes_numbered(names, kind):
    """The first dome of a house has no number, the next ones have 1, 2 and so on. The domes that
    name no house are numbered from 01."""
    numbers = defaultdict(set)
    for named in map(kind.name.fullmatch, names):
        numbers[named["place"]].add(int(named["number"] or 0))
    for place, found in numbers.items():
        first = 0 if place else 1
        require(found == set(range(first, first + len(found))),
                f"{place or 'towers'}: its domes are not numbered without gaps")


def require_domes_apart(domes):
    for (one, here), (other, there) in itertools.combinations(domes.items(), 2):
        require(math.dist(here["matrix"][12:15], there["matrix"][12:15]) > DOMES_APART_M,
                f"dome {other}: stands at the place of dome {one}")


def domes_and_panes(doc, houses, kind):
    """The nodes of the scene by their names, each right by itself: the domes, and the panes."""
    domes, panes = {}, {}
    for index in scene_nodes(doc):
        node = doc["nodes"][index]
        name = node.get("name", "")
        of_house = kind.pane.fullmatch(name)
        found, noun = (panes, "pane") if of_house else (domes, "dome")
        label = f"{noun} {name}"
        require(name not in found, f"{label}: named twice")
        if of_house:
            require_pane(node, doc, of_house["house"], houses, label)
        else:
            require_dome_name(name, kind)
            if kind.names_house(name):
                house_of_dome(name, houses, kind)
            require_dome(node, doc, kind.sizes, label)
        found[name] = node
    return domes, panes


def dome_boxes(doc, name, houses, kind):
    """The form of a part of domes."""
    domes, panes = domes_and_panes(doc, houses, kind)
    require(len(domes) == kind.count, f"{len(domes)} domes, not {kind.count}: {name}")
    require(sorted([*scene_nodes(doc), *child_nodes(doc)]) == list(range(len(doc["nodes"]))),
            f"nodes are not each one dome, one level of it or one pane {name}")
    require_domes_numbered(domes, kind)
    require_domes_apart(domes)
    require_glazed(domes, panes, houses, kind)
    require({node["mesh"] for node in doc["nodes"] if "mesh" in node}
            == set(range(len(doc["meshes"]))), f"a mesh that no node places {name}")
    return [box for index in scene_nodes(doc) for box in dome_node_boxes(doc, index)]


def no_window_twice(windows, domes):
    """The game knows a window by its name, so no pane of a dome is named as a tall window is.
    Each part is given as `turned_places` returns it."""
    names = {name for name, _ in windows if name} & {name for name, _ in domes if name}
    require(not names, f"windows of a wall and of a dome too: {', '.join(sorted(names))}")


# The windows of the Weigh House's round wall. The game's `round_wall.rs` knows them by these names
# and keeps some of them lit all night.
ROUND_WALL_HOUSE, ROUND_WALL = "weigh-house", "drum-wall"
ROUND_WALL_WINDOWS = tuple(f"{ROUND_WALL_HOUSE}.window-{number}" for number in range(27, 47))


def require_round_wall_windows(house, windows):
    """A house that stands the round wall has each of its windows by name: one of another name would
    sleep with the other houses. Both parts are given as their rules' places return them."""
    if ROUND_WALL not in {name for name, *_ in house}:
        return
    missing = sorted(set(ROUND_WALL_WINDOWS) - {name for name, *_ in windows})
    require(not missing, f"windows of the round wall missing: {', '.join(missing)}")


TRIANGLES = 4  # The glTF mode of a primitive whose corners make a triangle by threes.


def read_triangles(doc, binary, primitive, name):
    """The corners of each triangle of a primitive."""
    require(primitive.get("mode", TRIANGLES) == TRIANGLES, f"not separate triangles {name}")
    accessor = doc["accessors"][primitive["indices"]]
    view, count = doc["bufferViews"][accessor["bufferView"]], accessor["count"]
    start = view.get("byteOffset", 0) + accessor.get("byteOffset", 0)
    require(accessor["componentType"] == 5123 and "sparse" not in accessor
            and "byteStride" not in view and start + 2 * count <= len(binary),
            f"triangle layout {name}")
    indices = array("H")
    indices.frombytes(binary[start:start + 2 * count])
    if sys.byteorder == "big":
        indices.byteswap()
    flat = read_positions(doc, binary, doc["accessors"][primitive["attributes"]["POSITION"]], name)
    require(max(indices) < len(flat) // 3, f"a triangle without a corner {name}")
    points = [flat[at:at + 3] for at in range(0, len(flat), 3)]
    return [tuple(points[index] for index in indices[at:at + 3]) for at in range(0, count, 3)]


def cut_at_height(triangle, height):
    """The line, seen from above, along which a triangle passes the height, or None."""
    ends = []
    for one, other in zip(triangle, (*triangle[1:], triangle[0])):
        if (one[1] > height) != (other[1] > height):
            part = (height - one[1]) / (other[1] - one[1])
            ends.append(tuple(one[axis] + part * (other[axis] - one[axis]) for axis in (0, 2)))
    return ends or None


def stands_in_the_look(line, outward):
    """Whether a line at the height of the look crosses it on the drum."""
    (east, south), (sin, cos) = zip(*line), outward
    beside = [e * cos - s * sin for e, s in zip(east, south)]
    along = [e * sin + s * cos for e, s in zip(east, south)]
    if (beside[0] > 0) == (beside[1] > 0):
        return False
    part = beside[0] / (beside[0] - beside[1])
    near, far = DRUM_RADII_M
    return near < along[0] + part * (along[1] - along[0]) < far


def closed_looks(doc, binary, mesh, name):
    """How many of the looks through the windows of a dome's mesh end on something but glass."""
    require(all("material" in primitive for primitive in mesh["primitives"]),
            f"mesh {mesh.get('name')}: a primitive without a material {name}")
    solid = [primitive for primitive in mesh["primitives"]
             if not GLASS_MATERIAL.search(doc["materials"][primitive["material"]]["name"])]
    lines = [line for primitive in solid
             for triangle in read_triangles(doc, binary, primitive, name)
             if (line := cut_at_height(triangle, GLASS_MIDDLE_M))]
    turns = [math.radians((side + 0.5) * 360 / PANES_A_DOME + beside)
             for side in range(PANES_A_DOME) for beside in LOOKS_DEGREES]
    return sum(any(stands_in_the_look(line, (math.sin(turn), math.cos(turn))) for line in lines)
               for turn in turns)


def open_dome_places(raw, name):
    """turned_places, and every level of every dome lets one look through all its windows."""
    doc, binary = glb_chunks(raw, name)
    for number, mesh in enumerate(doc["meshes"]):
        if mesh["name"] != PANE_MESH:
            closed = closed_looks(doc, binary, mesh, name)
            require(closed == 0, f"mesh {number} {mesh['name']}: {closed} of "
                                 f"{PANES_A_DOME * len(LOOKS_DEGREES)} looks through its windows "
                                 f"are closed {name}")
    return turned_places(raw, name)


def dome_node_boxes(doc, index):
    """The box of each primitive of a dome or of a pane, where its matrix puts it."""
    node = doc["nodes"][index]
    if "children" in node:
        return stood_boxes(doc, index)
    return level_boxes(doc, node, index)


def upright_turn(up, w):
    """The angle of a quaternion about the upright axis, the same for its negative."""
    if (w, up) < (0, 0):
        up, w = -up, -w
    return 2 * math.atan2(up, w)


def turn_upright(rotation, label):
    """The angle of the quaternion `rotation`, which must be a turn about the upright axis."""
    require(isinstance(rotation, list) and len(rotation) == 4
            and all(type(value) in (int, float) and math.isfinite(value) for value in rotation)
            and rotation[0] == rotation[2] == 0
            and abs(math.hypot(*rotation) - 1) <= MATRIX_TOLERANCE,
            f"{label}: not an upright turn")
    return upright_turn(rotation[1], rotation[3])


def lantern_stand(node, label):
    """Where a node stands, its turn about the upright axis in radians and its size."""
    require(set(node) == {"name", "mesh", "translation", "rotation", "scale"},
            f"{label}: its node does not hold just a name, a mesh and its stand")
    vector(node["translation"])
    vector(node["scale"])
    turn, size = turn_upright(node["rotation"], label), node["scale"]
    low, high = LANTERN_SIZES
    require(size[0] == size[1] == size[2] and low <= size[0] <= high,
            f"{label}: not one size from {low} to {high}")
    return tuple(node["translation"]), turn, size[0]


def half_turned(stand):
    """The stand of the bracket under a lantern: it reaches the other way, back to the wall."""
    place, turn, size = stand
    return place, turn + math.pi, size


def same_stand(one, other):
    """The same place and size, and turns that differ by rounding or whole rounds alone."""
    return (one[0] == other[0] and one[2] == other[2]
            and abs(math.remainder(one[1] - other[1], math.tau)) <= MATRIX_TOLERANCE)


def lanterns_by_number(doc):
    """Each lantern's nodes, as the matches of their names, and its one stand: that of its far
    level, which both tiers hold."""
    named, stands = defaultdict(list), {}
    for node in doc["nodes"]:
        label = f"lantern node {node.get('name')}"
        found = LANTERN_NAME.fullmatch(node.get("name", ""))
        require(found, f"{label}: no name of a stair lantern")
        mesh = node.get("mesh")
        require(type(mesh) is int and 0 <= mesh < len(doc["meshes"])
                and doc["meshes"][mesh].get("name") == found["mesh"],
                f"{label}: does not place the mesh of its name")
        stand = lantern_stand(node, label)
        if not found["distance"]:
            stand = half_turned(stand)
        require(same_stand(stands.setdefault(found["number"], stand), stand),
                f"{label}: stands apart from the rest of its lantern")
        if found["distance"] == "far":
            stands[found["number"]] = stand
        named[found["number"]].append(found)
    return named, stands


def require_whole_lantern(number, found, distances):
    """One lantern: a level for each of `distances`, all with a post or all without, and at most
    one bracket."""
    levels = [name for name in found if name["distance"]]
    require(sorted(name["distance"] for name in levels) == sorted(distances),
            f"lantern {number}: not one level each for {', '.join(distances)}")
    require(len({name["head"] for name in levels}) == 1,
            f"lantern {number}: some levels have a post and some have none")
    require(len(found) - len(levels) <= 1, f"lantern {number}: more than one bracket")


def require_lanterns_apart(stands):
    for (one, here), (other, there) in itertools.combinations(sorted(stands.items()), 2):
        require(math.dist(here[0], there[0]) > LANTERNS_APART_M,
                f"lantern {other}: stands at the place of lantern {one}")


def lantern_boxes(doc, name):
    """The form of the stair lanterns' part. The near model holds the three levels of each, the
    distance model the far one alone."""
    distances = DISTANCES if "/detail/" in name else DISTANCES[-1:]
    named, stands = lanterns_by_number(doc)
    require({int(number) for number in named} in (LANTERNS_TO_R12, LANTERNS_TO_R12 - LANTERNS_GONE),
            f"not the lanterns 01 to {max(LANTERNS_TO_R12)}, with or without the "
            f"{len(LANTERNS_GONE)} that left in R13: {name}")
    for number, found in named.items():
        require_whole_lantern(number, found, distances)
    require_lanterns_apart(stands)
    require({node["mesh"] for node in doc["nodes"]} == set(range(len(doc["meshes"]))),
            f"a mesh that no lantern places {name}")
    require(len({mesh["name"] for mesh in doc["meshes"]}) == len(doc["meshes"]),
            f"two meshes of one name {name}")
    return [box for node in doc["nodes"] for box in lantern_node_boxes(doc, node)]


def lantern_node_boxes(doc, node):
    """The box of each primitive that `node` places, where its stand puts it."""
    place, turn, size = lantern_stand(node, node["name"])
    return upright_node_boxes(doc, node, place, turn, (size, size, size))


def upright_node_boxes(doc, node, place, turn, size):
    """The box of each primitive of `node`'s mesh, `size` wide, high and deep, turned upright and
    at `place`."""
    # turned_matrix turns the other way round than a quaternion about the upright axis.
    matrix = turned_matrix(-turn, size, place)
    return [box_through(matrix, box)
            for box in primitive_boxes(doc, doc["meshes"][node["mesh"]])]


def lantern_places(raw, name):
    """What the two tiers of the lanterns have alike: each one's stand, post and bracket."""
    doc, _ = glb_chunks(raw, name)
    named, stands = lanterns_by_number(doc)
    return sorted((number, stands[number], any(one["head"] for one in found),
                   any(not one["distance"] for one in found))
                  for number, found in named.items())


class LevelledKind(NamedTuple):
    """What a part of pieces with levels stands. Each node places one level of one piece."""
    noun: str           # one piece
    name: re.Pattern    # a node's name, with the groups `kind`, `distance` and `place`
    counts: Mapping     # by kind, how many pieces the newest city has
    sizes: Mapping      # by kind, those it may have. The game changes levels nearer or farther by
                        # as much.
    meshes: Mapping     # by kind, what the names of its level meshes begin with
    distances: Mapping  # by tier, the levels each piece has there
    turned: frozenset = frozenset()       # the kinds whose pieces may be turned upright
    without_far: frozenset = frozenset()  # the kinds that are not drawn far away
    near_only: frozenset = frozenset()    # the kinds that are drawn near alone
    without_place: frozenset = frozenset()  # the kinds of one piece, whose name tells no place
    earlier_counts: tuple = ()  # by kind, what other numbers a city before had: one mapping a city
    shortest: Mapping = MappingProxyType({})  # by kind whose pieces share a mesh at several
                                              # lengths, the least share of its size in depth
    levels_apart: Mapping = MappingProxyType({})  # by kind whose shapes share a mesh name, the
                                                  # most that each side of a piece's levels differs

    def allows(self, shape, scale):
        """Whether a piece of the kind `shape` may have the scale `scale`. A shortened piece is
        never larger than its size, so the game changes its levels where it changes the others'."""
        shortest = self.shortest.get(shape, 1)
        return any(scale[:2] == [size] * 2 and shortest * size <= scale[2] <= size
                   for size in self.sizes[shape])

    def counts_of(self, shape):
        """How many pieces of the kind `shape` a city may have, the newest city's number first."""
        return list(dict.fromkeys(counts[shape] for counts in self.city_counts()))

    def city_counts(self):
        """By kind, how many pieces each city has, the newest city first."""
        return [self.counts, *({**self.counts, **earlier} for earlier in self.earlier_counts)]

    def levels_of(self, shape, tier):
        """The levels a piece of the kind `shape` has in `tier`."""
        return [distance for distance in self.distances[tier]
                if (distance != "far" or shape not in self.without_far)
                and (distance == "near" or shape not in self.near_only)]

    def in_tier(self, tier):
        """This kind of part with the shapes alone that have a level in `tier`."""
        def held(counts):
            return {shape: count for shape, count in counts.items() if self.levels_of(shape, tier)}
        return self._replace(counts=held(self.counts),
                             earlier_counts=tuple(map(held, self.earlier_counts)))


PIECES_APART_M = 0.01  # Nearer than this, two pieces of one kind are one piece laid twice.
# R13 closes the crack behind the top step of each of the three flights with a row of stones, one
# more worn strip a flight. The cities up to R12 do not have it.
STEP_COUNTS = {"step": 154, "walked": 18, "post": 66, "bars": 60, "rail": 60}
STEP_COUNTS_TO_R12 = {"walked": 15}
# With the old courtyard house its door and its two wall lamps leave the city in R13.
DOOR_COUNTS = {"great-door": 75, "city-lamp-wall": 74, "lift-leaf": 8}
DOOR_COUNTS_TO_R12 = {"great-door": 76, "city-lamp-wall": 76}
# First the two side passages lost four posts and three spans each. In R26 the two railings outward
# from the lowest lanterns go as well, three posts and two spans each.
RAIL_COUNTS = {"post": 110, "bars": 99, "rail": 99}
RAIL_COUNTS_TO_R25 = {"post": 116, "bars": 103, "rail": 103}
RAIL_COUNTS_BEFORE_THE_PASSAGES = {"post": 124, "bars": 109, "rail": 109}
# A bay is the bars and the rail, an end is a post of its own. On the landings a bay has the post
# before it, and the end is the last post of a run. R26 has them on the landings and the flights.
# The cities from R13 to R25 have them on the 14 landings and in the 4 bays of the forecourt alone:
# their flights keep the old bars.
# A tip rounds the hand rail where it ends freely, since R26.
SIDE_RAIL_COUNTS = {"bay": 205, "end": 205, "tip": 80}
SIDE_RAIL_COUNTS_TO_R25 = {"bay": 40, "end": 14, "tip": 0}
# The flights' bays of one rise share a mesh, and each is as long as its own scale makes it.
SHORTEST_SIDE_RAIL = {"bay": 0.39}
# East, up and south in the mesh's own units, the length of a run lying south. Measured on R27 and
# R13's railing: the feet of a bay's bars end up to 0.612 apart, its ends 0.067, an end post's
# sides 0.109.
SIDE_RAIL_LEVELS_APART = {
    "bay": {"min": (0.12, 0.62, 0.07), "max": (0.12, 0.08, 0.03)},
    "end": {"min": (0.02, 0.01, 0.11), "max": (0.02, 0.01, 0.09)}}
ROOF_GARDEN_COUNTS = {"stud": 287, "kerb": 27, "strip": 27, "soil": 27, "moss": 27, "parapet": 15,
                      "seat": 12, "hatch": 1, "paving": 1}
STONE_SIZE = 0.55  # Of every piece of the stairs and of the roof garden.
# A small door's lamp is as much smaller as the door. A leaf fits the lift's opening.
DOOR_SIZES = MappingProxyType({
    **dict.fromkeys(("great-door", "door-left", "door-right"), (0.68, 0.74, 0.88, 1)),
    "city-lamp-wall": (2.18 * 0.74, 2.18),
    "lift-leaf": (2.36 / 5.88,)})
STONE_LEVELS = MappingProxyType({"detail": DISTANCES, "distance": ("middle", "far")})


def stone_kind(noun, counts, **more):
    """A part of stone pieces of the kinds in `counts`, all of one size and with alike levels."""
    name = re.compile(rf"(?P<kind>{'|'.join(counts)})-(?P<distance>{'|'.join(DISTANCES)})"
                      r"(?:-(?P<place>[a-z0-9.-]+))?")
    return LevelledKind(noun, name, counts, dict.fromkeys(counts, (STONE_SIZE,)),
                        dict.fromkeys(counts, "stair-lantern-"), STONE_LEVELS, **more)


LEVELLED_KINDS = MappingProxyType({
    STEP_PART: stone_kind("piece of the stair", STEP_COUNTS, earlier_counts=(STEP_COUNTS_TO_R12,)),
    RAIL_PART: stone_kind("piece of the stairs' rails", RAIL_COUNTS,
                          turned=frozenset(RAIL_COUNTS),
                          earlier_counts=(RAIL_COUNTS_TO_R25, RAIL_COUNTS_BEFORE_THE_PASSAGES)),
    SIDE_RAIL_PART: stone_kind("piece of the side stairs' rails", SIDE_RAIL_COUNTS,
                               turned=frozenset(SIDE_RAIL_COUNTS),
                               earlier_counts=(SIDE_RAIL_COUNTS_TO_R25,),
                               near_only=frozenset({"tip"}),
                               shortest=SHORTEST_SIDE_RAIL,
                               levels_apart=SIDE_RAIL_LEVELS_APART),
    SHORT_STEP_PART: stone_kind("step of the short stairs", {"short": 216}),
    ROOF_GARDEN_PART: stone_kind("piece of the roof garden", ROOF_GARDEN_COUNTS,
                                 turned=frozenset({"stud"}), without_far=frozenset({"stud"}),
                                 without_place=frozenset({"hatch", "paving"})),
    # The game lights the ground under a lamp by its node's name (data/home/lamp_light.ron).
    LAMP_PART: LevelledKind(
        "city lamp",
        re.compile(rf"city-lamp-(?P<kind>street|head|bridge)-(?P<distance>{'|'.join(DISTANCES)})-"
                   r"(?P<place>[0-9]{3})"),
        {"street": 202, "head": 52, "bridge": 10},
        {"street": (1,), "head": (1.6,), "bridge": (0.72,)},
        {"street": "stair-lantern-", "head": "stair-lantern-head-", "bridge": "stair-lantern-"},
        {"detail": DISTANCES, "distance": DISTANCES}),
    # The doors of houses and halls, the lamp on the wall above each, and the leaves of the lifts.
    # The wall lamps are named as the city's lamps, so that the game lights the ground under them.
    DOOR_PART: LevelledKind(
        "piece of the doors",
        re.compile(rf"(?P<kind>great-door|door-left|door-right|city-lamp-wall|lift-leaf)-(?P<distance>"
                   rf"{'|'.join(DISTANCES)})-(?P<place>[0-9]{{3}})"),
        DOOR_COUNTS, DOOR_SIZES,
        dict.fromkeys(DOOR_SIZES, "stair-lantern-"), {"detail": DISTANCES, "distance": DISTANCES},
        turned=frozenset(DOOR_SIZES), earlier_counts=(DOOR_COUNTS_TO_R12,)),
})


def levelled_stand(node, shape, kind, label):
    """Where a node of the kind `shape` stands and how far it is turned. It has a size of its
    kind."""
    require(set(node) - {"rotation"} == {"name", "mesh", "translation", "scale"},
            f"{label}: its node does not hold just a name, a mesh and its stand")
    vector(node["translation"])
    rotation = node.get("rotation", UNTURNED)
    require(rotation == UNTURNED or shape in kind.turned, f"{label}: turned")
    vector(node["scale"])
    require(kind.allows(shape, node["scale"]),
            f"{label}: not of the size {' or '.join(map(str, kind.sizes[shape]))}")
    return tuple(node["translation"]), turn_upright(rotation, label)


# The doors at the foot of the two lantern towers. The tower's own arch is their frame.
ARCH_DOORS = frozenset({"077", "078"})
HINGE = 2.23, 0.79, 0.16  # A leaf's pivot in its frame: to the side, over the sill, and forward.


def require_hinges(stands, sizes):
    """Every movable door has two panels: each on the pivot of its own stone frame, or, in the arch
    of a tower, both as far apart as on a frame."""
    def places(shape):
        return {place for name, place in stands if name == shape}

    left, right, framed = map(places, ("door-left", "door-right", "great-door"))
    if not left and not right:
        return  # The earlier cities have a single rigid mesh for the frame and leaves.
    require(left == right and left in (framed, framed | ARCH_DOORS) and not framed & ARCH_DOORS,
            "the frames do not all have paired leaves")
    for place in sorted(framed):
        require_leaves_on_frame(place, stands, sizes)
    for place in sorted(left - framed):
        require_leaves_meet(place, stands, sizes)


def require_leaves_on_frame(place, stands, sizes):
    frame = "great-door", place
    (east, up, south), angle = stands[frame]
    scale, *_ = sizes[frame]
    side, rise, ahead = HINGE
    c, s = math.cos(angle), math.sin(angle)
    for shape, x in (("door-left", -side), ("door-right", side)):
        leaf = shape, place
        pivot, turn = stands[leaf]
        expected = (east + scale * (x * c + ahead * s), up + scale * rise,
                    south + scale * (ahead * c - x * s))
        require(math.dist(pivot, expected) < .002 and abs(turn - angle) < 1e-5
                and sizes[leaf] == sizes[frame], f"{shape}-{place}: hinge off its frame")


def require_leaves_meet(place, stands, sizes):
    """The two leaves of a door without a frame are of one size and turn, and meet in the middle."""
    left, right = ("door-left", place), ("door-right", place)
    ((east, up, south), angle), (pivot, turn) = stands[left], stands[right]
    scale, *_ = sizes[left]
    width = 2 * HINGE[0] * scale
    expected = east + width * math.cos(angle), up, south - width * math.sin(angle)
    require(math.dist(pivot, expected) < .002 and abs(turn - angle) < 1e-5
            and sizes[left] == sizes[right], f"door {place}: its two leaves do not meet")


def levelled_pieces(doc, kind):
    """Each piece by its kind and place, with the distances it has a level for, and the one stand
    of them all: their place and turn."""
    distances, stands, sizes = defaultdict(list), {}, {}
    for node in doc["nodes"]:
        label = f"{kind.noun} {node.get('name')}"
        found = kind.name.fullmatch(node.get("name", ""))
        require(found and (found["place"] is None) == (found["kind"] in kind.without_place),
                f"{label}: no name of a {kind.noun}")
        mesh = node.get("mesh")
        require(type(mesh) is int and 0 <= mesh < len(doc["meshes"])
                and doc["meshes"][mesh].get("name")
                == kind.meshes[found["kind"]] + found["distance"],
                f"{label}: does not place a mesh of its level")
        piece = found["kind"], found["place"] or ""
        stand = levelled_stand(node, found["kind"], kind, label)
        require(stands.setdefault(piece, stand) == stand,
                f"{label}: stands apart from the rest of its piece")
        require(sizes.setdefault(piece, node["scale"]) == node["scale"],
                f"{label}: size changes between levels")
        distances[piece].append(found["distance"])
    if "door-left" in kind.sizes:
        require_hinges(stands, sizes)
    return distances, stands


def level_shapes(doc, kind):
    """By piece and level, the box of the mesh that is placed, before its stand."""
    shapes = defaultdict(dict)
    for node in doc["nodes"]:
        found = kind.name.fullmatch(node["name"])
        boxes = primitive_boxes(doc, doc["meshes"][node["mesh"]])
        shapes[found["kind"], found["place"] or ""][found["distance"]] = placed_bounds(
            boxes, (0, 0, 0))
    return shapes


def require_one_shape(doc, kind):
    """The levels of a piece are one shape, where the mesh's name cannot tell it from another's."""
    for (shape, place), levels in level_shapes(doc, kind).items():
        for side, limits in kind.levels_apart.get(shape, {}).items():
            for axis, limit in enumerate(limits):
                reached = {level: box[side][axis] for level, box in levels.items()}
                require(max(reached.values()) - min(reached.values()) <= limit,
                        f"{kind.noun} {shape}-{place}: its levels are not one shape, "
                        f"{side} {'xyz'[axis]} {reached}, at most {limit} apart")


def require_own_places(stands, kind):
    """No two pieces of one kind stand at one place, so that a doubled one cannot hide a lost one.
    Pieces of two kinds may: a rail stands at the place of its bars."""
    for ((shape, one), (here, _)), ((other_shape, other), (there, _)) in itertools.combinations(
            stands.items(), 2):
        require(shape != other_shape or math.dist(here, there) > PIECES_APART_M,
                f"{kind.noun} {shape}-{other}: stands at the place of {one}")


def require_counts(found, kind, name):
    """As many pieces of each kind as the newest city has, or as the cities before had."""
    for shape in kind.counts:
        counts = kind.counts_of(shape)
        require(found[shape] in counts, f"{found[shape]} times {kind.noun} {shape}, "
                                        f"not {' or '.join(map(str, counts))}: {name}")
    require({shape: found[shape] for shape in kind.counts} in kind.city_counts(),
            f"{kind.noun}: numbers of two cities mixed: {name}")


def levelled_boxes(doc, name, kind):
    """The form of a part of pieces with levels: every piece whole, and every mesh placed."""
    tier = "detail" if "/detail/" in name else "distance"
    distances, stands = levelled_pieces(doc, kind)
    found = Counter(shape for shape, _ in distances)
    require_counts(found, kind.in_tier(tier), name)
    require_own_places(stands, kind)
    for (shape, place), held in distances.items():
        wanted = kind.levels_of(shape, tier)
        require(wanted, f"{kind.noun} {shape}-{place}: has no level in the {tier} tier")
        require(sorted(held) == sorted(wanted),
                f"{kind.noun} {shape}-{place}: not one level each for {', '.join(wanted)}")
    require_one_shape(doc, kind)
    require({node["mesh"] for node in doc["nodes"]} == set(range(len(doc["meshes"]))),
            f"a mesh that no node places {name}")
    return [box for node in doc["nodes"] for box in levelled_node_boxes(doc, node)]


def levelled_node_boxes(doc, node):
    """The box of each primitive that `node` places, in its size, its turn and at its place."""
    size, rotation = node.get("scale", (1, 1, 1)), node.get("rotation", UNTURNED)
    if rotation != UNTURNED:
        turn = turn_upright(rotation, node["name"])
        return upright_node_boxes(doc, node, node["translation"], turn, size)
    return [moved({side: [share * value for share, value in zip(size, box[side], strict=True)]
                   for side in ("min", "max")},
                  node["translation"])
            for box in primitive_boxes(doc, doc["meshes"][node["mesh"]])]


def levelled_places(raw, name, kind):
    """What the two tiers of such a part have alike: each piece that is drawn at more than one
    distance, where it stands, its turn and the shapes of the levels that both tiers have."""
    doc, _ = glb_chunks(raw, name)
    _, stands = levelled_pieces(doc, kind)
    shapes = level_shapes(doc, kind)
    return sorted((piece, stand, [shapes[piece].get(level)
                                  for level in kind.levels_of(piece[0], "distance")])
                  for piece, stand in stands.items() if piece[0] not in kind.near_only)


class NamedKind(NamedTuple):
    """What a part of named pieces stands. Both tiers hold the same: each node places one level of
    one piece, under the name `PIECE | LEVEL`, and a body is one mesh for every distance."""
    noun: str           # one piece
    piece: re.Pattern   # a piece's name
    families: tuple     # what the names of the level meshes begin with, as the game's families do
    count: int          # the pieces with levels
    bodies: int = 0     # the pieces with one mesh for every distance
    turned: bool = False  # whether a piece may be turned upright
    earlier_counts: tuple = ()  # the numbers of pieces with levels in the cities before


NAMED_KINDS = MappingProxyType({
    GARDEN_STAIR_PART: NamedKind(
        "piece of the garden stairs",
        re.compile(r"(?:roof|shelf|west) \| (?:(?:stone|post|bars|rail)-[0-9]+"
                   r"|Limestone, pier and coping)"),
        ("garden-stair",), 168, bodies=3),
    # A swing's seats, a roundabout's top and a seesaw's board are pieces of their own. R27 has six
    # benches more than the cities before it.
    PLACES_PART: NamedKind(
        "piece of the people's places", re.compile(r"[A-Za-z0-9-]+(?: \| [A-Za-z0-9 -]+)+"),
        ("place-furniture", "place-climbing", "place-gazebo"), 118, turned=True,
        earlier_counts=(112,)),
})
BODY = "body"


def named_stand(node, kind, label):
    """Where a piece's node stands and how far it is turned."""
    require(set(node) - {"rotation"} == {"name", "mesh", "translation"},
            f"{label}: its node does not hold just a name, a mesh and its stand")
    vector(node["translation"])
    rotation = node.get("rotation", UNTURNED)
    require(rotation == UNTURNED or kind.turned, f"{label}: turned")
    return tuple(node["translation"]), turn_upright(rotation, label)


def named_level(doc, node, kind, label):
    """The family and the level of the mesh that `node` places, and the piece it is a level of."""
    piece, _, level = node.get("name", "").rpartition(" | ")
    require(kind.piece.fullmatch(piece), f"{label}: no name of a {kind.noun}")
    mesh = node.get("mesh")
    require(type(mesh) is int and 0 <= mesh < len(doc["meshes"]), f"{label}: places no mesh")
    drawn = re.fullmatch(rf"({'|'.join(kind.families)})-({'|'.join((*DISTANCES, BODY))})-[0-9]+",
                         doc["meshes"][mesh].get("name", ""))
    require(drawn and level == (DISTANCES[0] if drawn[2] == BODY else drawn[2]),
            f"{label}: does not place a mesh of its level")
    return *drawn.groups(), piece


def named_pieces(doc, kind):
    """Each piece by its name, with its levels and the one family and stand of them all."""
    levels, stands = defaultdict(list), {}
    for node in doc["nodes"]:
        label = f"{kind.noun} {node.get('name')}"
        family, level, piece = named_level(doc, node, kind, label)
        stand = family, *named_stand(node, kind, label)
        require(stands.setdefault(piece, stand) == stand,
                f"{label}: stands apart from the rest of its piece")
        levels[piece].append(level)
    return levels, stands


def require_no_piece_twice(doc, kind):
    """No two nodes lay one mesh at one place and turn, so that a doubled piece cannot hide a
    lost one."""
    laid = Counter((node["mesh"], *named_stand(node, kind, node["name"])) for node in doc["nodes"])
    require(max(laid.values(), default=1) == 1, f"a {kind.noun} is laid twice")


def named_boxes(doc, name, kind):
    """The form of a part of named pieces: every piece whole, and every mesh placed."""
    levels, _ = named_pieces(doc, kind)
    require_no_piece_twice(doc, kind)
    bodies = [piece for piece, held in levels.items() if held == [BODY]]
    for piece, held in levels.items():
        require(held == [BODY] or sorted(held) == sorted(DISTANCES),
                f"{kind.noun} {piece}: not one level each for {', '.join(DISTANCES)}")
    whole, counts = len(levels) - len(bodies), (kind.count, *kind.earlier_counts)
    require(whole in counts and len(bodies) == kind.bodies,
            f"{whole} times {kind.noun} and {len(bodies)} bodies, "
            f"not {' or '.join(map(str, counts))} and {kind.bodies}: {name}")
    require({node["mesh"] for node in doc["nodes"]} == set(range(len(doc["meshes"]))),
            f"a mesh that no node places {name}")
    return [box for node in doc["nodes"] for box in levelled_node_boxes(doc, node)]


def named_places(raw, name, kind):
    """What the two tiers of such a part have alike: each piece, its levels and where it stands."""
    doc, _ = glb_chunks(raw, name)
    levels, stands = named_pieces(doc, kind)
    return sorted((piece, sorted(levels[piece]), stand) for piece, stand in stands.items())


# The soft seams of paving and rock are cut into cells of 60 real metres, named by their place. The
# far island's dark rock meets the paving elsewhere, so here alone the two tiers differ in cells.
SEAM_CELLS_IN_BOTH = frozenset(
    {f"{SEAM_PART} {east} {south}" for east in range(-3, 3) for south in range(-2, 2)}
    | {f"{SEAM_PART} 0 -3"}
    | {f"{SEAM_PART} basalt {cell}"
       for cell in ("-3 0", "-3 1", "-2 1", "0 1", "1 0", "1 1", "2 1")})
SEAM_CELLS = MappingProxyType({
    "detail": SEAM_CELLS_IN_BOTH | {f"{SEAM_PART} basalt -1 1", f"{SEAM_PART} basalt 2 0"},
    "distance": SEAM_CELLS_IN_BOTH | {f"{SEAM_PART} basalt 0 2"},
})


def require_seam_cells(doc, cells, name):
    """The model holds exactly `cells`, each once, with a mesh of its own and at the origin."""
    nodes = doc["nodes"]
    found = [node.get("name", "") for node in nodes]
    require(set(found) == cells, f"seam cells {name}: missing {sorted(cells - set(found))}, "
                                 f"too many {sorted(set(found) - cells)}")
    require(len(found) == len(cells), f"a seam cell stands twice {name}")
    for node in nodes:
        require(node.keys() == {"name", "mesh"},
                f"seam cell {node['name']} holds not just its mesh {name}")
    require(sorted(node["mesh"] for node in nodes) == list(range(len(doc["meshes"]))),
            f"a seam mesh is placed twice or never {name}")
    scenes = doc["scenes"]
    require(len(scenes) == 1 and sorted(scenes[0]["nodes"]) == list(range(len(nodes))),
            f"a seam cell is not in the scene once {name}")


def seam_places(raw, name):
    """What the two tiers of the seams have alike once each holds its own cells: the origin."""
    doc, _ = glb_chunks(raw, name)
    require_seam_cells(doc, SEAM_CELLS[name.split("/")[1]], name)
    return (0, 0, 0)


def index_count(doc, mesh):
    return sum(doc["accessors"][primitive["indices"]]["count"] for primitive in mesh["primitives"])


def mesh_indices(doc):
    """The indices of every mesh, each counted once."""
    return sum(index_count(doc, mesh) for mesh in doc["meshes"])


def placed_indices(doc):
    """The indices of the placed meshes, each as often as nodes place it."""
    return sum(index_count(doc, doc["meshes"][node["mesh"]])
               for node in doc["nodes"] if "mesh" in node)


def placed_bounds(boxes, translation):
    """The bounds of a part whose boxes stand at its `translation`."""
    return {side: [extreme(box[side][axis] for box in boxes) + offset
                   for axis, offset in enumerate(translation)]
            for side, extreme in (("min", min), ("max", max))}


def geometry(doc, entry, part_boxes=mesh_boxes, drawn_indices=mesh_indices):
    """A model against its registered entry. The default is the strict form, up to R7."""
    name = entry["file"]
    boxes = part_boxes(doc, name)
    require(drawn_indices(doc) == 3 * entry["triangles"] > 0, f"triangle count {name}")
    if "bounds" not in entry:
        return  # Separate water has no registered bounds.
    for side in ("min", "max"):
        vector(entry["bounds"][side])
        for box in boxes:
            vector(box[side])
    bounds = placed_bounds(boxes, entry["translation"])
    for side in ("min", "max"):
        for actual, expected in zip(bounds[side], entry["bounds"][side]):
            require(abs(actual - expected) <= 1e-5, f"{side} bounds {name}")
    require(all(lo <= hi for lo, hi in zip(entry["bounds"]["min"],
                                           entry["bounds"]["max"])), f"bounds {name}")


def material_bindings(doc):
    """The slot and image index of every texture a material binds."""
    textures = doc.get("textures", [])
    for material in doc.get("materials", []):
        for slots in (material, material.get("pbrMetallicRoughness", {}),
                      *material.get("extensions", {}).values()):
            for key, binding in slots.items():
                if key.endswith("Texture") and isinstance(binding, dict) and "index" in binding:
                    yield key, textures[binding["index"]]["source"]


def warn_unbound_images(doc, name):
    """Bevy loads every declared texture. Only material bindings keep its handle alive."""
    bound = {image for _, image in material_bindings(doc)}
    for index, image in enumerate(doc.get("images", [])):
        if "uri" in image and index not in bound:
            print(f"warning: {name} image {index} {image['uri']} has no material binding",
                  file=sys.stderr)


def glb(raw, entry, used, part_boxes, drawn_indices=mesh_indices):
    name = entry["file"]
    magic, version, total, length, kind = struct.unpack_from("<4sIII4s", raw)
    require((magic, version, total, kind) == (b"glTF", 2, len(raw), b"JSON")
            and length <= 8 * 1024**2 and length % 4 == 0, f"GLB header {name}")
    end = 20 + length
    doc = decode(raw[20:end])
    size, kind = struct.unpack_from("<I4s", raw, end)
    binary = memoryview(raw)[end + 8:]
    require(kind == b"BIN\0" and size == len(binary) and size % 4 == 0,
            f"GLB binary {name}")
    (buffer,) = doc["buffers"]
    require("uri" not in buffer and 0 <= size - buffer["byteLength"] <= 3,
            f"external or invalid buffer {name}")
    geometry(doc, entry, part_boxes, drawn_indices)
    images = dict(enumerate(doc.get("images", [])))
    for ref in entry["external"]:
        image = images.pop(ref["image"])
        uri = image["uri"]
        require(re.fullmatch(r"\.\./maps/" + MAP_NAME, uri)
                and uri == ref["uri"] and "bufferView" not in image
                and ref["map"] == "city/modules/" + uri[3:], f"image URI {name}")
        used.add(uri.removeprefix("../maps/"))
    for ref in entry["embedded"]:
        image = images.pop(ref["image"])
        view = doc["bufferViews"][image["bufferView"]]
        start = view.get("byteOffset", 0)
        stop = start + view["byteLength"]
        require("uri" not in image and image["mimeType"] == ref["mime"]
                and view["buffer"] == 0 and 0 <= start < stop <= buffer["byteLength"]
                and view["byteLength"] == ref["bytes"]
                and hashlib.sha256(binary[start:stop]).hexdigest() == ref["sha256"],
                f"embedded image {name}")
    require(not images, f"unregistered images {name}")
    warn_unbound_images(doc, name)


def is_opaque(doc, primitive):
    if "material" not in primitive:
        return True
    return doc["materials"][primitive["material"]].get("alphaMode", "OPAQUE") == "OPAQUE"


def level_width(corners):
    """The longer level side of a POSITION accessor's box, east-west or north-south, in metres."""
    return max(corners["max"][axis] - corners["min"][axis] for axis in (0, 2))


def material_name(doc, primitive):
    if "material" not in primitive:
        return "no material"
    return doc["materials"][primitive["material"]].get("name", f"material {primitive['material']}")


def require_cut_ground(doc, name):
    """No opaque surface is both heavy and wide. See-through ones stay whole: their order counts.
    Surfaces that share their corners count as one, because the game leaves out none of them while
    any corner of them all may be in view."""
    triangles, materials = Counter(), {}
    for mesh in doc["meshes"]:
        for primitive in filter(partial(is_opaque, doc), mesh["primitives"]):
            corners = primitive["attributes"]["POSITION"]
            triangles[corners] += doc["accessors"][primitive["indices"]]["count"] // 3
            materials.setdefault(corners, material_name(doc, primitive))
    uncut = [corners for corners, count in triangles.most_common()
             if count > GROUND_SURFACE_TRIANGLES
             and level_width(doc["accessors"][corners]) > GROUND_SURFACE_WIDTH_M]
    if uncut:
        heaviest = uncut[0]
        raise ValueError(
            f"uncut ground {name}: {len(uncut)} surfaces, those that share their corners counted "
            f"as one, hold over {GROUND_SURFACE_TRIANGLES} triangles and are wider than "
            f"{GROUND_SURFACE_WIDTH_M} m, the heaviest "
            f"{materials[heaviest]}, {triangles[heaviest]} triangles, "
            f"{level_width(doc['accessors'][heaviest]):.0f} m")


def has_a_level(mesh):
    """Whether the game has a level for a mesh of this name, which may end in a number."""
    return MESH_NUMBER.sub("", mesh) in LEVEL_MESHES


def require_known_levels(doc, name):
    """Every placed mesh named after a level or a family is one the game has a level for."""
    placed = (doc["meshes"][node["mesh"]].get("name", "") for node in doc["nodes"]
              if "mesh" in node)
    unknown = [mesh for mesh in placed if not has_a_level(mesh)
               and (LEVEL_WORD.search(mesh) or mesh.startswith(tuple(LEVEL_FAMILIES)))]
    require(not unknown, f"no levels in the game {name}: {len(unknown)} meshes would be drawn at "
                         f"every distance, the first {unknown[:1]}")


def require_no_needless_drawing(raw, name, part, tier):
    doc, _ = glb_chunks(raw, name)
    require_known_levels(doc, name)
    if tier == "detail" and part in GROUND_PARTS:
        require_cut_ground(doc, name)


def policy(assembly, register, review):
    collision = assembly["collision"]
    for doc in (assembly, register, review):
        require(doc["retired"] == RETIRED and doc["collision"] == collision,
                "retirement or collision policy mismatch")
    require(collision["auto_generate_from_render_mesh"] is False
            and collision["verified_in_engine"] is False
            and collision["exclude_collision_navigation_and_picking"] == EXCLUSIONS
            and collision["quays_excluded_material_indices"] == list(range(9, 17))
            and collision["quays_candidate_floor_material_indices"] == [8],
            "collision exclusions")
    require(assembly["units"] == review["units"] == UNITS
            and assembly["allow_lod_switch"] is False
            and review["status"] == "Offline review only"
            and all(review[k] is False for k in ("install", "activate_walkers",
                                                "allow_lod_switch")), "offline policy")


def parts(city, assembly, rows, used):
    ids = {row["id"] for row in rows}
    require(len(ids) == len(rows) == 191 and ids == set(assembly["detail"])
            == set(assembly["distance"]) and ids.isdisjoint([*RETIRED, "flow"])
            and {"rc-70-quays", "understory"} <= ids, "paired inventory")
    for row in rows:
        key = row["id"]
        require(re.fullmatch("[a-z0-9_-]+", key), "unsafe part id")
        vector(row["translation"])
        require(row["bounds"] == assembly["detail"][key]["bounds"], f"bounds {key}")
        for tier in TIERS:
            entry = assembly[tier][key]
            path = f"modules/{tier}/{key}.glb"
            expected = {k: entry[k] for k in ("sha256", "bytes", "triangles")}
            require(entry["file"] == "city/" + path
                    and row[tier] == dict(expected, file="../" + path)
                    and entry["translation"] == row["translation"]
                    and "bounds" in entry, f"tier mismatch {path}")
            if tier == "distance":
                require(entry["paired_detail_sha256"] == row["detail"]["sha256"],
                        f"pair mismatch {key}")
            glb(read(city / path, entry["sha256"], entry["bytes"]), entry, used, mesh_boxes)


def check(city, *, require_stair_access=False, require_west_stair_access=False):
    city = Path(city).absolute()
    require(".." not in city.parts and not any(p.is_symlink() for p in city.parents),
            "unsafe city path")
    files = inventory(city)
    assembly = decode(read(city.parent / ASSEMBLY, PINS[ASSEMBLY]))
    review = decode(read(city / REVIEW, PINS[REVIEW]))
    records = [review["register"], review["placement"], review["maps"],
               *review["navigation"], *review["water"]]
    names = [REGISTER, PLACEMENT, MAPS, TREE, GRID, CROSSING, FLOW, WATER, CHECKPOINTS]
    require([r["file"] for r in records] == names, "review inventory")
    digests = {record["file"]: record["sha256"] for record in records}
    data = {}
    for name, record in zip(names, records):
        digest = record["sha256"]
        require(digest == PINS.get(name, digest), f"pin mismatch {name}")
        raw = read(city / name, digest, record["bytes"])
        data[name] = decode(raw) if name.endswith(".json") else raw
    register = data[REGISTER]
    policy(assembly, register, review)
    for field, name in (("placement", PLACEMENT), ("maps", MAPS), ("water", WATER)):
        require(register[field + "_sha256"] == digests[name], f"register link {name}")
    navigation(data)
    separate_water(assembly, data, PINS[FLOW])
    render_files(city, files, digests, assembly, data)
    if require_stair_access or require_west_stair_access:
        return stair_access(data, require_west=require_west_stair_access)


METRE = 10_000  # Street coordinates are in tenths of a millimetre.


def street_id(value):
    require(type(value) is int and value >= 0, "invalid street ID")
    return value


def street(tree, key):
    row = tree["streets"].get(str(street_id(key)))
    require(isinstance(row, list) and len(row) == 4, f"orphan or invalid street {key}")
    parent, *xyz = row
    if parent is not None:
        street_id(parent)
    require(all(type(v) is int for v in xyz), f"invalid street coordinates {key}")
    return parent, xyz


def safe_step(a, b):
    dx, dz = abs(a[0] - b[0]), abs(a[2] - b[2])
    require((dx, dz) in ((METRE, 0), (0, METRE)), "expected cardinal metre step")
    require(abs(round(a[1] / 100) - round(b[1] / 100)) <= 36, "step exceeds 36 cm")


def approach(tree, key):
    root = street_id(tree["main_stair"])
    seen = set()
    while True:
        require(key not in seen, f"cycle at street {key}")
        seen.add(key)
        parent, xyz = street(tree, key)
        if parent is None:
            require(key == root, f"wrong root {key}")
            return
        require(key != root, "main_stair has a parent")
        _, target = street(tree, parent)
        safe_step(xyz, target)
        key = parent


def measured_stations(crossing, raw):
    grid = crossing["grid"]
    rows, columns = grid["rows"], grid["columns"]
    origin = grid["origin_east_south"]
    require(all(type(n) is int and n > 0 for n in (rows, columns))
            and isinstance(origin, list) and len(origin) == 2
            and all(type(n) in (int, float) and math.isfinite(n) for n in origin)
            and type(grid["step_m"]) in (int, float) and grid["step_m"] == 1
            and grid["missing"] == -32768, "invalid bank grid")
    stations = crossing["stations"]
    require(isinstance(stations, list) and len(stations) >= 2, "missing crossing stations")
    for station in stations:
        require(isinstance(station, list) and len(station) == 4
                and all(type(n) is int for n in station) and station[3] >= 0,
                "invalid station")

    # Dense samples describe the crossing, not the topology of the measured grid.
    def height_cm(index):
        return struct.unpack_from("<h", raw, 2 * index)[0]

    def endpoint_cell(xyz):
        east, height, south = xyz
        col = east / METRE - origin[0]
        row = south / METRE - origin[1]
        require(0 <= col < columns and 0 <= row < rows
                and col.is_integer() and row.is_integer(), "endpoint off grid")
        index = int(row) * columns + int(col)
        cell = height_cm(index)
        require(cell != grid["missing"] and cell == round(height / 100),
                "missing or mismatched measured endpoint cell")
        return index

    first, last = stations[0][:3], stations[-1][:3]
    start, goal = endpoint_cell(first), endpoint_cell(last)
    pending = [start]
    visited = bytearray(rows * columns)
    visited[start] = 1
    while pending:
        index = pending.pop()
        if index == goal:
            return first, last
        row, col = divmod(index, columns)
        height = height_cm(index)
        for r, c in ((row - 1, col), (row + 1, col), (row, col - 1), (row, col + 1)):
            if not (0 <= r < rows and 0 <= c < columns):
                continue
            neighbour = r * columns + c
            if visited[neighbour]:
                continue
            cell = height_cm(neighbour)
            if cell != grid["missing"] and abs(cell - height) <= 36:
                visited[neighbour] = 1
                pending.append(neighbour)
    raise ValueError("no measured cardinal path with steps <= 36 cm")


def stair_access(data, *, require_west=False):
    tree, crossing = data[TREE], data[CROSSING]
    require(tree["placement"] == PINS[PLACEMENT], "stale tree placement")
    joins = crossing["joins"]
    require(isinstance(joins, list) and len(joins) == 2, "expected two bank joins")
    endpoints = measured_stations(crossing, data[GRID])
    require(joins[0]["street"] != joins[1]["street"]
            and endpoints[0][::2] != endpoints[1][::2], "banks must be distinct")
    west = None
    if require_west:
        first_east, last_east = endpoints[0][0], endpoints[1][0]
        require(first_east != last_east, "ambiguous west bank: equal east coordinates")
        west = 0 if first_east < last_east else 1
    reports = []
    verified = True
    reached = False
    for index, (join, endpoint) in enumerate(zip(joins, endpoints)):
        label = f"bank {index} street {join['street']}"
        if index == west:
            label += " (west)"
        try:
            parent, xyz = street(tree, join["street"])
            existing = join["existing_xyz_01mm"]
            require(type(parent) is type(join["existing_parent"])
                    and parent == join["existing_parent"], "join parent mismatch")
            require(existing == xyz == endpoint and all(type(v) is int for v in existing),
                    "join coordinates or ordered endpoint mismatch")
        except (ValueError, KeyError) as error:
            verified = False
            reports.append(f"{label}: {error}")
            continue
        try:
            approach(tree, join["street"])
        except (ValueError, KeyError) as error:
            reports.append(f"{label}: {error}")
        else:
            if not require_west or index == west:
                reached = True
            reports.append(f"{label}: reaches main_stair")
    report = "; ".join(reports)
    require(verified and reached, report)
    return report


def navigation(data):
    crossing = data[CROSSING]
    grid = crossing["grid"]
    require(crossing["placement_sha256"] == PINS[PLACEMENT]
            and crossing["street_tree"] == PINS[TREE]
            and grid["file"] == "bank-cells.i16le" and grid["sha256"] == PINS[GRID]
            and len(data[GRID]) == grid["rows"] * grid["columns"] * 2, "navigation links")


def separate_water(assembly, data, flow_pin):
    water = data[WATER]
    flow = water["asset"]
    require(assembly["water"] == dict(flow, file="city/" + FLOW)
            and flow["file"] == "flow.glb" and flow["sha256"] == flow_pin
            and flow["bytes"] == len(data[FLOW]) and flow["translation"] == [0, 0, 0]
            and not flow["external"] and not flow["embedded"] and water["instances"] == 1
            and all(water[k] is False for k in ("collision", "navigation", "picking",
                                               "runtime_shader_verified")), "water policy")
    glb(data[FLOW], flow, set(), mesh_boxes)  # No bounds would notice a moved node.


def check_manifest(city, payloads):
    raw = read(city / SUMS, PINS[SUMS])
    # Reconstruct canonical lines from independently verified payload hashes.
    # Never open a path from the manifest. Equal counts also rule out duplicates.
    expected = {f"{digest}  {name}\n".encode("ascii") for name, digest in payloads.items()}
    require(raw.count(b"\n") == len(expected) == CITY_FILES - 1
            and set(raw.splitlines(keepends=True)) == expected,
            "SHA256SUMS payload mismatch")


def render_files(city, files, digests, assembly, data):
    maps = data[MAPS]
    rows = data[REGISTER]["parts"]
    require(rows == data[PLACEMENT]["parts"], "placement rows")
    require(len(maps) == 37, "map count")
    payloads = {REVIEW: PINS[REVIEW], **digests}
    for key, entry in maps.items():
        require(re.fullmatch(MAP_NAME, key)
                and entry["file"] == "maps/" + key, "unsafe map")
        path = "modules/maps/" + key
        read(city / path, entry["sha256"], entry["bytes"])
        payloads[path] = entry["sha256"]
    for row in rows:
        for tier in TIERS:
            payloads[f"modules/{tier}/{row['id']}.glb"] = row[tier]["sha256"]
    require(files == {*payloads, SUMS}, "city inventory mismatch")
    used = set()
    parts(city, assembly, rows, used)
    require(used == set(maps), "map URI closure")
    check_manifest(city, payloads)


def glb_chunks(raw, name):
    magic, version, total, length, kind = struct.unpack_from("<4sIII4s", raw)
    require((magic, version, total, kind) == (b"glTF", 2, len(raw), b"JSON"), f"GLB header {name}")
    size, kind = struct.unpack_from("<I4s", raw, 20 + length)
    require(kind == b"BIN\0", f"GLB binary {name}")
    return decode(raw[20:20 + length]), memoryview(raw)[28 + length:28 + length + size]


def png_bytes(data, name):
    """A PNG by its bytes: the signature, then the IHDR chunk Bevy's PNG decoder starts from."""
    require(len(data) >= 33 and bytes(data[:8]) == PNG_SIGNATURE and bytes(data[12:16]) == b"IHDR",
            f"not a PNG {name}")


def embedded_bytes(doc, binary, image):
    view = doc["bufferViews"][image["bufferView"]]
    start = view.get("byteOffset", 0)
    return binary[start:start + view["byteLength"]]


def read_positions(doc, binary, accessor, name):
    """The coordinates of a POSITION accessor, one after the other as they stand in the file."""
    view = doc["bufferViews"][accessor["bufferView"]]
    offset = accessor.get("byteOffset", 0)
    count = accessor["count"]
    require(accessor.get("componentType") == 5126 and accessor.get("type") == "VEC3"
            and "sparse" not in accessor and view.get("byteStride", 12) == 12
            and view["buffer"] == 0 and type(count) is int and count > 0 and offset >= 0
            and offset + 12 * count <= view["byteLength"], f"POSITION layout {name}")
    start = view.get("byteOffset", 0) + offset
    require(start + 12 * count <= len(binary), f"POSITION layout {name}")
    values = array("f")
    values.frombytes(binary[start:start + 12 * count])
    if sys.byteorder == "big":
        values.byteswap()
    require(all(map(math.isfinite, values)), f"nonfinite POSITION {name}")
    return values


def decoded_positions(doc, binary, name):
    """Every POSITION accessor's min and max are the extremes of the vertices it reads."""
    for mesh in doc["meshes"]:
        for primitive in mesh["primitives"]:
            accessor = doc["accessors"][primitive["attributes"]["POSITION"]]
            values = read_positions(doc, binary, accessor, name)
            for axis in range(3):
                column = values[axis::3]
                require(abs(min(column) - accessor["min"][axis]) <= 1e-5
                        and abs(max(column) - accessor["max"][axis]) <= 1e-5,
                        f"POSITION extrema {name}")


class Ktx2Header(NamedTuple):
    vk_format: int
    type_size: int
    width: int
    height: int
    depth: int
    layers: int
    faces: int
    levels: int
    scheme: int


def ktx2_header(data, name):
    require(len(data) >= KTX2_LEVEL_INDEX and bytes(data[:12]) == KTX2_SIGNATURE,
            f"not a KTX2 {name}")
    return Ktx2Header(*struct.unpack_from("<9I", data, 12))


def block_sizes(header, block_bytes):
    """The exact size of each mip level in 4 x 4 blocks of `block_bytes`, blocks rounded up, each
    side at least one texel."""
    sizes = []
    for level in range(header.levels):
        across, down = ((max(1, side >> level) + 3) // 4
                        for side in (header.width, header.height))
        sizes.append(block_bytes * across * down)
    return sizes


def texel_sizes(header, texel_bytes):
    """The exact size of each mip level of an image of single texels, 2D (depth 0) or 3D."""
    return [texel_bytes * math.prod(max(1, side >> level)
                                    for side in (header.width, header.height, header.depth))
            for level in range(header.levels)]


def check_levels(data, sizes, name):
    """Every level lies in its own bytes of the file and declares its size of `sizes`. Returns
    how many bytes each takes there."""
    first_byte = KTX2_LEVEL_INDEX + KTX2_LEVEL.size * len(sizes)
    require(first_byte <= len(data), f"truncated level index {name}")
    index = KTX2_LEVEL.iter_unpack(data[KTX2_LEVEL_INDEX:first_byte])
    ranges = []
    for size, (offset, length, uncompressed) in zip(sizes, index, strict=True):
        require(first_byte <= offset and 0 < length <= len(data) - offset, f"level range {name}")
        require(uncompressed == size, f"level size {name}")
        ranges.append((offset, offset + length))
    lengths = [end - start for start, end in ranges]
    ranges.sort()
    require(all(end <= start for (_, end), (start, _) in zip(ranges, ranges[1:])),
            f"overlapping levels {name}")
    return lengths


def one_2d_header(data, name):
    header = ktx2_header(data, name)
    require(header.width > 0 and header.height > 0 and header.depth == 0 and header.layers <= 1
            and header.faces == 1, f"not one 2D image {name}")
    return header


def require_zstd_mip_chain(header, name):
    require(header.levels == max(header.width, header.height).bit_length(),
            f"incomplete mip chain {name}")
    require(header.scheme == KTX2_ZSTD, f"not zstd supercompressed {name}")


def block_compressed_header(data, name):
    """The header of one 2D KTX2 image in whole blocks with every mip level, zstd
    supercompressed."""
    header = one_2d_header(data, name)
    # wgpu refuses a block-compressed texture of any other size, and the game quits.
    require(header.width % 4 == 0 and header.height % 4 == 0,
            f"size not a multiple of 4 {name}")
    require_zstd_mip_chain(header, name)
    return header


def ktx2_format(data, name):
    """The format of one BC7 or BC5 image, by its header and level index. Nothing is
    decompressed."""
    header = block_compressed_header(data, name)
    require(header.vk_format in ROLE_FORMATS.values(), f"not BC7 or BC5 {name}")
    check_levels(data, block_sizes(header, 16), name)
    return header.vk_format


def relief_format(data, name):
    """A relief map: BC4, as wide and high as the shader reads it."""
    header = block_compressed_header(data, name)
    require(header.vk_format == BC4_UNORM, f"not BC4 {name}")
    require((header.width, header.height) == (RELIEF_SIDE, RELIEF_SIDE),
            f"not {RELIEF_SIDE} x {RELIEF_SIDE} {name}")
    check_levels(data, block_sizes(header, 8), name)
    return header.vk_format


def grain_format(grain_map, data, name):
    """A grain map: RGBA8, as wide and high as its kind is, with every mip level."""
    header = one_2d_header(data, name)
    require(header.vk_format == R8G8B8A8_UNORM, f"not VkFormat {R8G8B8A8_UNORM} {name}")
    require((header.width, header.height) == (grain_map.side, grain_map.side),
            f"not {grain_map.side} x {grain_map.side} {name}")
    require_zstd_mip_chain(header, name)
    check_levels(data, texel_sizes(header, 4), name)
    return header.vk_format


def require_volume_map(data, name, layout):
    """One of the waterfall's maps: a 3D KTX2 image stored as it is, in the format and with the
    mip levels of its `layout`."""
    header = ktx2_header(data, name)
    require(header.vk_format == layout.vk_format, f"not VkFormat {layout.vk_format} {name}")
    # Bevy makes a 2D texture of a depth of 1, and the waterfall's shader reads a 3D one.
    require(header.width > 0 and header.height > 0 and header.depth > 1 and header.layers == 0
            and header.faces == 1, f"not one 3D image {name}")
    require(header.levels == layout.levels, f"not {layout.levels} mip levels {name}")
    require(header.levels <= max(header.width, header.height, header.depth).bit_length(),
            f"too small for {header.levels} mip levels {name}")
    require(header.scheme == KTX2_STORED, f"supercompressed {name}")
    sizes = texel_sizes(header, layout.texel_bytes)
    require(check_levels(data, sizes, name) == sizes, f"stored level size {name}")


def ktx2_map(raw, name):
    require(name.endswith(".ktx2"), f"non-KTX2 map {name}")
    return ktx2_format(raw, name)


def needed_role(slots, name):
    """The one role an image's material slots ask of it, or None where nothing binds it."""
    require(slots <= SLOT_ROLES.keys(), f"unknown texture slot {name}")
    roles = {SLOT_ROLES[slot] for slot in slots}
    require(len(roles) <= 1, f"conflicting roles {name}")
    return next(iter(roles), None)


def colour_space_audit(raw, name, maps):
    """maps.json declares every shared map a material binds in the colour space of that slot.
    The game reads the map as declared, so a wrong one would show wrong colours with no error."""
    doc, _ = glb_chunks(raw, name)
    images = doc.get("images", [])
    for slot, index in material_bindings(doc):
        key = images[index].get("uri", "").removeprefix("../maps/")
        if key not in maps:
            continue  # An embedded image, or a URI the map closure refuses.
        space = "sRGB" if needed_role({slot}, name) == "colour" else "linear"
        require(set(maps[key].get("bindings", {}).values()) == {space},
                f"colour space of {key}: {slot} of {name} needs {space}")


def compressed_format(doc, binary, image, map_formats, name):
    """The format of an external map (already audited) or of an embedded `image/ktx2`."""
    if "uri" in image:
        key = image["uri"].removeprefix("../maps/")
        require(image["uri"] == "../maps/" + key and key in map_formats
                and image.get("mimeType", "image/ktx2") == "image/ktx2", f"non-KTX2 image {name}")
        return map_formats[key]
    require(image.get("mimeType") == "image/ktx2", f"non-KTX2 image {name}")
    return ktx2_format(embedded_bytes(doc, binary, image), name)


def ktx2_images(doc, binary, name, map_formats):
    """Every image is a KTX2 in the format of its role. Only the steam plume models may embed
    a PNG, and only as colour."""
    slots = defaultdict(set)
    for slot, index in material_bindings(doc):
        slots[index].add(slot)
    for index, image in enumerate(doc.get("images", [])):
        label = f"{name} image {index}"
        role = needed_role(slots[index], label)
        if name in STEAM_MODELS and "uri" not in image and image.get("mimeType") == "image/png":
            require(role == "colour", f"PNG outside a colour slot {label}")
            png_bytes(embedded_bytes(doc, binary, image), label)
            continue
        vk_format = compressed_format(doc, binary, image, map_formats, label)
        require(role is None or vk_format == ROLE_FORMATS[role],
                f"wrong format for {role} {label}")


def ktx2_model(raw, name, map_formats):
    doc, binary = glb_chunks(raw, name)
    ktx2_images(doc, binary, name, map_formats)
    decoded_positions(doc, binary, name)


def r8_model(raw, name, map_formats):
    """ktx2_model, and every node stands once in the scene the game shows, itself or below another:
    the default scene, or the first where none is named."""
    ktx2_model(raw, name, map_formats)
    doc, _ = glb_chunks(raw, name)
    shown = [*scene_nodes(doc), *child_nodes(doc)]
    require(sorted(shown) == list(range(len(doc["nodes"]))),
            f"default scene does not hold each node once {name}")


def turned_places(raw, name):
    """Each node of a part of turned nodes by its name and its matrix."""
    doc, _ = glb_chunks(raw, name)
    return sorted((node["name"], node.get("matrix", [])) for node in doc["nodes"])


def node_places(raw, name):
    """Each node of a model by its name, without its tier's mark, and its translation. What stands in
    the Weigh House's rooms counts to the node it was taken from: only the near model is parted so.
    What stands inside a lantern tower is left out: only its near model shows it."""
    doc, _ = glb_chunks(raw, name)
    inside = INSIDE_A_POND_TOWER.get(name, NOTHING)
    places = Counter((TIER_MARK.sub("", node.get("name", "")), tuple(node.get("translation", (0, 0, 0))))
                     for node in doc["nodes"] if not inside.fullmatch(node.get("name", "")))
    groups = [(node, place) for node, place in places
              if any(node.endswith(group) and (node.removesuffix(group), place) in places
                     for group in GROUPS_IN_THE_ROOMS)]
    return sorted((places - Counter(groups)).elements())


def table_roofs(raw):
    """The deck's height and each roof row of table_city.ron."""
    text = raw.decode()
    deck = re.search(r"\bdeck: \(.*?top_alt_m: (-?\d+(?:\.\d+)?)", text)
    section = re.search(r"\n    roofs: \[\n(.*?)\n    \],", text, re.DOTALL)
    require(deck and section, "table without deck or roofs")
    root = float(deck[1])
    found = [ROOF.fullmatch(line.strip()) for line in section[1].splitlines() if line.strip()]
    require(all(found), "unparsed table roof")
    return root, found


def roofs_on_placement(raw, rows, excluded):
    """Each roof of table_city.ron that names a part stands on that part's placement bounds.
    A roof may not stand over a part the register excludes from picking."""
    root, found = table_roofs(raw)
    parts = {row["id"]: row["bounds"] for row in rows}
    names = [match[7] for match in found]
    for match in found:
        name = match[7]
        if name in MEASURED_ROOFS:
            continue
        require(name in parts, f"table roof names no part {name}")
        require(name not in excluded, f"table roof over excluded part {name}")
        footprint = [int(value) for value in match.groups()[:4]]
        heights = (float(match[5]) - root, float(match[6]) - root)
        on_part = roof_on_part if names.count(name) == 1 else tile_on_part
        require(on_part(footprint, heights, parts[name]),
                f"table roof {name} is not on its placement bounds")


def roof_on_part(footprint, heights, bounds):
    """A whole-part roof: its footprint in half-metres the bounds rounded outward, its foot and
    top the bounds' heights above the deck to the centimetre."""
    low = [math.floor(2 * bounds["min"][0]), math.floor(2 * bounds["min"][2])]
    high = [math.ceil(2 * bounds["max"][0]), math.ceil(2 * bounds["max"][2])]
    foot, top = heights
    return (footprint == low + high and abs(foot - bounds["min"][1]) <= ROOF_HEIGHT_M
            and abs(top - bounds["max"][1]) <= ROOF_HEIGHT_M)


def tile_on_part(footprint, heights, bounds):
    """One tile of a part tiled on the 10 m grid: it overlaps the bounds across, spans at most
    one grid cell (its edge may pass the bounds within that cell), stands on the part's foot
    and stays under its top."""
    west, north, east, south = footprint
    foot, top = heights
    return (0 < east - west <= TILE_HALF_METRES and 0 < south - north <= TILE_HALF_METRES
            and west < 2 * bounds["max"][0] and east > 2 * bounds["min"][0]
            and north < 2 * bounds["max"][2] and south > 2 * bounds["min"][2]
            and abs(foot - bounds["min"][1]) <= ROOF_HEIGHT_M
            and top <= bounds["max"][1] + ROOF_HEIGHT_M)


def house_roofs(paths, version):
    """The boxes of the barrel roofs of each house that has any. The roofs part has passed its
    own checks by now."""
    if version.roof_part is None:
        return {}
    key = f"modules/detail/{version.roof_part}.glb"
    doc, _ = glb_chunks(load(paths[key]), key)
    roofs = defaultdict(list)
    for index in scene_nodes(doc):
        house = ROOF_NAME.fullmatch(doc["nodes"][index]["name"])["house"]
        roofs[house] += stood_boxes(doc, index)
    return roofs


def house_domes(paths, version, houses):
    """The boxes of the domes of each of `houses` that has any, as house_roofs gives the roofs'."""
    domes = defaultdict(list)
    for part in version.dome_parts:
        kind, key = DOME_KINDS[part], f"modules/detail/{part}.glb"
        doc, _ = glb_chunks(load(paths[key]), key)
        for index in scene_nodes(doc):
            node = doc["nodes"][index]
            if "children" in node and kind.names_house(node["name"]):
                house = house_of_dome(node["name"], houses, kind)
                domes[house] += stood_boxes(doc, index)
    return domes


def roofs_and_domes(paths, rows, version):
    """The boxes of what stands on each house of `rows` that has a barrel roof or a dome."""
    houses = {row["id"] for row in rows} - version.added_parts
    roofs, domes = house_roofs(paths, version), house_domes(paths, version, houses)
    return {house: [*roofs.get(house, ()), *domes.get(house, ())]
            for house in roofs.keys() | domes.keys()}


def roofed_rows(rows, roofs):
    """The rows the table's roofs are judged against: a house with barrel roofs or domes reaches as
    far as the house and those together. Every other row is as registered."""
    return [dict(row, bounds=placed_bounds([row["bounds"], *roofs[row["id"]]], (0, 0, 0)))
            if row["id"] in roofs else row for row in rows]


def tower_bounds(doc, binary, row):
    """The box of the tower in a pond's part: across and at its top that of the points higher than
    TOWER_ABOVE_M above the deck; its foot is the part's, as every roof's is."""
    name, stand = row["id"], row["translation"]
    high = []
    for node in doc["nodes"]:
        east, up, south = (sum(pair) for pair in
                           zip(stand, node.get("translation", (0, 0, 0)), strict=True))
        for accessor in primitive_boxes(doc, doc["meshes"][node["mesh"]]):
            values = read_positions(doc, binary, accessor, name)
            high += [(x + east, y + up, z + south)
                     for x, y, z in zip(values[::3], values[1::3], values[2::3], strict=True)
                     if y + up > TOWER_ABOVE_M]
    require(high, f"no tower above {TOWER_ABOVE_M} m: {name}")
    low, top = ([extreme(axis) for axis in zip(*high)] for extreme in (min, max))
    return {"min": [low[0], row["bounds"]["min"][1], low[2]], "max": top}


def towered_rows(rows, paths, version):
    """The rows with each pond's part as small as its tower, in the form with roofs."""
    if version.roof_part is None:
        return rows
    found = []
    for row in rows:
        if row["id"] in POND_TOWERS:
            key = f"modules/detail/{row['id']}.glb"
            row = dict(row, bounds=tower_bounds(*glb_chunks(load(paths[key]), key), row))
        found.append(row)
    return found


def require_judged_roofs(raw, houses):
    """Each of `houses` has a roof row that is judged on its bounds, so that a barrel roof or a dome
    cannot go to a house that no row is compared with."""
    _, found = table_roofs(raw)
    judged = {match[7] for match in found} - MEASURED_ROOFS
    unjudged = sorted(set(houses) - judged)
    require(not unjudged, f"a barrel roof or a dome and no judged table roof: "
            f"{', '.join(unjudged)}")


def excluded_parts(exclusions):
    return {entry.removeprefix("detail/") for entry in exclusions if entry.startswith("detail/")}


def require_same_names(found, expected):
    faults = [*(f"missing {name}" for name in sorted(expected - found)),
              *(f"unexpected {name}" for name in sorted(found - expected))]
    require(not faults, ", ".join(faults))


def require_fall_files(city, expected):
    """water/fall holds the files `expected` names from the city's root, and nothing else."""
    folder = city / FALL_FOLDER
    found = ({f"{FALL_FOLDER}/{item.name}" for item in folder.iterdir()}
             if folder.is_dir() else set())
    require_same_names(found, expected)


def size_limit(name, version):
    """The size limit of the file `name` where its kind alone does not give it, else None."""
    if name in version.fall_maps:
        return FALL_MAP_LIMIT
    if name == NEAR_STEPS and STEP_PART in version.levelled_parts:
        return STEPS_LIMIT
    return ISLAND_LIMIT if name == ISLAND and version.roof_part else None


def rc_files(city, version=None):
    version = version or original()
    city = Path(city).absolute()
    require(city.resolve(strict=True) == city, "unsafe city path")
    dirs = {"modules", "modules/maps", "modules/detail", "modules/distance",
            "threshold", "water", "release-2c4e6706"}
    if version.fall_maps:
        require_fall_files(city, set(version.fall_maps))
        dirs.add(FALL_FOLDER)
    files = {}
    for folder in ["", *sorted(dirs)]:
        path = city / folder
        require(not path.is_symlink() and path.is_dir(), f"unsafe directory {path}")
        for item in path.iterdir():
            key = item.relative_to(city).as_posix()
            require(not item.is_symlink(), f"symlink {key}")
            if key not in dirs:
                require(item.is_file() and len(files) < version.walk_limit, f"unexpected {key}")
                files[key] = item
    return files


def rc_model(raw, row, tier, used, part_boxes, drawn_indices=mesh_indices):
    # Both the GLB and placement are byte-pinned. Derive image references
    # directly from the GLB rather than trusting an older assembly.
    length, = struct.unpack_from("<I", raw, 12)
    doc = decode(raw[20:20+length])
    binary = memoryview(raw)[28+length:]
    entry = dict(row[tier], translation=row["translation"], external=[], embedded=[])
    for index, image in enumerate(doc.get("images", [])):
        if "uri" in image:
            uri = image["uri"]
            entry["external"].append(dict(image=index, uri=uri, map="city/modules/" + uri[3:]))
        else:
            view = doc["bufferViews"][image["bufferView"]]
            start = view.get("byteOffset", 0)
            data = binary[start:start+view["byteLength"]]
            entry["embedded"].append(dict(image=index, mime=image["mimeType"], bytes=len(data),
                                          sha256=hashlib.sha256(data).hexdigest()))
    bounds = placed_bounds(part_boxes(doc, entry["file"]), row["translation"])
    entry["bounds"] = row["bounds"] if tier == "detail" else bounds
    glb(raw, entry, used, part_boxes, drawn_indices)
    return bounds


def bounds_digest(bounds):
    return hashlib.sha256(json.dumps(bounds, sort_keys=True).encode()).hexdigest()


def relief_map_name(family):
    return f"{family}-relief.ktx2"


def require_relief_maps(families, maps):
    """maps.json lists the relief map of each of `families`, bound as a linear relief and nothing
    else."""
    for family in families:
        name = relief_map_name(family)
        require(name in maps, f"missing relief map {name}")
        require(maps[name].get("bindings") == RELIEF_BINDINGS, f"binding of relief map {name}")


def require_grain_pair(pair, maps):
    """maps.json lists both maps of a grain or neither, each bound as the linear map it is."""
    listed = [name for name in pair if name in maps]
    if not listed:
        return
    for name, grain_map in pair.items():
        require(name in maps, f"half a grain: {listed[0]} without {name}")
        require(maps[name].get("bindings") == {grain_map.binding: "linear"},
                f"binding of grain map {name}")


def require_grain_maps(maps):
    """Each grain is whole or absent, and the floor's does not stand without the building's."""
    for pair in (BUILDING_GRAIN, FLOOR_GRAIN):
        require_grain_pair(pair, maps)
    require(BUILDING_GRAIN.keys() <= maps.keys() or not FLOOR_GRAIN.keys() & maps.keys(),
            "floor grain without the building grain")


def base_colour_maps(raw, name):
    """The shared maps that a model's materials bind as base colour."""
    doc, _ = glb_chunks(raw, name)
    images = doc.get("images", [])
    return {images[index].get("uri", "").removeprefix("../maps/")
            for slot, index in material_bindings(doc) if slot == "baseColorTexture"}


def require_colour_maps_shown(families, base_colours, tier):
    """A relief only deepens the joints of a stone that shows its family's colour map as its base
    colour: the game finds the stone by it."""
    for family in families:
        colour = f"{family}-colour.ktx2"
        require(colour in base_colours,
                f"{relief_map_name(family)} without {colour} in the {tier} tier: no material "
                "binds it as base colour")


def require_colour_factors(raw, name):
    """glTF allows a base colour factor of four numbers from 0 to 1 and nothing else."""
    doc, _ = glb_chunks(raw, name)
    for index, material in enumerate(doc.get("materials", [])):
        factor = material.get("pbrMetallicRoughness", {}).get("baseColorFactor", [1, 1, 1, 1])
        whose = f"{name} material {material.get('name', index)}"
        require(isinstance(factor, list) and len(factor) == 4
                and all(type(value) in (int, float) for value in factor),
                f"baseColorFactor is not four numbers: {whose}")
        require(all(0 <= value <= 1 for value in factor),
                f"baseColorFactor outside 0 to 1: {whose}")


def require_listed_files(paths, version, maps, part_ids):
    """Every file that the version, maps.json and the placement list is there, and no other."""
    listed = {*version.pins, RC_REGISTER, RC_README,
              *(f"modules/maps/{name}" for name in maps),
              *(f"modules/{tier}/{part}.glb" for tier in TIERS for part in part_ids)}
    # check_rc09 asks for these two itself, and a candidate stage has no table yet.
    require_same_names(paths.keys() - {TABLE, SUMS}, listed)


def require_roof_row(row):
    """The matrices of roofs and domes stand them in the world, so their part moves them no
    further, and one file serves both tiers."""
    require(row["translation"] == [0, 0, 0], f"{row['id']}: its translation is not 0")
    require(row["detail"]["sha256"] == row["distance"]["sha256"],
            f"{row['id']}: the tiers do not hold the same bytes")


def rc_payloads(paths, version=None):
    version = version or original()
    data = {key: read(paths[key], pin, limit=size_limit(key, version))
            for key, pin in version.pins.items()}
    for name, layout in version.fall_maps.items():
        require_volume_map(data[name], name, layout)
    rows = decode(data[PLACEMENT])["parts"]
    ids = {row["id"]: row for row in rows}
    retired = {*RETIRED, "east-threshold", "rc-06-east-plaza-wall-and-steps",
               "rc-11-west-plaza-wall", "rc-21-inner-terrace-edge",
               "rc-27-weigh-house-steps", "rc-64-inner-terrace-fragment", "south-stairs"}
    require(len(ids) == len(rows) == version.part_count
            and ids.keys().isdisjoint(retired | {"flow", "water"})
            and ids.keys() >= version.added_parts,
            "RC-09 paired inventory")
    for part in (*filter(None, (version.roof_part,)), *sorted(version.dome_parts)):
        require_roof_row(ids[part])
    for name, pin in version.canal.items():
        require(ids[name]["detail"]["sha256"] == pin, f"wrong {name}")
    pins = dict(version.pins)
    maps = decode(data[MAPS])
    require(len(maps) == version.map_count, "map count")
    require_relief_maps(version.relief_families, maps)
    if version.is_r8e:
        require_grain_maps(maps)
        require_listed_files(paths, version, maps, ids)
    reliefs = {relief_map_name(family) for family in version.relief_families}
    # No model names these: the game loads them by their names.
    own_audits = (dict.fromkeys(reliefs, relief_format)
                  | {name: partial(grain_format, grain_map)
                     for name, grain_map in version.grain_maps.items()})
    map_formats = {}
    for name, spec in maps.items():
        key = "modules/maps/" + name
        require(re.fullmatch(MAP_NAME, name) and spec["file"] == "maps/" + name,
                "unsafe map")
        audit = own_audits.get(name, version.map_audit)
        map_formats[name] = audit(
            read(paths[key], spec["sha256"], spec["bytes"], limit=version.map_limit), key)
        pins[key] = spec["sha256"]
    places = {}  # Per part, as its detail model has them.
    for tier in TIERS:
        used, bounds, base_colours = set(), {}, set()
        for name, row in ids.items():
            key = f"modules/{tier}/{name}.glb"
            spec = row[tier]
            vector(row["translation"])
            require(re.fullmatch("[a-z0-9_-]+", name) and spec["file"] == "../" + key,
                    f"unsafe tier path {name}")
            raw = read(paths[key], spec["sha256"], spec["bytes"],
                       limit=size_limit(key, version))
            rules = version.rules_of(name, ids.keys())
            rules.model_audit(raw, key, map_formats)
            colour_space_audit(raw, key, maps)
            if version.is_r8e:
                require_colour_factors(raw, key)
            bounds[name] = rc_model(raw, row, tier, used, rules.boxes, rules.indices)
            if version.is_judged_by_what_it_draws:
                require_no_needless_drawing(raw, key, name, tier)
            base_colours |= base_colour_maps(raw, key)
            require(used.isdisjoint(reliefs), f"relief map named by {key}")
            require(used.isdisjoint(version.grain_maps), f"grain map named by {key}")
            found = rules.places(raw, key)
            require(places.setdefault(name, found) == found,
                    f"nodes differ between the tiers {name}")
            pins[key] = spec["sha256"]
        require_colour_maps_shown(version.relief_families, base_colours, tier)
        require(used == maps.keys() - own_audits.keys(), f"wrong {tier} maps")
        if tier == "distance":
            require(bounds_digest(bounds) == version.distance_bounds, "distance bounds")
    if version.window_part:
        require_round_wall_windows(places.get(ROUND_WALL_HOUSE, ()), places[version.window_part])
    for part in version.dome_parts:
        no_window_twice(places[version.window_part], places[part])
    water = decode(data[WATER])
    require(set(water["sheets"]) == {"RC22 | West", "RC22 | East"}
            and water["asset"]["triangles"] == 134984, "flow sheets")
    separate_water({"water": dict(water["asset"], file="city/" + FLOW)},
                   {WATER: water, FLOW: data[FLOW]}, version.pins[FLOW])
    version.model_audit(data[FLOW], FLOW, map_formats)
    if version.is_r8e:
        require_colour_factors(data[FLOW], FLOW)
    return rows, pins


def checksum_bytes(pins):
    return "".join(f"{pins[key]}  {key}\n" for key in sorted(pins)).encode("ascii")


def listed_name(line):
    return line.decode(errors="replace").rstrip("\n").partition("  ")[2]


def require_name_order(path, expected):
    """Names the fault where SHA256SUMS holds the right lines and only their order is wrong."""
    found, wanted = load(path).splitlines(keepends=True), expected.splitlines(keepends=True)
    if found == wanted or sorted(found) != sorted(wanted):
        return
    number, there, here = next((number, there, here) for number, (there, here)
                               in enumerate(zip(found, wanted), 1) if there != here)
    raise ValueError(f"SHA256SUMS lines are right but not in plain name order {path}: line "
                     f"{number} lists {listed_name(there)} where {listed_name(here)} belongs")


def rc_register(raw, rows, version=None):
    version = version or original()
    register = decode(raw)
    require(set(register) == {"parts", "placement_sha256", "maps_sha256", "water_sha256",
                              "retired", "collision"} and register["retired"] == RETIRED
            and register["parts"] == rows
            and register["placement_sha256"] == version.pins[PLACEMENT]
            and register["maps_sha256"] == version.pins[MAPS]
            and register["water_sha256"] == version.pins[WATER], "mixed register")
    collision = register["collision"]
    require(collision["auto_generate_from_render_mesh"] is False
            and collision["verified_in_engine"] is False
            and collision["exclude_collision_navigation_and_picking"] == list(version.exclusions)
            and collision["quays_excluded_material_indices"] == list(range(9, 17))
            and collision["quays_candidate_floor_material_indices"] == [8],
            "RC-09 collision exclusions")


def check_rc09(city, *, candidate=None, version=None):
    """Check a complete release of `version` (the original 2c4e6706 by default), or preflight
    the exact 2a stage in memory."""
    version = version or original()
    paths = rc_files(city, version)
    require(SUMS in paths, "incomplete RC-09 release: missing checksums")
    if candidate is None:
        require(TABLE in paths, "incomplete RC-09 release: missing table")
    else:
        require(TABLE not in paths, "expected unfinished stage")
    rows, pins = rc_payloads(paths, version)
    raw = read(paths[RC_REGISTER], version.register, version.register_size)
    rc_register(raw, rows, version)
    pins[RC_REGISTER] = version.register
    read(paths[RC_README], version.readme)
    pins[RC_README] = version.readme
    if candidate is None:
        table = read(paths[TABLE], version.table)
        roofs = roofs_and_domes(paths, rows, version)
        judged = towered_rows(roofed_rows(rows, roofs), paths, version)
        version.table_audit(table, judged,
                            excluded_parts(version.exclusions))
        if roofs:
            require_judged_roofs(table, roofs)
        pins[TABLE] = version.table
    require(paths.keys() == pins.keys() | {SUMS}, "RC-09 inventory mismatch")
    expected = checksum_bytes(pins)
    sums = hashlib.sha256(expected).hexdigest()
    require_name_order(paths[SUMS], expected)
    read(paths[SUMS], sums)
    require(version.sums in (None, sums), "SHA256SUMS pin mismatch")
    if candidate is not None:
        require(hashlib.sha256(candidate).hexdigest() == version.table, "stale table")
        pins[TABLE] = version.table
    return hashlib.sha256(checksum_bytes(pins)).hexdigest()


R6_KTX2 = Version("2c4e6706-r6-ktx2", R6_KTX2_PINS,
                  "ff1b21985ef2ead356ba27dfb3a7a7b43918a8ca72c231d5dcd6bde743cb165a",
                  158967, RC_README_PIN, RC_TABLE,
                  "2a2956c3f0c1e9f54b1bcb7703a697e39a4900ee43e53705e84b68c2741df2e2",
                  KTX2_EXCLUSIONS, R6_KTX2_CANAL,
                  "5890c0dd8ecdc581ad649185359a39ff4f216719415d44e386fab1e35cc01873",
                  ktx2_model, ktx2_map, roofs_on_placement, 37, MAP_LIMIT, mesh_boxes, unaudited)
R7_KTX2 = R6_KTX2._replace(
    name="2c4e6706-r7-ktx2", pins=R7_KTX2_PINS,
    register="6fde3a20981fd43d621655ecca280d5c02483d11b51a9d55e5801418c7f11bb9",
    canal=R7_KTX2_CANAL,
    sums="d063ae5f5cc1b1c4f6da033f9795c293138bfb532f682de6bb2e3a4821ffa1ce",
    map_count=38)
# R8's rules, without a pin that an earlier release could lend them. A draft is judged by them with
# its own bytes as the pins; the sealed R8 pins them below.
R8_FORM = R7_KTX2._replace(
    name=DRAFT, map_limit=R8_MAP_LIMIT, part_boxes=node_boxes, tier_places=node_places,
    model_audit=r8_model, pins=None, register=None, register_size=None, readme=None, table=None,
    distance_bounds=None, canal=None, sums=None, map_count=None)
# R8 with deep stone joints and the real waterfall.
R8E_FORM = R8_FORM._replace(relief_families=RELIEF_FAMILIES, fall_maps=FALL_MAPS)
# R8e with the tall windows in their cut walls.
R8E_WINDOWS_FORM = R8E_FORM._replace(window_part=WINDOW_PART)
# R8e with the tall windows and the copper barrel roofs on its houses.
R8E_ROOFS_FORM = R8E_WINDOWS_FORM._replace(roof_part=ROOF_PART)
# The same with the owner's stair lanterns in the places of the old ones.
R8E_LANTERNS_FORM = R8E_ROOFS_FORM._replace(lantern_part=LANTERN_PART)
# The same with the owner's steps and railing on the great stair and the owner's lamps.
R10_FORM = R8E_LANTERNS_FORM._replace(levelled_parts=frozenset({STEP_PART, LAMP_PART}))
# The same with the owner's copper domes in the places of the old ones, the railings and steps of
# the short stairs, and the roof garden.
R11_FORM = R10_FORM._replace(dome_parts=frozenset({DOME_PART}),
                              levelled_parts=R10_FORM.levelled_parts
                              | {RAIL_PART, SHORT_STEP_PART, ROOF_GARDEN_PART})
# The same with these domes on the small towers and the lanterns of the west works, with every
# window of a dome open at every distance, and with the doors and their lamps.
R12_FORM = R11_FORM._replace(dome_parts=frozenset(DOME_KINDS),
                             levelled_parts=R11_FORM.levelled_parts | {DOOR_PART})
# The same with the owner's railing on the side stairs.
R13_FORM = R12_FORM._replace(levelled_parts=R12_FORM.levelled_parts | {SIDE_RAIL_PART})
# The same with three stairs in the west side's banks, and with benches, tables, gazebos and play
# pieces.
R15_FORM = R13_FORM._replace(named_parts=frozenset(NAMED_KINDS))
# The same with the soft seams of paving and rock in a part beside the island.
R18_FORM = R15_FORM._replace(seam_part=SEAM_PART)
R8_KTX2 = R8_FORM._replace(
    name="2c4e6706-r8-ktx2", pins=R8_KTX2_PINS,
    register="1897f39a470192e59a3c69fb91b1ee9c5e355cb9d58e07860ed2326a4a5b31d1",
    register_size=158930, readme=RC_README_PIN,
    table="04133c4f2913c152eff6ff476f61bd1b856bbfb63e0ba5cec01d76a12944c95f",
    distance_bounds="2007f46637140b18372234ca30f52d9fee646af3eedcf1bd867bedc3217454b2",
    canal=R8_KTX2_CANAL,
    sums="86f68e6f3d46d3e2c1f08d47d2029494050070203d9b4d6114041b459e171e23",
    map_count=51)
R8E1_KTX2 = R8E_FORM._replace(
    name="2c4e6706-r8e1-ktx2", pins=R8E1_KTX2_PINS,
    register="1557caca2d2294f56873bbd959e3703ce6924d3e709faeb0eeff3f9bedad18b1",
    register_size=158928, readme=RC_README_PIN,
    table=R8_KTX2.table, distance_bounds=R8_KTX2.distance_bounds,
    canal=R8E1_KTX2_CANAL,
    sums="f7877101b06e3be7ce123e0c433386b5753f0c1014d910da48fd0f38c65b8401",
    map_count=64)
R9_KTX2 = R8E_LANTERNS_FORM._replace(
    name="2c4e6706-r9-ktx2", pins=R9_KTX2_PINS,
    register="66916b813f8c5b7dc93dc28ae6058d133eeabb7713a844786614653788b7279c",
    register_size=161353, readme=RC_README_PIN,
    table="5a5a67acad06560eed893ff22d9055d8636226c9c66f99828a5afdb870accecf",
    distance_bounds="609f41810a61b37d16deec2fe4d42247efdceae1751ab69680bafc73d315cdae",
    canal=R9_KTX2_CANAL,
    sums="ed9ef063d97e8c8c54e7fc18fcc5c1ceb5000168dafaf867b563942c660f78d2",
    map_count=117)
R10_KTX2 = R10_FORM._replace(
    name="2c4e6706-r10-ktx2", pins=R10_KTX2_PINS,
    register="e06948a85fa4eed3404a6fbe8a2407154a1a8913e667b0a78b846a0ae73a0b2c",
    register_size=162988, readme=RC_README_PIN,
    table=R9_KTX2.table,
    distance_bounds="115dca9d129398fb810838c84217df350126b77bbfaf68218c6a2ef7d889630d",
    canal=R10_KTX2_CANAL,
    sums="b2620f971bd42d88a61afbbea1da4b9892500a9ed545e8864a34aac7d16703e1",
    map_count=157)
R11_KTX2 = R11_FORM._replace(
    name="2c4e6706-r11-ktx2", pins=R11_KTX2_PINS,
    register="58259e1f71a13ccfcbd79d6441222b4de651d4f17bc1b70eb9c93f172713596d",
    register_size=166109, readme=RC_README_PIN,
    table="edbefa09214dc6404f61066fc49d3fb6ff1218a3838d04d973f63b2c5b3f7093",
    distance_bounds="bbe0a22baa42927629d0f4e346242d75219310ad439148866db920ec0e64dfdb",
    canal=R11_KTX2_CANAL,
    sums="4949e8e899aeef3a3fa60a243d477d9ef31b442e430273aa5c88f30d9003a08f",
    map_count=193)
R12_KTX2 = R12_FORM._replace(
    name="2c4e6706-r12-ktx2", pins=R12_KTX2_PINS,
    register="c79c30cd0059b09fac82ad29bc3a68d64383753a103cd636d7ae91ff28fd5574",
    register_size=167639, readme=RC_README_PIN,
    table="b34d25700c6b61998acc76740dbf7d24b231f8ea67093bab2f2e4aa8de76a7d7",
    distance_bounds="68c3b4d2c3508d622c78947a5c63adb3b5c37b84c720283741447ef8d06494da",
    canal=R12_KTX2_CANAL,
    sums="169c391b81b8fd0fcfbe2fc175336235eef8d8f7f4694b70141500f5c6661c73",
    map_count=330)
R13_KTX2 = R13_FORM._replace(
    name="2c4e6706-r13-ktx2", pins=R13_KTX2_PINS,
    register="a69647834b5f120469ddbeba3e98e13e5587c2b3b177765116f574178cb77688",
    register_size=168347, readme=RC_README_PIN,
    table="12d42bb0973037bfc7cd36e38992b8f95764d15b4c00902d02aa21c58f375c8e",
    distance_bounds="89fdcb2f81defe9d507e07580d944d16884435928a3eb12d5c8d09351bfff319",
    canal=R13_KTX2_CANAL,
    sums="b29eb6b2458db25ce98a7e0be9dfc447c700253e0967267f46e5ebfbde38e772",
    map_count=335)
R14_KTX2 = R13_FORM._replace(
    name="2c4e6706-r14-ktx2", pins=R14_KTX2_PINS,
    register="b994f420f8e92c81b491363e75a734ab6b92763507ddf179a1f498bdedfc13af",
    register_size=168347, readme=RC_README_PIN,
    table=R13_KTX2.table, distance_bounds=R13_KTX2.distance_bounds,
    canal=R14_KTX2_CANAL,
    sums="117937cf0ad0683d9fcaa424149c8b223dc10e10187d0c135e0cd0b2b6ea8679",
    map_count=335)
R15_KTX2 = R15_FORM._replace(
    name="2c4e6706-r15-ktx2", pins=R15_KTX2_PINS,
    register="846152c77932200723952d24f967a217e552ca415d90c05481a683bbf60feb2d",
    register_size=169987, readme=RC_README_PIN,
    table="92126047f679ac0e66c9449788f7c781b4aa9a48a799c1509ea47d778589b757",
    distance_bounds="a9658c9a71bbbe41a6fc832f51fdf25b0136c5c4d1dafb8a254e42aedca50e27",
    canal=R15_KTX2_CANAL,
    sums="72615416d9ba3ba4ebb2fd679b077789e07a7dd6bd20a0269605496bf8d44816",
    map_count=363)
R16_KTX2 = R15_FORM._replace(
    name="2c4e6706-r16-ktx2", pins=R16_KTX2_PINS,
    register="ec5ec2df74d5a3366fe3867ca5ff78abc0864f18f6bfad7a2914e94d36f9b49e",
    register_size=169996, readme=RC_README_PIN,
    table="0ac6644ec17bbbbcc9c5dad8d52f27be147bf1074150749c85225aea20271266",
    distance_bounds="59ff822fe1f3e78a75bfe1f8649402abeacee8c082bfbbdd10b93946b6e10243",
    canal=R15_KTX2_CANAL,
    sums="7c6d2239915ee2b4b52a897092b16fb065e117a03c8f1649410d9567ed2bdb93",
    map_count=369)
R18_KTX2 = R18_FORM._replace(
    name="2c4e6706-r18-ktx2", pins=R18_KTX2_PINS,
    register="e4b73514a2ec725744404a4aa3d68a8d28d82555cdf24b8760db604977cf916b",
    register_size=170811, readme=RC_README_PIN,
    table=R16_KTX2.table,
    distance_bounds="3365d9b5445e73d9196c587ef0a5d657a84cdbfeea88a9248e235818a0b7dbba",
    canal=R18_KTX2_CANAL,
    sums="5e1fa5a8c3ce1d88ed3013fc4e9519d4fe1d60f725c950654c83efbf4a79be32",
    map_count=369)
# R19 moves three benches. Recut rock and paving still share R18's distant bounds.
R19_KTX2 = R18_KTX2._replace(
    name="2c4e6706-r19-ktx2",
    pins=MappingProxyType({
        **R18_KTX2_PINS,
        PLACEMENT: "0778d6dd290ae7324a820a7185ab9b9119e7ffd39bb402dd78e07f83d6b6151d",
    }),
    register="c8391349f24f9f24fd63895288662d56a102c4ed2b77e7c6938d60b1f49bd671",
    canal=MappingProxyType({
        **R18_KTX2_CANAL,
        "island": "adfcce23701532da85f39dcf837a957ca95fc0d6465076b9d45a99935b56ffa1",
    }),
    sums="6cc73fba6c1810bba2d2b6f7aa10405eaa704f87add8aa49fa4a1a7e927a98c6")
# R20 lowers the raised earth strips beside the paving and closes the gaps in the ground. Its table
# has one house's foot 0.1 city units lower. The maps, floor, quays and water are R19's.
R20_KTX2 = R19_KTX2._replace(
    name="2c4e6706-r20-ktx2",
    pins=MappingProxyType({
        **R19_KTX2.pins,
        PLACEMENT: "0ba6cd59ae928d66b78e27742fd852b23423d7e2e3e4ca7c380f0f07c191b216",
    }),
    register="295595e9ad786af38b9006a486cff70b2e4db3455d9a2fab7d670474f51fea5d",
    register_size=170815,
    table="4ec54850855f86dfe85df7fb6cca5eebda8b77e2f30f5df94bae77ffc213ae00",
    distance_bounds="556ee6cf4ba2dd50271a9a69d73183a6f79aa3074526b849788144c636935df4",
    canal=MappingProxyType({
        **R19_KTX2.canal,
        "island": "c7f310f80a94b69d51b02aca9a2dbec652e6c50bc3bd89cf145f033a1a1720ec",
    }),
    sums="e0af3b890707c2d3a10b5ba577953ffb07f060144bfab4f989d1d80bce86874d")
# R21 fits the garden banks and lowers ridges. R20 and R21 share the same height table.
R21_KTX2 = R20_KTX2._replace(
    name="2c4e6706-r21-ktx2",
    pins=MappingProxyType({
        **R20_KTX2.pins,
        PLACEMENT: "57d79ef4906533fd6368dc6cc11c43a279e6252f247f7eccd64da7872e037935",
    }),
    register="22126d8095d7edaf3aa9ef9b3efe6941277e9c7891dcb698fc461b9d0f75bebe",
    canal=MappingProxyType({
        **R20_KTX2.canal,
        "island": "e72437c97787317698c4a5183f0f4b6d304f5561a9c6ad5f366f8b78ca373341",
    }),
    sums="23a8ba40f7bf9ecb15756455c5c5d082455c8f59c5f9ef89caf012159db49a43")
# R22 changes the upper court, Orchard Court planter and rock finish.
R22_KTX2 = R21_KTX2._replace(
    name="2c4e6706-r22-ktx2",
    pins=MappingProxyType({
        **R21_KTX2.pins,
        PLACEMENT: "5bd49d16bbe8a54a0f3c3c89bfc736a5cf819949065c11908dafa84c9edb7256",
    }),
    register="2cb0d013003c26a3116dee3942c12c01c61bb5b6e401553dec6db9fa08e5d1c4",
    table="486995b8a0c71f65a785959658bb5c1cc6db53bd6f027c18b7819c79d1a3d21b",
    register_size=170814,
    distance_bounds="93aadd9c7c82ece02de85e7bcb08c242512f987d17868f658e03d5dfeb0792f6",
    sums="34a0ecbef92ba1e5a0262740461d35c4cadf85d04e8ed9436d9eff3ed99fc539")
# R23 closes the west lodge and staircase joints. No flow or quay model changes.
R23_KTX2 = R22_KTX2._replace(
    name="2c4e6706-r23-ktx2",
    pins=MappingProxyType({
        **R22_KTX2.pins,
        PLACEMENT: "4cb18374120809ead153cbb8b9c7d8590d0650f11de57facd80376795a94c4a6",
    }),
    register="d0162e4269efbd52615d12c037cbb053f43d9a460e82ee0536490f757aecaefb",
    table="b17fd01695219f5f2a306d5052dfd7d2e43697237f00d4fedf395853e7aa91ee",
    distance_bounds="434da08737c82fe5e5ef4c96bebdb433972870697037f60e4d1b2c29346295a5",
    canal=MappingProxyType({
        **R22_KTX2.canal,
        "island": "702e62919adb6ad90fedaf03236377a78e6157cdcff6129d2487db05a3d80725",
    }),
    sums="a1f4cf151a6320cce17e2f7f258133e07f0c158c09263e9acbed39f2f0a9cea5")
# R24 keeps the lodge map, closes the pond joint and backs the stair-side planter.
R24_KTX2 = R23_KTX2._replace(
    name="2c4e6706-r24-ktx2",
    pins=MappingProxyType({
        **R23_KTX2.pins,
        PLACEMENT: "3cd2a73670d721d4d12231923270c370d296cf4d727c42db685d9c4432ca5b30",
    }),
    register="1bcf7b9d3f3f05c160990f17606d44a28b660323e8daa5d5dfaff08b560dd5fc",
    register_size=170816,
    distance_bounds="9e993570c02d2b4ca868bbb6b4ecee665c8052374c16531b8e3be15de4531296",
    canal=MappingProxyType({
        **R23_KTX2.canal,
        "island": "b4bf906a793dee4a61a65e981f11ba9b4fa4d88ee867a9bc831f6f272174ce4a",
    }),
    sums="1accc526ca3790a558d49a34856873588a07e1c35c3bcadbf1ce591661df53c4")
# R25 pairs 75 sets of leaves with their rooms, walking ground and working lift.
R25_KTX2 = R24_KTX2._replace(
    name="2c4e6706-r25-ktx2",
    pins=MappingProxyType({
        **R24_KTX2.pins,
        PLACEMENT: "5f6d2a2e19fe66abaf0f2065787698f59072fa6be76fc835ac8ee274ab5bd1a5",
    }),
    register="0a130e25e71e7e6d2b2a03a2dce4dda26901640b8a103707d5bf34069181a3f6",
    register_size=170818,
    table="370ab89f4e6a77f80e65ed9bd6b81823dfb557a422c836c0b2685739cc594eb0",
    distance_bounds="bcec2b518db22c4ced87287647ad3e7bde44a581a6abbdcb2e48a2a33f254d44",
    canal=MappingProxyType({
        **R24_KTX2.canal,
        "island": "a12ee5a70fcd122d18aa8415b71347b2a3411144295ef533133bfe497ff35b78",
    }),
    sums="3554a6e0d5d90f1ff7dce4699083c8dd1580b56c11505dfb4691e57e090a863f")
# R26 has the railing one real metre over the steps on the side flights and the east flight. At the
# two turns of the east flight it runs on level, 0.84 m over the step of who stands 0.4 m from it
# (owner, 31/12/2026: "keep the smooth rail"). The two railings outward from the great stair's lowest
# lanterns are gone.
R26_KTX2 = R25_KTX2._replace(
    name="2c4e6706-r26-ktx2",
    pins=MappingProxyType({
        **R25_KTX2.pins,
        PLACEMENT: "45578b8d1631abca9e6f0928715434b24fc81c441c2242ea489136cdc4fa40db",
    }),
    register="4db11c652b3011e6fded57be1432eee719696af11a98eadccaccd75d92a04c72",
    register_size=170820,
    distance_bounds="099d94ac4916ee263518e57f643197b3e0b64e6b2e417e70617f688b2028ade1",
    sums="53e0f991f8056a87a95c13e81db126dbc28c762446308f4af152893fa12059f2")
# R27 has six more of the square's benches beside narrow ways, and the side stairs' low walls end
# inside the four lantern pillars. One can walk into the two lantern towers and up to their terraces.
R27_KTX2 = R26_KTX2._replace(
    name="2c4e6706-r27-ktx2",
    pins=MappingProxyType({
        **R26_KTX2.pins,
        PLACEMENT: "7f6835d982c391cda785b2d49c0e94a815bb91726f7e5bfcc4fbfe36661816ea",
    }),
    register="a5199a6169748e80da9974b88105e4c99140f177c2d38822939240f84480e7be",
    register_size=170819,
    table="b7ed8b36a357cd8e61919cf8dfb7f7fe5c18997f6d47b19f21cd040cccb63897",
    distance_bounds="155f2307e042a91c7cfa35c18015f2ab70e742c6992438e123b7e4b424be284d",
    sums="0b36197bf9c88d71ebf2e15bf1997612fe34e30038c17d4e5f217eff126d8383")
# R28 closes the stone inside the two lantern towers, in their near models alone.
R28_KTX2 = R27_KTX2._replace(
    name="2c4e6706-r28-ktx2",
    pins=MappingProxyType({
        **R27_KTX2.pins,
        PLACEMENT: "e5d731cda8dfb542b1aca4b915b3b2b5adb6be5b458c88729a79d6fd21c988ad",
    }),
    register="b86004561800a8bf5724386ad824cf4857dc29b68daffe5c89184ac7cb0db0e0",
    sums="f45d008780adff70def82e64175e0d2a24b96d69a37031bf659d37aead7e58d2")
# The release the game reads, for the tools that look at the installed city alone.
INSTALLED = R28_KTX2
COMPRESSED = MappingProxyType(
    {version.name: version
     for version in (R6_KTX2, R7_KTX2, R8_KTX2, R8E1_KTX2, R9_KTX2, R10_KTX2, R11_KTX2,
                     R12_KTX2, R13_KTX2, R14_KTX2, R15_KTX2, R16_KTX2,
                     R18_KTX2, R19_KTX2, R20_KTX2, R21_KTX2, R22_KTX2, R23_KTX2, R24_KTX2, R25_KTX2,
                     R26_KTX2, R27_KTX2, R28_KTX2)})


# What a city that cannot be accepted raises somewhere on its way through the checks.
REFUSALS = (OSError, ValueError, LookupError, TypeError, OverflowError, RecursionError,
            struct.error, AttributeError)


def draft_distance_bounds(city, rows, form):
    """The placed bounds of every distance model, which no record of a release holds."""
    ids = {row["id"] for row in rows}
    bounds = {}
    for row in rows:
        name = row["id"]
        require(re.fullmatch("[a-z0-9_-]+", name), f"unsafe part id {name}")
        key = f"modules/distance/{name}.glb"
        doc, _ = glb_chunks(load(city / key), key)
        boxes = form.rules_of(name, ids).boxes(doc, key)
        bounds[name] = placed_bounds(boxes, row["translation"])
    return bounds


def holds_part(city, part):
    return any((city / f"modules/{tier}/{part}.glb").exists() for tier in TIERS)


def draft_form(city, maps):
    """R18's form where the copy holds the island's seams. Without them R15's where it holds the
    garden stairs or the people's places. Without them R13's where it holds the side stairs'
    railings. Without them R12's form where it holds the towers' domes or the doors. Without them R11's form where it holds a part that only
    R11 has, R10's where it holds a part of pieces with levels without one. Without any of these,
    R8e's form with windows, roofs and stair lanterns where the copy holds the lanterns' part, with
    windows and roofs where it holds the roofs' without them, and with tall windows where it holds
    theirs alone. Otherwise R8e's form where the copy holds anything only R8e has, so that half an
    R8e is judged as one and told what it lacks; otherwise R8's."""
    if holds_part(city, SEAM_PART):
        return R18_FORM
    if any(holds_part(city, part) for part in R15_FORM.named_parts):
        return R15_FORM
    if holds_part(city, SIDE_RAIL_PART):
        return R13_FORM
    if any(holds_part(city, part) for part in R12_FORM.added_parts - R11_FORM.added_parts):
        return R12_FORM
    if any(holds_part(city, part) for part in R11_FORM.added_parts - R10_FORM.added_parts):
        return R11_FORM
    if any(holds_part(city, part) for part in R10_FORM.levelled_parts):
        return R10_FORM
    if holds_part(city, LANTERN_PART):
        return R8E_LANTERNS_FORM
    if holds_part(city, ROOF_PART):
        return R8E_ROOFS_FORM
    if holds_part(city, WINDOW_PART):
        return R8E_WINDOWS_FORM
    holds_new = (city / FALL_FOLDER).exists() or any(
        relief_map_name(family) in maps for family in RELIEF_FAMILIES)
    return R8E_FORM if holds_new else R8_FORM


def draft_version(city):
    """The draft's form pinned to the bytes of `city` itself. A city it accepts has the form and
    records that agree with each other. Nothing about it is approved."""
    city = Path(city).absolute()
    maps = decode(load(city / MAPS))
    return pinned_on(city, draft_form(city, maps), maps)


def pinned_on(city, form, maps):
    """`form` with its pins taken from the bytes of `city`, whose maps.json holds `maps`."""
    if form.fall_maps:
        require_fall_files(city, set(form.fall_maps))

    def found(name):
        return hashlib.sha256(load(city / name, size_limit(name, form))).hexdigest()

    rows = decode(load(city / PLACEMENT))["parts"]
    ids = {row["id"]: row for row in rows}
    register = load(city / RC_REGISTER)
    return form._replace(
        pins={name: found(name) for name in (*R7_KTX2.pins, *form.fall_maps)},
        register=hashlib.sha256(register).hexdigest(), register_size=len(register),
        readme=found(RC_README), table=found(TABLE),
        distance_bounds=bounds_digest(draft_distance_bounds(city, rows, form)),
        canal={name: ids[name]["detail"]["sha256"] for name in R7_KTX2.canal},
        map_count=len(maps))


def draft_report(city):
    """Checks a draft and returns its verdict, followed by the pins a later Version can take."""
    city = Path(city).absolute()
    maps = decode(load(city / MAPS))
    form = draft_form(city, maps)
    try:
        version = pinned_on(city, form, maps)
        sums = check_rc09(city, version=version)
    except REFUSALS as error:
        raise ValueError(f"{error}, judged by {form.form_name}") from error
    pinned = ("pins", "register", "register_size", "readme", "table", "distance_bounds", "canal",
              "map_count")
    found = {field: getattr(version, field) for field in pinned} | {"sums": sums}
    return (f"Offline form OK, {DRAFT}: draft, not pinned, no approval. {form.part_count} paired "
            f"rows by {form.form_name}; the pins below are this city's own bytes. Recorded, not "
            "judged: the floor grid (heights.bin), the water checkpoints, the README and the "
            "distance bounds beyond the places of their nodes. No navigation approval.\n"
            + json.dumps(found, indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("city", type=Path)
    parser.add_argument("--require-stair-access", action="store_true",
                        help="also require measured crossing and offline access to main_stair")
    parser.add_argument("--require-west-stair-access", action="store_true",
                        help="require the measured crossing and offline access to main_stair "
                             "from the endpoint with the smaller east coordinate")
    parser.add_argument("--version", choices=("f09a4544", "2c4e6706", *COMPRESSED, DRAFT),
                        default="f09a4544")
    args = parser.parse_args()
    try:
        if args.version != "f09a4544":
            require(not (args.require_stair_access or args.require_west_stair_access),
                    "no RC-09 crossing evidence")
        if args.version == DRAFT:
            print(draft_report(args.city))
            return 0
        if args.version in COMPRESSED:
            version = COMPRESSED[args.version]
            sums = check_rc09(args.city, version=version)
            print(f"Offline integrity OK: {args.version}, SHA256SUMS {sums}. "
                  f"{version.part_count} paired rows, "
                  "each file by its own registered bytes; every embedded, external and map "
                  "image of both tiers a KTX2 in the format of its role with every mip level "
                  "(a steam plume colour image may be PNG); each shared map declared in the "
                  "colour space of its slots; decoded positions on their accessors and placement "
                  "bounds for both tiers and the flow; table roofs on placement bounds. No "
                  "navigation approval.")
            return 0
        if args.version == "2c4e6706":
            sums = check_rc09(args.city)
            print(f"Offline integrity OK: 2c4e6706, SHA256SUMS {sums}. No navigation approval.")
            return 0
        report = check(args.city, require_stair_access=args.require_stair_access,
                       require_west_stair_access=args.require_west_stair_access)
    except REFUSALS as error:
        print(f"Offline integrity failed: {error}", file=sys.stderr)
        return 1
    if report:
        print(f"Offline stair access prerequisite OK: {report}. Layout unresolved. "
              "Collision and runtime activation unverified. No gameplay approval.")
        return 0
    print("Offline integrity OK: f09a4544, 191 paired rows, 37 maps, separate water, "
          "430 city files, pinned SHA256SUMS covers 429 payloads. "
          "Layout unresolved. Navigation overlay only, retained tree "
          "references older placement. Collision and runtime activation unverified. "
          "No gameplay approval.")
    return 0


if __name__ == "__main__":
    sys.exit(main())

# Table kit sources

## Origin and rights

The 30 Table modules are original, hand-authored procedural geometry defined in
`build_kit.py` and `mesh.py`. The masonry and metal atlases are generated from
the original palette and procedural relief recipes in `palette.py` and
`bake_atlases.py`. This kit uses no external models, scans, images, generated
service output, or paid assets. In particular, it uses no Tripo service or
credits.

The scripts and generated assets are project-authored content. The scripts are
covered by the repository's MIT license, the generated assets by
[LICENSE-ASSETS.md](../../../LICENSE-ASSETS.md). No third-party attribution is
required for these files.

## Reproduction

From the repository root, with Blender 4.5.16 LTS, Python 3, NumPy, Pillow,
`ctt`, and `zstd` available:

```sh
blender -b --factory-startup --python-exit-code 1 \
  --python assets/models/table/build_kit.py --
python3 assets/models/table/bake_atlases.py
python3 assets/models/table/audit_kit.py
```

The geometry script writes one untextured, single-primitive GLB per module and
tier. Each module has a handmade medium form and a corresponding low-detail
form authored by the same module builder. Both use a shared base-centre pivot,
Y-up export, and the same atlas cell assignments. The low tier is kept at or
below 30% of its medium triangle count. The atlas script creates the six
shared 2048² maps from deterministic seeds and encodes full mip chains as
Zstd-compressed KTX2. GLBs and KTX2 maps are stored through Git LFS as declared
by this directory's `.gitattributes`.

The current offline audit checks hydrated file magic, inventory, GLB structure,
mesh attributes, winding, UV cell/gutter use, pivots, LOD bounds and triangle
ratios, KTX2 format/mip layout, and the total size budgets.

## Offline pilot LOD comparison

From the repository root with the GLBs hydrated, use the existing Python 3,
NumPy and Pillow dependencies. Point the output at a directory outside the
checkout.

```sh
python3 -B assets/models/table/audit_kit.py --pilot-lod /tmp/aetherfall-pilot-lod
```

The comparison decodes the indexed `hall_bay` and `tank` meshes through the
audit's GLB reader. It samples 39, 40, 41, 51, 52 and 53 physical pixels to
bracket the two hysteresis boundaries. It uses Home's fixed view from the
south (yaw 0°, pitch 60° downward) and approximates the perspective camera
with an orthographic projection. As in `home/art/pilot.rs`, diameter is the
larger of the projected width and height of the eight catalogue bounds
corners. The pilot bounds in the script mirror `data/home/table_art.ron` in
Bevy XYZ order. Both pilots have zero instance yaw and a base-centre pivot.
Each pair uses one scale, pivot and pixel grid at each size, including a
margin around the full extent of both meshes.

The raster tests an 8 × 8 grid of sample centres per physical pixel against
the filled projected triangles. The table reports area unique to each tier
in square physical pixels and their sum as a percentage of the total covered
area. Each PNG shows the medium silhouette, the low silhouette and their
overlay at 8× magnification. Amber marks medium coverage, blue marks low
coverage and grey marks overlap in the overlay.

This fixed-view sample can miss subpixel details and omits perspective,
backface culling, materials and scene occlusion. The measurements have no
pass threshold and supplement the pending live zoom walk, which is needed
to judge visibility, shading, occlusion and acceptance.

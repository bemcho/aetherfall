# Table kit sources

## Origin and rights

The 30 Table modules are original, hand-authored procedural geometry defined in
`build_kit.py` and `mesh.py`. The masonry and metal atlases are generated from
the original palette and procedural relief recipes in `palette.py` and
`bake_atlases.py`. This kit uses no external models, scans, images, generated
service output, or paid assets. In particular, it uses no Tripo service or
credits.

The scripts and generated assets are project-authored content and are covered
by the repository's MIT license. No third-party attribution is required for
these files.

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

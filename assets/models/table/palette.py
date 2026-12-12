"""Tile order shared by the Table mesh UVs and relief bake, top left first."""

SIZE = 2048
TILE = 512
GUTTER = 16

# Swatch, sRGB base, roughness, metalness, relief pattern.
ATLASES = {
    "masonry": (
        ("ashlar", (161, 151, 132), 0.81, 0.0, "wall"),
        ("limestone", (180, 168, 146), 0.76, 0.0, "stone"),
        ("paving", (166, 157, 141), 0.82, 0.0, "paving"),
        ("chalk", (194, 179, 150), 0.73, 0.0, "stone"),
        ("shadow", (106, 105, 96), 0.86, 0.0, "wall"),
        ("rock", (108, 108, 102), 0.93, 0.0, "rock"),
        ("dark_rock", (75, 79, 82), 0.95, 0.0, "rock"),
        ("soil", (71, 66, 44), 0.98, 0.0, "rock"),
        ("slate", (77, 91, 94), 0.76, 0.0, "roof"),
        ("soot", (55, 60, 59), 0.84, 0.0, "wall"),
        ("oak", (75, 53, 38), 0.79, 0.0, "timber"),
        ("glass", (43, 123, 123), 0.29, 0.12, "glass"),
        ("iron", (54, 60, 62), 0.55, 0.75, "iron"),
        ("bronze", (112, 78, 42), 0.49, 0.85, "iron"),
        ("brass", (175, 130, 62), 0.4, 0.82, "brass"),
        ("amber", (218, 147, 67), 0.36, 0.0, "glass"),
    ),
    "metal": (
        ("brass", (181, 133, 63), 0.38, 0.87, "brass"),
        ("gold", (210, 159, 78), 0.32, 0.87, "brass"),
        ("bronze", (122, 85, 45), 0.49, 0.85, "iron"),
        ("iron", (59, 66, 67), 0.57, 0.81, "iron"),
        ("patina", (66, 101, 88), 0.62, 0.49, "iron"),
        ("glass", (47, 134, 135), 0.27, 0.12, "glass"),
        ("amber", (221, 152, 72), 0.36, 0.0, "glass"),
        ("black", (40, 48, 47), 0.68, 0.57, "iron"),
        ("navy", (31, 44, 58), 0.9, 0.0, "cloth"),
        ("indigo", (50, 67, 82), 0.88, 0.0, "cloth"),
        ("thread", (194, 151, 76), 0.7, 0.18, "cloth"),
        ("leather", (73, 49, 35), 0.88, 0.0, "timber"),
        ("cypress", (54, 65, 34), 0.91, 0.0, "leaves"),
        ("green", (80, 83, 40), 0.87, 0.0, "leaves"),
        ("deep_green", (30, 48, 30), 0.94, 0.0, "leaves"),
        ("bark", (73, 59, 43), 0.95, 0.0, "timber"),
    ),
}

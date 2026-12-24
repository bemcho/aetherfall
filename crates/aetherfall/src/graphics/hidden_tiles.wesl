// The game's test for "Skip hidden things", appended to Bevy's occlusion_culling.wesl in the place
// of its `get_occluder_depth` (`skip_hidden.rs`, which also mirrors the tile choice in its tests).
//
// Bevy reads four tiles of a level whose tiles are at least as large as the box: at least four times
// the box's area, and one gap there draws what is hidden. This test reads finer tiles, every one
// that the box touches, and takes the farthest depth of them (depth is reversed: the least).
//
// - A level above 5 is never read. The pass that writes levels 6 and up reads only 64x64 texels of
//   level 5, so from a picture 4096 wide or high they are partly left at 0, "nothing in front".
// - A box partly outside the picture is tested by its tiles inside: nothing else of it is drawn. A
//   box wholly outside, as one can be that the last picture did not hold, gets the tiles at that
//   edge; the late test judges it again where it is now.
// - A box that crosses the eye's plane has corners whose places mean nothing. `mesh_preprocess.wesl`
//   gives it the depth of the near plane, which no tile is in front of, so it counts as visible
//   whatever tiles are read.
// - The early test reads the last picture's depth with the last picture's places. What it wrongly
//   leaves out, the late test reads against this picture's depth and draws, so finer tiles cost
//   there only a second look.

/// The levels by which the tiles are finer than the box asks for.
const FINER_BY: i32 = 2;
/// The coarsest level that Bevy writes completely.
const COARSEST_LEVEL: i32 = 5;
/// A box that touches more tiles counts as visible.
const MOST_TILES: i32 = 400;

fn occluder_level(aabb_pixel_size: vec2<f32>, levels: i32) -> i32 {
    let longer_side = max(max(aabb_pixel_size.x, aabb_pixel_size.y), 1.0);
    let asked_for = i32(ceil(log2(longer_side)));
    return clamp(asked_for - FINER_BY, 0, min(COARSEST_LEVEL, levels - 1));
}

/// The tile under the point `uv` in a level of `size` tiles, kept inside the picture.
fn occluder_tile(uv: vec2<f32>, size: vec2<i32>) -> vec2<i32> {
    return clamp(vec2<i32>(floor(uv * vec2<f32>(size))), vec2<i32>(0), size - 1);
}

fn get_occluder_depth(
    aabb: vec4<f32>,
    aabb_pixel_size: vec2<f32>,
    depth_pyramid: texture_2d<f32>
) -> f32 {
    let level = occluder_level(aabb_pixel_size, i32(textureNumLevels(depth_pyramid)));
    let size = vec2<i32>(textureDimensions(depth_pyramid, level));
    let first = occluder_tile(aabb.xy, size);
    let last = occluder_tile(aabb.zw, size);
    let count = last - first + 1;
    if count.x * count.y > MOST_TILES {
        return 0.0;
    }
    var farthest = 1.0;
    for (var y = first.y; y <= last.y; y += 1) {
        for (var x = first.x; x <= last.x; x += 1) {
            farthest = min(farthest, textureLoad(depth_pyramid, vec2<i32>(x, y), level).x);
        }
    }
    return farthest;
}

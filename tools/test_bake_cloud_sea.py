"""The cloud sea's maps: baked again byte for byte, clear round the city, and never steeper than the shader's hops
through them allow. And the clouds themselves, by the shader's own code on the CPU: none stands between Home's camera
and what it looks at."""
import ctypes
import json
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import unittest

import numpy as np

import bake_cloud_sea as bake

FULL_HALF, FULL_BYTE = "<f2", np.uint8
CLEAR_M = 2860.0  # no tower stands nearer to the island's middle
TREE = Path(__file__).resolve().parents[1]
SHADER = TREE / "assets/shaders/home_cloud_sea.wesl"
# The maps in the order of the shader's bindings, but for the billows, which come second.
MAPS = (("heads.ktx2", FULL_BYTE), ("cloud_map.ktx2", FULL_HALF), ("tops.ktx2", FULL_HALF), ("deck.ktx2", FULL_HALF),
        ("extra.ktx2", FULL_BYTE), ("outline.ktx2", FULL_HALF))


def levels_of(name, kind):
    """Every mip of a baked file, the largest first."""
    data = (bake.FOLDER / name).read_bytes()
    width, height, depth = struct.unpack("<3I", data[20:32])
    count = struct.unpack("<I", data[40:44])[0]
    levels = []
    for level in range(count):
        offset, length, _ = struct.unpack("<3Q", data[80 + 24 * level:104 + 24 * level])
        shape = [max(side >> level, 1) for side in (depth, height, width) if side]
        levels.append(np.frombuffer(data[offset:offset + length], kind).reshape(*shape, 4).astype(np.float64))
    return levels


def steepest(field, texel, wraps):
    """The largest difference of two neighbours, straight and diagonal, per metre."""
    worst = 0.0
    for down, right in ((0, 1), (1, 0), (1, 1), (1, -1)):
        gap = np.abs(np.roll(field, (down, right), (0, 1)) - field)
        if not wraps:
            gap = gap[1:-1, 1:-1]
        worst = max(worst, gap.max() / (texel * np.hypot(down, right)))
    return worst


def glb(corners, triangles):
    """A GLB file with one mesh."""
    points = np.asarray(corners, "<f4").tobytes()
    order = np.asarray(triangles, "<u4").tobytes()
    document = json.dumps({
        "scenes": [{"nodes": [0]}],
        "nodes": [{"translation": [0, 0, 0], "children": [1]}, {"mesh": 0, "scale": [2, 1, 2]}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": len(corners), "type": "VEC3"},
                      {"bufferView": 1, "componentType": 5125, "count": 3 * len(triangles), "type": "SCALAR"}],
        "bufferViews": [{"buffer": 0, "byteLength": len(points)},
                        {"buffer": 0, "byteOffset": len(points), "byteLength": len(order)}],
    }).encode()
    document += b" " * (-len(document) % 4)
    chunks = (struct.pack("<II", len(document), 0x4E4F534A) + document
              + struct.pack("<II", len(points + order), 0x004E4942) + points + order)
    return struct.pack("<4sII", b"glTF", 2, 12 + len(chunks)) + chunks


# Just enough of WGSL's types and functions for the shader, in single precision.
WGSL = r"""
#include <cmath>
#include <cstdint>
#include <initializer_list>
namespace wgsl {
typedef float f32; typedef int32_t i32; typedef uint32_t u32;
template<class T> struct vec2; template<class T> struct vec3; template<class T> struct vec4;
template<class T> struct vec2 { union{T x;T r;}; union{T y;T g;}; vec2(){} explicit vec2(T a):x(a),y(a){} vec2(T a,T b):x(a),y(b){}
  template<class U> explicit vec2(vec2<U> o):x(T(o.x)),y(T(o.y)){}
  T operator[](int i)const{return (&x)[i];} };
template<class T> struct vec3 { union{T x;T r;}; union{T y;T g;}; union{T z;T b;}; vec3(){} explicit vec3(T a):x(a),y(a),z(a){} vec3(T a,T b_,T c):x(a),y(b_),z(c){}
  vec2<T> xz_()const{return {x,z};} vec2<T> xy_()const{return {x,y};} vec3 xyz_()const{return *this;} T operator[](int i)const{return (&x)[i];} };
template<class T> struct vec4 { union{T x;T r;}; union{T y;T g;}; union{T z;T b;}; union{T w;T a;}; vec4(){} explicit vec4(T v):x(v),y(v),z(v),w(v){} vec4(T p,T q,T s,T t):x(p),y(q),z(s),w(t){}
  vec4(vec3<T> v,T t):x(v.x),y(v.y),z(v.z),w(t){}
  vec3<T> xyz_()const{return {x,y,z};} vec3<T> rgb_()const{return {x,y,z};} vec2<T> xz_()const{return {x,z};} vec2<T> xy_()const{return {x,y};} vec2<T> zw_()const{return {z,w};}
  T operator[](int i)const{return (&x)[i];} };
#define OPS(op) \
template<class T> vec2<T> operator op(vec2<T> a,vec2<T> b){return {a.x op b.x,a.y op b.y};} \
template<class T> vec3<T> operator op(vec3<T> a,vec3<T> b){return {a.x op b.x,a.y op b.y,a.z op b.z};} \
template<class T> vec4<T> operator op(vec4<T> a,vec4<T> b){return {a.x op b.x,a.y op b.y,a.z op b.z,a.w op b.w};} \
template<class T> vec2<T> operator op(vec2<T> a,T b){return a op vec2<T>(b);} template<class T> vec2<T> operator op(T a,vec2<T> b){return vec2<T>(a) op b;} \
template<class T> vec3<T> operator op(vec3<T> a,T b){return a op vec3<T>(b);} template<class T> vec3<T> operator op(T a,vec3<T> b){return vec3<T>(a) op b;} \
template<class T> vec4<T> operator op(vec4<T> a,T b){return a op vec4<T>(b);} template<class T> vec4<T> operator op(T a,vec4<T> b){return vec4<T>(a) op b;}
OPS(+) OPS(-) OPS(*) OPS(/)
template<class V> V& operator+=(V&a,V b){a=a+b;return a;}
inline vec3<f32>& operator/=(vec3<f32>&a,f32 b){a=a/b;return a;}
template<class T,int N> struct Arr { T v[N]; template<class... A> Arr(A... a):v{T(a)...}{} T operator[](int i)const{return v[i];} };
inline f32 min(f32 a,f32 b){return a<b?a:b;} inline f32 max(f32 a,f32 b){return a>b?a:b;}
inline f32 abs(f32 a){return std::fabs(a);} inline vec2<f32> abs(vec2<f32> a){return {abs(a.x),abs(a.y)};}
inline vec2<f32> max(vec2<f32> a,vec2<f32> b){return {max(a.x,b.x),max(a.y,b.y)};}
inline f32 clamp(f32 x,f32 a,f32 b){return min(max(x,a),b);} inline f32 saturate(f32 x){return clamp(x,0.f,1.f);}
inline f32 exp(f32 x){return expf(x);} inline f32 log2(f32 x){return log2f(x);} inline f32 sqrt(f32 x){return sqrtf(x);} inline f32 pow(f32 a,f32 b){return powf(a,b);} inline f32 fract(f32 x){return x-floorf(x);}
inline f32 smoothstep(f32 a,f32 b,f32 x){f32 t=saturate((x-a)/(b-a));return t*t*(3.f-2.f*t);}
inline f32 mix(f32 a,f32 b,f32 t){return a*(1.f-t)+b*t;} inline vec3<f32> mix(vec3<f32> a,vec3<f32> b,f32 t){return a*(1.f-t)+b*t;}
inline f32 dot(vec2<f32> a,vec2<f32> b){return a.x*b.x+a.y*b.y;} inline f32 dot(vec3<f32> a,vec3<f32> b){return a.x*b.x+a.y*b.y+a.z*b.z;}
inline f32 dot(vec4<f32> a,vec4<f32> b){return a.x*b.x+a.y*b.y+a.z*b.z+a.w*b.w;}
template<class V> f32 length(V a){return sqrtf(dot(a,a));} template<class V> f32 distance(V a,V b){return length(a-b);}
template<class T> T select(T no,T yes,bool c){return c?yes:no;}
struct sampler { bool repeats; };
struct Image { const f32* level[14]; int side, levels; };  // four channels, square or cubic
struct texture_2d { Image i; }; struct texture_3d { Image i; };
inline int wrap(int k,int n,bool rep){ if(rep){k%=n;return k<0?k+n:k;} return k<0?0:(k>=n?n-1:k); }
inline vec4<f32> tap(const f32* p){return {p[0],p[1],p[2],p[3]};}
inline vec4<f32> at_level(const texture_2d&t,bool rep,vec2<f32> uv,int l){
  int n=t.i.side>>l; const f32*d=t.i.level[l]; f32 x=uv.x*n-.5f,y=uv.y*n-.5f; int i=(int)floorf(x),j=(int)floorf(y); f32 fx=x-i,fy=y-j;
  int i0=wrap(i,n,rep),i1=wrap(i+1,n,rep),j0=wrap(j,n,rep),j1=wrap(j+1,n,rep);
  auto T=[&](int a,int b){return tap(d+4*((size_t)b*n+a));};
  return (T(i0,j0)*(1-fx)+T(i1,j0)*fx)*(1-fy)+(T(i0,j1)*(1-fx)+T(i1,j1)*fx)*fy; }
inline vec4<f32> at_level(const texture_3d&t,bool rep,vec3<f32> uv,int l){
  int n=t.i.side>>l; const f32*d=t.i.level[l]; f32 x=uv.x*n-.5f,y=uv.y*n-.5f,z=uv.z*n-.5f; int i=(int)floorf(x),j=(int)floorf(y),k=(int)floorf(z); f32 fx=x-i,fy=y-j,fz=z-k;
  int i0=wrap(i,n,rep),i1=wrap(i+1,n,rep),j0=wrap(j,n,rep),j1=wrap(j+1,n,rep),k0=wrap(k,n,rep),k1=wrap(k+1,n,rep);
  auto T=[&](int a,int b,int c){return tap(d+4*(((size_t)c*n+b)*n+a));};
  auto P=[&](int c){return (T(i0,j0,c)*(1-fx)+T(i1,j0,c)*fx)*(1-fy)+(T(i0,j1,c)*(1-fx)+T(i1,j1,c)*fx)*fy;};
  return P(k0)*(1-fz)+P(k1)*fz; }
template<class T,class V> vec4<f32> textureSampleLevel(const T&t,sampler s,V uv,f32 lod){
  f32 l=clamp(lod,0.f,f32(t.i.levels-1)); int a=(int)l; f32 f=l-a; vec4<f32> v=at_level(t,s.repeats,uv,a); return f>0.f?v*(1-f)+at_level(t,s.repeats,uv,a+1)*f:v; }
static const f32 NO_SURFACE = 1.0e7;
struct Ray { vec3<f32> origin_view, eye, direction; };
struct Weather { f32 view_from_clip[4][4]; }; static Weather weather;
"""
# Extinction per metre at points, by the shader's own functions.
PROBE = r"""
}
using namespace wgsl;
extern "C" {
int sea_size() { return sizeof(Sea); }
void bind(int which, const float* const* levels, int side, int count) {
  Image i; i.side = side; i.levels = count; for (int l = 0; l < count; l++) i.level[l] = levels[l];
  repeating.repeats = true; clamped.repeats = false;
  Image* const images[] = {&heads.i, &wisp_noise.i, &cloud_map.i, &ring_tops.i, &ring_deck.i, &ring_extra.i, &island_outline.i};
  *images[which] = i; }
void set_sea(const float* values) { sea = *reinterpret_cast<const Sea*>(values); }
void cloud_at(long n, const float* points, float* extinction) {
  #pragma omp parallel for schedule(dynamic, 1024) num_threads(4)
  for (long i = 0; i < n; i++) { vec3<f32> p(points[3*i], points[3*i+1], points[3*i+2]);
    Ground g = ground_at(p, 1.0); Slab s = slab_at(p.xz_(), g.extra, 1.0); Body b = body_at(p, g, s, 1.0, 0.0, 1.0);
    extinction[i] = b.rho * mix(sea.density.x, sea.density.y, b.deck); } }
}
"""


def cpp_of(source):
    """The shader rewritten line by line as C++, up to the fragment stage, which needs a GPU."""
    code = re.sub(r"//[^\n]*", "", source)
    code = re.sub(r"import .*?;", "", code, count=1, flags=re.S)
    code = code[:code.index("fn sea_jitter")]
    code = re.sub(r"@group\(1\) @binding\(\d+\) var<uniform> (\w+): (\w+);", r"static \2 \1;", code)
    code = re.sub(r"@group\(1\) @binding\(\d+\) var (\w+): (texture_\dd|sampler)(?:<f32>)?;", r"static \2 \1;", code)
    code = re.sub(r"\btexture_(\dd)<f32>", r"texture_\1", code)
    code = re.sub(r"\.(xyz|rgb|xz|xy|zw)\b", r".\1_()", code)
    code = re.sub(r"const (\w+): ([\w<>]+) =", r"static const \2 \1 =", code)
    code = re.sub(r"array<f32, 9>", "Arr<f32, 9>", code)
    def struct_of(m):
        return f"struct {m[1]} {{" + re.sub(r"(\w+): ([\w<>]+),", r"\2 \1;", m[2]) + "};"
    code = re.sub(r"^struct (\w+) \{(.*?)^\}", struct_of, code, flags=re.S | re.M)
    heads = []
    def function(m):
        given = ", ".join(f"{t} {n}" for n, t in re.findall(r"(\w+): ([\w<>]+)", m[2]))
        heads.append(f"static {m[3]} {m[1]}({given});")
        return f"static {m[3]} {m[1]}({given}) {{"
    code = re.sub(r"^fn (\w+)\((.*?)\) -> ([\w<>]+) \{", function, code, flags=re.S | re.M)
    code = re.sub(r"\bif (.*?) \{", r"if (\1) {", code)
    code = re.sub(r"\blet (\w+) =", r"const auto \1 =", code)
    code = re.sub(r"\bvar (\w+) =", r"auto \1 =", code)
    code = re.sub(r",(\s*\))", r"\1", code)
    first = code.index("static f32 falling(")
    return code[:first] + "\n".join(heads) + "\n" + code[first:]


def floats(values):
    return values.ctypes.data_as(ctypes.POINTER(ctypes.c_float))


class CloudsOnTheCpu:
    """The committed shader, compiled for the CPU and given the baked maps."""

    def __init__(self, folder):
        source, built = Path(folder) / "sea.cpp", Path(folder) / "sea.so"
        source.write_text(WGSL + cpp_of(SHADER.read_text()) + PROBE)
        subprocess.run(["g++", "-std=c++20", "-O2", "-march=native", "-fsingle-precision-constant", "-fopenmp", "-shared",
                        "-fPIC", "-w", str(source), "-o", str(built)], check=True)
        self.code = ctypes.CDLL(str(built))
        billows = np.fromfile(TREE / "assets/art/home/billows.rgba8", FULL_BYTE).reshape(128, 128, 128, 4) / 255.0
        maps = [[level / (255.0 if kind is FULL_BYTE else 1.0) for level in levels_of(name, kind)] for name, kind in MAPS]
        maps.insert(1, [billows])
        self.kept = [[np.ascontiguousarray(level, np.float32) for level in levels] for levels in maps]
        for binding, levels in enumerate(self.kept):
            pointers = (ctypes.POINTER(ctypes.c_float) * len(levels))(*map(floats, levels))
            self.code.bind(binding, pointers, levels[0].shape[-2], len(levels))

    def set_weather(self, storm, drift_m=(0.0, 0.0), turn=0.0):
        """The shape of the clouds as `Weather::at` in sea.rs gives it. Their light plays no part here."""
        ease = lambda low, high: (lambda t: t * t * (3 - 2 * t))(np.clip((storm - low) / (high - low), 0, 1))
        closed = ease(0.1, 1.0)
        keys = np.maximum(1 - np.abs(3 * storm - np.arange(4)), 0)
        shape = [*drift_m, np.cos(turn), np.sin(turn), *keys, 0, 30 + 95 * ease(0, 1), 1 + 0.45 * storm, storm,
                 0.12 + 0.05 * storm, 0.03 + 0.04 * closed, 0.006 * ease(0.45, 1), closed, 7600 + 11000 * closed, 0, 1, 0]
        values = np.zeros(self.code.sea_size() // 4, np.float32)
        values[-len(shape):] = shape
        self.code.set_sea(floats(values))

    def cloud_at(self, points):
        points = np.ascontiguousarray(points.reshape(-1, 3), np.float32)
        found = np.empty(len(points), np.float32)
        self.code.cloud_at(ctypes.c_long(len(points)), floats(points), floats(found))
        return found


def camera_limits():
    """Home's camera from its own code: how far off, how low and how steep it looks, and round which places."""
    layout = (TREE / "crates/aetherfall/src/home/layout.rs").read_text()
    table = (TREE / "data/home/table.ron").read_text()
    number = lambda pattern: float(re.search(pattern, layout)[1].replace("_", ""))
    corners = re.search(r"\bbounds_m: \(\((-?\d+), (-?\d+)\), \((-?\d+), (-?\d+)\)\)", table)
    return (number(r"MAX_TABLE_ZOOM_M: \w+ = ([\d_.]+)"), number(r"min_pitch = ([\d.]+)_f32\.to_radians"),
            number(r"max_pitch = ([\d.]+)_f32\.to_radians"), np.array(corners.groups(), float).reshape(2, 2))


class CloudMapsTest(unittest.TestCase):
    def test_the_maps_bake_again_byte_for_byte(self):
        for name, data in bake.bake_clouds().items():
            with self.subTest(name=name):
                self.assertTrue((bake.FOLDER / name).read_bytes() == data, f"{name} differs from its bake")

    def test_every_map_has_its_mips_down_to_one_texel(self):
        for name, kind, side in (("heads.ktx2", FULL_BYTE, 128), ("cloud_map.ktx2", FULL_HALF, 1024),
                                 ("tops.ktx2", FULL_HALF, 1024), ("deck.ktx2", FULL_HALF, 1024),
                                 ("extra.ktx2", FULL_BYTE, 1024)):
            levels = levels_of(name, kind)
            with self.subTest(name=name):
                self.assertEqual([level.shape[0] for level in levels], [side >> k for k in range(side.bit_length())])
                np.testing.assert_allclose(levels[-1].reshape(4), levels[0].reshape(-1, 4).mean(axis=0), atol=1.0)

    def test_no_tower_stands_near_the_city_in_any_storm(self):
        for level, tops in enumerate(levels_of("tops.ktx2", FULL_HALF)[:2]):
            texel = 2 * bake.RING_HALF_M / tops.shape[0]
            span = (np.arange(tops.shape[0]) + 0.5) * texel - bake.RING_HALF_M
            nearest = np.hypot(span, span[:, None])[tops.max(axis=-1) > 0].min()
            with self.subTest(mip=level):
                self.assertGreater(nearest, CLEAR_M)

    def test_the_seas_tops_keep_their_slope_limit(self):
        # What stands under a metre counts as a gap, so a cloud's foot is a step of two metres at most. The hops
        # keep sixteen metres of room for the heads, and that covers it.
        tops = np.maximum(levels_of("cloud_map.ktx2", FULL_HALF)[0][..., 0], 2.0)
        # Half floats hold these heights to a quarter of a metre, which two neighbours can miss both ways.
        self.assertLess(steepest(tops, bake.FIELD_TEXEL_M, wraps=True), bake.FIELD_STEEPEST + 0.25 / bake.FIELD_TEXEL_M)

    def test_the_towers_keep_their_slope_limit(self):
        tops = np.maximum(levels_of("tops.ktx2", FULL_HALF)[0], 0.0)
        for storm in range(4):
            with self.subTest(storm=bake.STORM_KEYS[storm]):
                self.assertLess(steepest(tops[..., storm], bake.RING_TEXEL_M, wraps=False),
                                bake.TOWER_STEEPEST + 1.0 / bake.RING_TEXEL_M)

    def test_the_upper_clouds_cover_keeps_its_slope_limit(self):
        deck = levels_of("deck.ktx2", FULL_HALF)[0]
        for storm in range(4):
            with self.subTest(storm=bake.STORM_KEYS[storm]):
                self.assertLess(steepest(deck[..., storm], bake.RING_TEXEL_M, wraps=False),
                                bake.DECK_STEEPEST + 0.001 / bake.RING_TEXEL_M)


@unittest.skipUnless(shutil.which("g++"), "needs g++ to run the shader on the CPU")
class ClearSightTest(unittest.TestCase):
    STORMS = (0.0, 0.5, 1.0)
    NO_CLOUD = 1.0e-4  # per metre: a kilometre of it takes a tenth

    @classmethod
    def setUpClass(cls):
        with tempfile.TemporaryDirectory() as folder:
            cls.clouds = CloudsOnTheCpu(folder)

    def any_weather(self, storm, random):
        self.clouds.set_weather(storm, random.uniform(0, 6144, 2), random.uniform(0, 2 * np.pi))

    def test_no_cloud_stands_between_the_camera_and_what_it_looks_at(self):
        farthest, lowest, steepest_look, places = camera_limits()
        random = np.random.default_rng(3)
        looks = 1500
        for storm in self.STORMS:
            for _ in range(4):
                focus = random.uniform(places[0], places[1], (looks, 2))
                focus[::2] = np.where(random.random((looks // 2, 2)) < 0.5, places[0], places[1])
                pitch = np.radians(random.uniform(lowest, steepest_look, looks))
                pitch[::3] = np.radians(lowest)
                yaw = random.uniform(0, 2 * np.pi, looks)
                back = np.stack([np.cos(pitch) * np.sin(yaw), np.sin(pitch), np.cos(pitch) * np.cos(yaw)], -1)
                along = np.linspace(0, farthest, 121)[:, None, None]
                self.any_weather(storm, random)
                found = self.clouds.cloud_at(np.stack([focus[:, 0], 0 * pitch, focus[:, 1]], -1) + back * along)
                with self.subTest(storm=storm):
                    self.assertEqual((found > self.NO_CLOUD).sum(), 0)

    def test_no_cloud_stands_on_the_lowest_lines_of_sight_in_any_direction(self):
        farthest, lowest, _, places = camera_limits()
        half = np.abs(places).max(axis=0)
        reach = half.max() + farthest * np.cos(np.radians(lowest)) + 100
        span = np.arange(-reach, reach, 25.0)
        east, south = np.meshgrid(span, span)
        out = np.hypot(np.maximum(np.abs(east) - half[0], 0), np.maximum(np.abs(south) - half[1], 0))
        seen = (out > 0) & (out < farthest * np.cos(np.radians(lowest)))
        line = np.stack([east, out * np.tan(np.radians(lowest)), south], -1)[seen]
        random = np.random.default_rng(7)
        for storm in self.STORMS:
            for _ in range(4):
                self.any_weather(storm, random)
                with self.subTest(storm=storm):
                    self.assertEqual((self.clouds.cloud_at(line) > self.NO_CLOUD).sum(), 0)

    def test_the_upper_cloud_stays_well_over_every_camera(self):
        farthest, _, steepest_look, places = camera_limits()
        half = np.abs(places).max(axis=0)
        random = np.random.default_rng(5)
        pitch = np.radians(np.arange(steepest_look, 30, -4.0))
        yaw = np.radians(np.arange(0, 360, 5.0))
        pitch, yaw, side, end = np.meshgrid(pitch, yaw, (-1, 1), (-1, 1))
        eye = np.stack([side * half[0] + farthest * np.cos(pitch) * np.sin(yaw), farthest * np.sin(pitch),
                        end * half[1] + farthest * np.cos(pitch) * np.cos(yaw)], -1).reshape(-1, 1, 3)
        over = eye + np.array([0, 1, 0]) * np.arange(0, 101, 20.0)[:, None]
        for storm in self.STORMS:
            for _ in range(4):
                self.any_weather(storm, random)
                with self.subTest(storm=storm):
                    self.assertEqual((self.clouds.cloud_at(over) > self.NO_CLOUD).sum(), 0)

    def test_the_sea_lies_under_the_walkways_camera_for_ten_minutes(self):
        east, down, south = np.meshgrid(np.arange(-150, 151, 6.0), np.arange(-84, -56, 1.0), np.arange(-150, 151, 6.0))
        near = np.hypot(east, south) < 150
        points = np.stack([east[near] - 36.98, down[near], south[near] + 457.72], -1)
        for storm in self.STORMS:
            wind = 1 + 1.4 * storm
            for minute in range(11):
                blown = 60 * minute * wind
                self.clouds.set_weather(storm, (3.5 * blown, -1.3 * blown), 1.6 / 4000 * blown)
                cloud = self.clouds.cloud_at(points) > 0.002
                with self.subTest(storm=storm, minute=minute):
                    self.assertLessEqual(points[cloud, 1].max(initial=-999), -72)


class OutlineTest(unittest.TestCase):
    def test_a_slab_gives_its_own_outline_at_the_heights_it_reaches(self):
        with tempfile.TemporaryDirectory() as folder:
            city = Path(folder)
            (city / "release-2c4e6706").mkdir()
            (city / "modules/distance").mkdir(parents=True)
            part = {"id": "slab", "translation": [100.0, -60.0, 0.0]}
            (city / bake.REGISTER).write_text(json.dumps({"parts": [part]}))
            corners = [(x, 10.0, z) for x, z in ((-50, -100), (50, -100), (50, 100), (-50, 100))]
            (city / "modules/distance/slab.glb").write_bytes(glb(corners, [(0, 1, 2), (0, 2, 3)]))
            metres = bake.outline(city)
        self.assertEqual(metres.shape, (1024, 1024, 4))

        def at(east, south):
            return metres[int((south + 2048) / 4), int((east + 2048) / 4)]

        # The slab lies at -50 m: above the plane at -105 and under the one at 2.
        np.testing.assert_allclose(at(100, 0)[:2], (-100, -100), atol=6)
        np.testing.assert_allclose(at(300, 0)[0], 100, atol=6)
        self.assertGreater(at(100, 0)[2], 1000)


if __name__ == "__main__":
    unittest.main()

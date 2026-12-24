"""The cloud sea's maps: baked again byte for byte, clear round the city, and never steeper than the shader's hops
through them allow. And the clouds themselves, by the shaders' own code on the CPU: none of the sea stands between
Home's camera and what it looks at, far cloud fades into the very sky behind it, and the older clouds' mean covers stay
the means of their densities."""
import ctypes
import functools
import json
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
from types import SimpleNamespace
import unittest

import numpy as np

import bake_cloud_sea as bake

FULL_HALF, FULL_BYTE = "<f2", np.uint8
CLEAR_M = 2860.0  # no tower stands nearer to the island's middle
TREE = Path(__file__).resolve().parents[1]
SHADER = TREE / "assets/shaders/home_cloud_sea.wesl"
SKY_SHADER = TREE / "assets/shaders/home_clear_sky.wesl"
OLDER_SHADER = TREE / "assets/shaders/home_weather.wesl"
SEA = TREE / "crates/aetherfall/src/home/art/weather/sea.rs"
NO_COMPILER = "g++ is not on the PATH: install a C++ compiler, these tests run the committed shaders with it."
# The maps in the order of the shader's bindings.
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
inline vec2<f32> floor(vec2<f32> a){return {floorf(a.x),floorf(a.y)};} inline vec3<f32> floor(vec3<f32> a){return {floorf(a.x),floorf(a.y),floorf(a.z)};}
inline vec3<f32>& operator/=(vec3<f32>&a,f32 b){a=a/b;return a;}
template<class T,int N> struct Arr { T v[N]; template<class... A> Arr(A... a):v{T(a)...}{} T operator[](int i)const{return v[i];} };
inline f32 min(f32 a,f32 b){return a<b?a:b;} inline f32 max(f32 a,f32 b){return a>b?a:b;}
inline f32 abs(f32 a){return std::fabs(a);} inline vec2<f32> abs(vec2<f32> a){return {abs(a.x),abs(a.y)};}
inline vec3<f32> abs(vec3<f32> a){return {abs(a.x),abs(a.y),abs(a.z)};}
inline vec2<f32> max(vec2<f32> a,vec2<f32> b){return {max(a.x,b.x),max(a.y,b.y)};}
inline f32 clamp(f32 x,f32 a,f32 b){return min(max(x,a),b);} inline f32 saturate(f32 x){return clamp(x,0.f,1.f);}
inline f32 exp(f32 x){return expf(x);} inline f32 log2(f32 x){return log2f(x);} inline f32 sqrt(f32 x){return sqrtf(x);} inline f32 pow(f32 a,f32 b){return powf(a,b);} inline f32 fract(f32 x){return x-floorf(x);}
inline f32 smoothstep(f32 a,f32 b,f32 x){f32 t=saturate((x-a)/(b-a));return t*t*(3.f-2.f*t);}
inline f32 mix(f32 a,f32 b,f32 t){return a*(1.f-t)+b*t;} inline vec3<f32> mix(vec3<f32> a,vec3<f32> b,f32 t){return a*(1.f-t)+b*t;}
inline f32 atan2(f32 a,f32 b){return atan2f(a,b);} inline f32 floor(f32 a){return floorf(a);} inline f32 dot(vec2<f32> a,vec2<f32> b){return a.x*b.x+a.y*b.y;} inline f32 dot(vec3<f32> a,vec3<f32> b){return a.x*b.x+a.y*b.y+a.z*b.z;}
inline f32 dot(vec4<f32> a,vec4<f32> b){return a.x*b.x+a.y*b.y+a.z*b.z+a.w*b.w;}
template<class V> f32 length(V a){return sqrtf(dot(a,a));} template<class V> f32 distance(V a,V b){return length(a-b);}
inline vec3<f32> cross(vec3<f32> a,vec3<f32> b){return {a.y*b.z-a.z*b.y,a.z*b.x-a.x*b.z,a.x*b.y-a.y*b.x};} inline vec3<f32> normalize(vec3<f32> a){return a/length(a);} inline vec2<f32> normalize(vec2<f32> a){return a*(1.f/length(a));}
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
struct Weather { f32 view_from_clip[4][4]; vec4<f32> light; }; static Weather weather;
"""
# Extinction per metre at points, and colours along rays, by the shaders' own functions.
PROBE = r"""
}
using namespace wgsl;
extern "C" {
int sea_size() { return sizeof(Sea); }
void bind(int which, const float* const* levels, int side, int count) {
  Image i; i.side = side; i.levels = count; for (int l = 0; l < count; l++) i.level[l] = levels[l];
  repeating.repeats = true; clamped.repeats = false;
  Image* const images[] = {&heads.i, &cloud_map.i, &ring_tops.i, &ring_deck.i, &ring_extra.i, &island_outline.i};
  *images[which] = i; }
void set_sea(const float* values) { sea = *reinterpret_cast<const Sea*>(values); }
void cloud_at(long n, const float* points, float* extinction) {
  #pragma omp parallel for schedule(dynamic, 1024) num_threads(4)
  for (long i = 0; i < n; i++) { vec3<f32> p(points[3*i], points[3*i+1], points[3*i+2]);
    Ground g = ground_at(p, 1.0); Slab s = slab_at(p.xz_(), g.extra, 1.0); Body b = body_at(p, g, s, 1.0, 0.0, 1.0);
    extinction[i] = b.rho * mix(sea.density.x, sea.density.y, b.deck); } }
static f32 fog_over(vec3<f32> p, FogGround ground) { return fog_at(p, ground, fog_top(p, ground, 0.f) - p.y); }
static f32 fog_here(vec3<f32> p) { return knows_the_island() ? fog_over(p, fog_ground(p.xz_())) : 0.f; }
void fog_at_all(long n, const float* points, float* extinction) {
  #pragma omp parallel for schedule(dynamic, 1024) num_threads(4)
  for (long i = 0; i < n; i++) extinction[i] = fog_here({points[3*i], points[3*i+1], points[3*i+2]}); }
// All that the march meets at a point: cloud, rain, veil and fog.
void weather_at(long n, const float* points, float* extinction) {
  cloud_at(n, points, extinction);
  #pragma omp parallel for schedule(dynamic, 1024) num_threads(4)
  for (long i = 0; i < n; i++) { vec3<f32> p(points[3*i], points[3*i+1], points[3*i+2]);
    Slab s = slab_at(p.xz_(), ground_at(p, 1.0).extra, 1.0);
    extinction[i] += rain_at(p, s, 1.0) + veil_at(p, 1.0) + fog_here(p); } }
// How far round a point the march takes the air to be clear of all but the veils, `t` metres from the eye.
void clear_round(long n, const float* points, float t, float* clear) {
  #pragma omp parallel for schedule(dynamic, 1024) num_threads(4)
  for (long i = 0; i < n; i++) { vec3<f32> p(points[3*i], points[3*i+1], points[3*i+2]);
    Ground g = ground_at(p, 1.0); Slab s = slab_at(p.xz_(), g.extra, 1.0);
    clear[i] = clamp(min(cloud_gap(p, g, s), fog_gap(p)), 0.f, sight_most(t)); } }
void thick_at(long n, const float* points, float* extinction) {
  cloud_at(n, points, extinction);
  for (long i = 0; i < n; i++) { vec3<f32> p(points[3*i], points[3*i+1], points[3*i+2]);
    extinction[i] += fog_here(p); } }
// What each ray lets through of what stands behind the clouds.
void sea_trans(long n, const float* eyes, const float* directions, const float* ends, float jitter, float* trans) {
  #pragma omp parallel for schedule(dynamic, 64) num_threads(4)
  for (long i = 0; i < n; i++) { const float *e = eyes + 3*i, *d = directions + 3*i;
    trans[i] = sea_along({vec3<f32>(0.f), {e[0], e[1], e[2]}, {d[0], d[1], d[2]}}, ends[i], jitter, 0.0004f).trans; } }
void sea_reaches(long n, const float* eyes, const float* directions, const float* ends, float* reaches) {
  for (long i = 0; i < n; i++) { const float *e = eyes + 3*i, *d = directions + 3*i;
    vec2<f32> reach = sea_reach({vec3<f32>(0.f), {e[0], e[1], e[2]}, {d[0], d[1], d[2]}}, ends[i]);
    reaches[2*i] = reach.x; reaches[2*i+1] = reach.y; } }
void fog_colours(long n, const float* points, float* colours) {
  #pragma omp parallel for schedule(dynamic, 1024) num_threads(4)
  for (long i = 0; i < n; i++) { vec3<f32> p(points[3*i], points[3*i+1], points[3*i+2]);
    vec3<f32> colour = fog_colour(p, fog_top(p, fog_ground(p.xz_()), 0.f) - p.y, 0.f, 0.f);
    for (int k = 0; k < 3; k++) colours[3*i+k] = colour[k]; } }
float fog_gap_at(float x, float y, float z) { return fog_gap({x, y, z}); }
int sky_size() { return sizeof(ClearSky); }
void set_sky(const float* values) { clear = *reinterpret_cast<const ClearSky*>(values); }
void sky_and_haze(long n, const float* rays, float pixel, float* sky, float* haze) {
  #pragma omp parallel for schedule(dynamic, 1024) num_threads(4)
  for (long i = 0; i < n; i++) { vec3<f32> ray(rays[3*i], rays[3*i+1], rays[3*i+2]);
    vec3<f32> behind = sky_along(ray, pixel), far = plain_sky(ray, sea.sun, sea.plain);
    for (int k = 0; k < 3; k++) { sky[3*i+k] = behind[k]; haze[3*i+k] = far[k]; } } }
void island_at(const float* painted, const float* from_eye, float* shown) {
  vec3<f32> colour = in_weather({painted[0], painted[1], painted[2]}, {from_eye[0], from_eye[1], from_eye[2]});
  for (int k = 0; k < 3; k++) shown[k] = colour[k]; }
}
"""
# The densities of the older clouds, marched and counted, `past` metres beyond the scene entry.
OLDER_PROBE = r"""
}
using namespace wgsl;
extern "C" {
void bind_billows(const float* texels) {
  billows.i.level[0] = texels; billows.i.side = 128; billows.i.levels = 1; periodic.repeats = true; }
void densities(int mist, long n, const float* points, const float* times, float past, float* marched, float* counted) {
  const auto march = mist ? marched_mist : marched_bank;
  #pragma omp parallel for num_threads(4)
  for (long i = 0; i < n; i++)
    marched[i] = march(vec3<f32>(points[3*i], points[3*i+1], points[3*i+2]), times[i], past, 0.f);
  *counted = (mist ? counted_mist : counted_bank)(points[1], past, 0.f); }
}
"""


def cpp_of(code):
    """WGSL rewritten line by line as C++."""
    code = re.sub(r"//[^\n]*", "", code)
    code = re.sub(r"@group\(\d\) @binding\(\d+\) var<uniform> (\w+): (\w+);", r"static \2 \1;", code)
    code = re.sub(r"@group\(\d\) @binding\(\d+\) var (\w+): (texture_\dd|sampler)(?:<f32>)?;", r"static \2 \1;", code)
    code = re.sub(r"\btexture_(\dd)<f32>", r"texture_\1", code)
    code = re.sub(r"\.(xyz|rgb|xz|xy|zw)\b", r".\1_()", code)
    code = re.sub(r"array<f32, (\d+)>", r"Arr<f32,\1>", code)
    code = re.sub(r"const (\w+): ([\w<>,]+) =", r"static const \2 \1 =", code)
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
    code = re.sub(r"\b(\d+)u\b", r"u32(\1)", code)
    whole_struct = re.compile(r"^struct .*?\};", re.S | re.M)
    return "\n".join(whole_struct.findall(code) + heads) + "\n" + whole_struct.sub("", code)


def in_the_shader(name):
    """The number the sea's shader gives the constant `name`."""
    return float(re.search(rf"const {name}: f32 = (-?[\d.]+);", SHADER.read_text())[1])


def sea_and_sky_cpp():
    """The sea's shader with the sky's, which it imports, each up to its fragment stage, which needs a GPU."""
    sky, sea = SKY_SHADER.read_text(), SHADER.read_text()
    both = sky[:sky.index("struct Surface")] + sea[:sea.index("fn sea_jitter")]
    return cpp_of(re.sub(r"^import .*?;", "", both, flags=re.S | re.M))


def older_cpp():
    """Of the older clouds' shader, the bank's and the mist's densities as their marches take them, and the densities
    their mean covers count."""
    def piece(pattern, function):
        return re.search(pattern, older_function(function), re.S)[1]

    source = OLDER_SHADER.read_text()
    constants = [line for line in re.findall(r"^const \w+: f32 = .*?;", source, re.M) if "NO_SURFACE" not in line]
    means = "".join(f"""fn counted_{name}(y: f32, t: f32, entry: f32) -> f32 {{
    return {piece(r"optical \+= (.*?) \* ds;", f"mean_{name}_cover")};
}}
""" for name in ("bank", "mist"))
    return cpp_of("\n".join(constants) + f"""
static texture_3d billows; static sampler periodic;
{older_function("noise")}
{older_function("bank_field")}
{older_function("bank_density")}
fn marched_bank(p: vec3<f32>, time: f32, t: f32, entry: f32) -> f32 {{
    {piece(r"(let fade = .*?;)", "cloud_bank")}
    return bank_density(p, time) * fade;
}}
fn marched_mist(p: vec3<f32>, time: f32, t: f32, entry: f32) -> f32 {{
    {piece(r"(let wind = .*?;)", "cliff_mist")}
    {piece(r"(let q = p - wind;.*?let rho = .*?;)", "cliff_mist")}
    return rho;
}}
{means}""")


def compiled(code, folder):
    source, built = Path(folder) / "shader.cpp", Path(folder) / "shader.so"
    source.write_text(code)
    subprocess.run(["g++", "-std=c++20", "-O2", "-march=native", "-fsingle-precision-constant", "-fopenmp", "-shared",
                    "-fPIC", "-w", str(source), "-o", str(built)], check=True)
    return ctypes.CDLL(str(built))


def floats(values):
    return values.ctypes.data_as(ctypes.POINTER(ctypes.c_float))


def billows():
    return np.fromfile(TREE / "assets/art/home/billows.rgba8", FULL_BYTE).reshape(128, 128, 128, 4) / 255.0


def smoothstep(low, high, x):
    share = min(max((x - low) / (high - low), 0.0), 1.0)
    return share * share * (3 - 2 * share)


class RustFloat(float):
    """A number with the method by which sea.rs takes the larger of two."""

    def max(self, other):
        return RustFloat(max(self, other))


def weather_at(storm, city_clouds=0.0):
    """`Weather::at` of sea.rs at `storm` with `city_clouds` over the city, by its own lines: their arithmetic reads as
    Python."""
    source = SEA.read_text()
    body = re.search(r"fn at\(storm: Storm, clouds: CityClouds\) -> Self \{(.*?)\n    \}\n", source, re.S)[1]
    names = {"storm": SimpleNamespace(share=lambda: storm), "clouds": SimpleNamespace(strength=city_clouds),
             "smoothstep": lambda *values: RustFloat(smoothstep(*values)),
             "CLOSED_OVER_THE_CITY": float(re.search(r"const CLOSED_OVER_THE_CITY: f32 = (.*?);", source)[1])}
    for name, value in re.findall(r"^ *(?:let )?(\w+)(?: =|:) (.*?)[,;]$", body, re.M):
        names[name] = eval(value, {}, names)
    return names


def ring_keys(storm):
    keys = float(re.search(r"let at = self\.storm \* ([\d.]+);", SEA.read_text())[1])
    return np.maximum(1 - np.abs(keys * storm - np.arange(4)), 0)


def blown(storm, seconds):
    """How far the wind of sea.rs has carried the sea, and turned the ring, in `seconds` of `storm`."""
    source = SEA.read_text()
    wind = re.search(r"const WIND_MPS: DVec2 = DVec2::new\((.*?), (.*?)\);", source).groups()
    turn = eval(re.search(r"const TURN_RADPS: f64 = (.*?);", source)[1])
    weighted = seconds * weather_at(storm)["wind"]
    return tuple(float(part) * weighted for part in wind), turn * weighted


def older_function(name):
    return re.search(rf"^(fn {name}\(.*?^\}})", OLDER_SHADER.read_text(), re.S | re.M)[1]


def written_in(function, pattern):
    """What `pattern` finds in the older shader's `function`, with a point's height written `y`."""
    return re.search(pattern, older_function(function).replace("p.y", "y"))[1]


class CloudsOnTheCpu:
    """The committed shaders of the sea and its sky, compiled for the CPU and given the baked maps."""

    def __init__(self, folder):
        self.code = compiled(WGSL + sea_and_sky_cpp() + PROBE, folder)
        maps = [[level / (255.0 if kind is FULL_BYTE else 1.0) for level in levels_of(name, kind)] for name, kind in MAPS]
        self.kept = [[np.ascontiguousarray(level, np.float32) for level in levels] for levels in maps]
        for binding, levels in enumerate(self.kept):
            pointers = (ctypes.POINTER(ctypes.c_float) * len(levels))(*map(floats, levels))
            self.code.bind(binding, pointers, levels[0].shape[-2], len(levels))

    def set_weather(self, storm, drift_m=(0.0, 0.0), turn=0.0, least_rain=0.0, seconds=0.0,
                    flash=(0.0, 0.0, 0.0, 1.0), flash_rgb=(0.0, 0.0, 0.0, 0.0), city_clouds=0.0):
        """The shape of the clouds as `Weather` in sea.rs gives it. Their light plays no part here. A `least_rain` too
        thin to see makes the march hop as it does in rain, only through air it has seen. `flash` and `flash_rgb`
        are the lightning in the fog, as the shader's struct Sea says."""
        weather = weather_at(storm, city_clouds)
        shape = [*drift_m, np.cos(turn), np.sin(turn), *ring_keys(storm),
                 seconds, weather["cover_m"], weather["tall"], weather["storm"],
                 weather["sea_extinction"], weather["deck_extinction"], max(weather["rain_extinction"], least_rain), weather["closed"],
                 weather["haze_m"], 0, 1, 0, *flash, *flash_rgb]
        values = np.zeros(self.code.sea_size() // 4, np.float32)
        values[-len(shape):] = shape
        self.code.set_sea(floats(values))

    def cloud_at(self, points):
        return self.extinction(self.code.cloud_at, points)

    def fog_at(self, points):
        return self.extinction(self.code.fog_at_all, points)

    def weather_at(self, points):
        return self.extinction(self.code.weather_at, points)

    def sea_reaches(self, eyes, directions, ends):
        """From where to where the march of each ray goes."""
        given = [np.ascontiguousarray(values, np.float32) for values in (eyes, directions, ends)]
        found = np.empty((len(ends), 2), np.float32)
        self.code.sea_reaches(ctypes.c_long(len(ends)), *map(floats, given), floats(found))
        return found

    def clear_round(self, points, far):
        """How far round each point the march, `far` metres from the eye, takes the air to be clear."""
        points = np.ascontiguousarray(points, np.float32)
        found = np.empty(len(points), np.float32)
        self.code.clear_round(ctypes.c_long(len(points)), floats(points), ctypes.c_float(far), floats(found))
        return found

    def thick_at(self, points):
        """The clouds and the fog at the points."""
        return self.extinction(self.code.thick_at, points)

    def sea_trans(self, eyes, directions, ends, jitter):
        """What each ray lets through of what stands behind the clouds."""
        given = [np.ascontiguousarray(values, np.float32) for values in (eyes, directions, ends)]
        found = np.empty(len(ends), np.float32)
        self.code.sea_trans(ctypes.c_long(len(ends)), *map(floats, given), ctypes.c_float(jitter), floats(found))
        return found

    @staticmethod
    def extinction(probe, points):
        points = np.ascontiguousarray(points.reshape(-1, 3), np.float32)
        found = np.empty(len(points), np.float32)
        probe(ctypes.c_long(len(points)), floats(points), floats(found))
        return found

    def fog_colours(self, points):
        """The fog's own colour at each point, out of the island's shadow."""
        points = np.ascontiguousarray(points, np.float32)
        found = np.empty((len(points), 3), np.float32)
        self.code.fog_colours(ctypes.c_long(len(points)), floats(points), floats(found))
        return found

    def fog_gap_at(self, point):
        """How far off the next fog can be."""
        self.code.fog_gap_at.restype = ctypes.c_float
        return self.code.fog_gap_at(*map(ctypes.c_float, point))


    def set_sky(self, sun, plain, halo=(0, 0, 0), stars=0.0, deep=(0, 0, 0), land=(1, 1, 1), haze_m=1e30):
        """The sky and the haze under one `sun` (its direction and the overcast's share) with the nine colours `plain`;
        in the sky no disc, no Scar and no high cloud. Islands get `land` times the light they are painted in, and air
        that takes 63 percent of a colour in `haze_m`."""
        plain = np.pad(plain, ((0, 0), (0, 1)))
        blank = np.zeros((2, 4))
        sky = np.concatenate([[sun], plain, [[*halo, 0]], blank, [[*deep, 0]], [[stars, 0, 0, 0]],
                              [[*land, 0]], [[haze_m, 0, 0, 0]]]).astype(np.float32)
        assert sky.nbytes == self.code.sky_size(), "`ClearSky` has other fields"
        self.code.set_sky(floats(np.ascontiguousarray(sky)))
        sea = np.zeros(self.code.sea_size() // 4, np.float32)
        sea[:4] = sun
        # `Sea` has its sun, four lights and then the plain sky.
        sea[20:56] = plain.ravel()
        self.code.set_sea(floats(sea))

    def sky_and_haze(self, rays, pixel=0.001):
        """Along `rays`, what stands behind every cloud and what distance turns a cloud into."""
        flat = np.ascontiguousarray(rays.reshape(-1, 3), np.float32)
        sky, haze = np.empty_like(flat), np.empty_like(flat)
        self.code.sky_and_haze(ctypes.c_long(len(flat)), floats(flat), ctypes.c_float(pixel), floats(sky), floats(haze))
        return sky.reshape(rays.shape), haze.reshape(rays.shape)


    def island_at(self, painted, from_eye):
        """The colour of an island painted `painted` that stands `from_eye` metres from the eye."""
        shown = np.empty(3, np.float32)
        self.code.island_at(*(floats(np.asarray(a, np.float32)) for a in (painted, from_eye)), floats(shown))
        return shown


class OlderCloudsOnTheCpu:
    """The bank and the mist of the committed older shader, compiled for the CPU and given their noise."""

    def __init__(self, folder):
        self.code = compiled(WGSL + older_cpp() + OLDER_PROBE, folder)
        self.noise = np.ascontiguousarray(billows(), np.float32)
        self.code.bind_billows(floats(self.noise))

    def densities(self, cloud, height, past):
        """At `height`, `past` metres beyond the ray's scene entry: the mean of the density the march of `cloud`
        takes, over places all round the city and ten minutes of wind, and the density its mean cover counts."""
        random = np.random.default_rng(11)
        points = np.empty((200_000, 3), np.float32)
        points[:, 0], points[:, 2] = random.uniform(-3000, 3000, (2, len(points)))
        points[:, 1] = height
        times = np.ascontiguousarray(random.uniform(0, 600, len(points)), np.float32)
        found = np.empty(len(points), np.float32)
        counted = np.empty(1, np.float32)
        self.code.densities(int(cloud == "mist"), ctypes.c_long(len(points)), floats(points), floats(times),
                            ctypes.c_float(past), floats(found), floats(counted))
        return float(found.mean()), float(counted[0])


@functools.cache
def sea_on_the_cpu():
    with tempfile.TemporaryDirectory() as folder:
        return CloudsOnTheCpu(folder)


@functools.cache
def older_clouds_on_the_cpu():
    with tempfile.TemporaryDirectory() as folder:
        return OlderCloudsOnTheCpu(folder)


def require_compiler(test):
    if not shutil.which("g++"):
        test.fail(NO_COMPILER)


# The Watch Stair looks from 360 metres. From beyond this distance, with the wheel, its lowest lines of sight run
# through the clouds of the ring in a full storm.
WATCH_FARTHEST_M = 1600.0


def camera_limits():
    """Home's camera from its own code: how low and how steep it looks, and how far off from which places, with the
    Table's view and with the Watch Stair's."""
    layout = (TREE / "crates/aetherfall/src/home/layout.rs").read_text()
    table = (TREE / "data/home/table.ron").read_text()
    number = lambda pattern: float(re.search(pattern, layout)[1].replace("_", ""))
    def places(name):
        corners = re.search(rf"\b{name}: \(\((-?\d+), (-?\d+)\), \((-?\d+), (-?\d+)\)\)", table)
        return np.array(corners.groups(), float).reshape(2, 2)
    views = {"table": (number(r"MAX_TABLE_ZOOM_M: \w+ = ([\d_.]+)"), places("bounds_m")),
             "watch stair": (WATCH_FARTHEST_M, places("watch_bounds_m"))}
    return (number(r"min_pitch = ([\d.]+)_f32\.to_radians"), number(r"max_pitch = ([\d.]+)_f32\.to_radians"), views)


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


class ClearSightTest(unittest.TestCase):
    WEATHERS = ((0.0, 0.0), (0.0, 1.0), (0.5, 0.0), (1.0, 0.0))  # storm, clouds over the city
    NO_CLOUD = 1.0e-4  # per metre: a kilometre of it takes a tenth

    def setUp(self):
        require_compiler(self)
        self.clouds = sea_on_the_cpu()

    def any_weather(self, storm, city_clouds, random):
        self.clouds.set_weather(storm, random.uniform(0, 6144, 2), random.uniform(0, 2 * np.pi), city_clouds=city_clouds)

    def in_every_weather(self, points, seed, what):
        """Asserts that no cloud stands at `points`, whatever the weather and wherever the wind has brought the clouds."""
        random = np.random.default_rng(seed)
        for storm, city_clouds in self.WEATHERS:
            for _ in range(4):
                self.any_weather(storm, city_clouds, random)
                with self.subTest(what=what, storm=storm, city_clouds=city_clouds):
                    self.assertEqual((self.clouds.cloud_at(points) > self.NO_CLOUD).sum(), 0)

    def test_no_cloud_stands_between_the_camera_and_what_it_looks_at(self):
        lowest, steepest_look, views = camera_limits()
        random = np.random.default_rng(3)
        looks = 4000
        for view, (farthest, places) in views.items():
            focus = random.uniform(places[0], places[1], (looks, 2))
            focus[::2] = np.where(random.random((looks // 2, 2)) < 0.5, places[0], places[1])
            pitch = np.radians(random.uniform(lowest, steepest_look, looks))
            pitch[::3] = np.radians(lowest)
            yaw = random.uniform(0, 2 * np.pi, looks)
            back = np.stack([np.cos(pitch) * np.sin(yaw), np.sin(pitch), np.cos(pitch) * np.cos(yaw)], -1)
            along = np.linspace(0, farthest, 121)[:, None, None]
            self.in_every_weather(np.stack([focus[:, 0], 0 * pitch, focus[:, 1]], -1) + back * along, 3, view)

    def test_no_cloud_stands_on_the_lowest_lines_of_sight_in_any_direction(self):
        lowest, _, views = camera_limits()
        for view, (farthest, places) in views.items():
            reach = farthest * np.cos(np.radians(lowest))
            east, south = np.meshgrid(*(np.arange(low - reach, high + reach, 25.0) for low, high in places.T))
            out = np.hypot(*(np.maximum(np.maximum(low - at, at - high), 0)
                             for at, (low, high) in zip((east, south), places.T)))
            seen = (out > 0) & (out < reach)
            line = np.stack([east, out * np.tan(np.radians(lowest)), south], -1)[seen]
            self.in_every_weather(line, 7, view)

    def test_the_upper_cloud_stays_well_over_every_camera(self):
        _, steepest_look, views = camera_limits()
        for view, (farthest, places) in views.items():
            pitch = np.radians(np.arange(steepest_look, 30, -4.0))
            yaw = np.radians(np.arange(0, 360, 5.0))
            pitch, yaw, east, south = np.meshgrid(pitch, yaw, *places.T)
            eye = np.stack([east + farthest * np.cos(pitch) * np.sin(yaw), farthest * np.sin(pitch),
                            south + farthest * np.cos(pitch) * np.cos(yaw)], -1).reshape(-1, 1, 3)
            self.in_every_weather(eye + np.array([0, 1, 0]) * np.arange(0, 101, 20.0)[:, None], 5, view)

    def test_the_sea_lies_under_the_walkways_camera_for_ten_minutes(self):
        east, down, south = np.meshgrid(np.arange(-150, 151, 6.0), np.arange(-84, -56, 1.0), np.arange(-150, 151, 6.0))
        near = np.hypot(east, south) < 150
        points = np.stack([east[near] - 36.98, down[near], south[near] + 457.72], -1)
        for storm, city_clouds in self.WEATHERS:
            for minute in range(11):
                self.clouds.set_weather(storm, *blown(storm, 60 * minute), city_clouds=city_clouds)
                cloud = self.clouds.cloud_at(points) > 0.002
                with self.subTest(storm=storm, city_clouds=city_clouds, minute=minute):
                    self.assertLessEqual(points[cloud, 1].max(initial=-999), -72)


class ReachTest(unittest.TestCase):
    """What the march leaves out of a ray holds no cloud, and a ray through clear air alone is not marched."""
    FAIR = (0.0, 0.3)
    NO_SURFACE = 1.0e7
    ALONG = np.linspace(0, 1, 201)[:, None]

    def setUp(self):
        require_compiler(self)
        self.clouds = sea_on_the_cpu()
        self.random = np.random.default_rng(13)

    def place(self, count, half_m, low, high):
        flat = self.random.uniform(-half_m, half_m, (count, 2))
        return np.stack([flat[:, 0], self.random.uniform(low, high, count), flat[:, 1]], -1)

    def rays(self, count=3000):
        """Rays from the city and from far outside, to surfaces near and far, to the sky and dead level."""
        eyes = np.concatenate([self.place(count, 900, 2, 900), self.place(count, 5000, -60, 1500)])
        ways = np.concatenate([self.place(count, 3500, -700, 700), self.place(count, 500, -20, 60)]) - eyes
        ends = np.linalg.norm(ways, axis=1)
        directions = ways / ends[:, None]
        directions[::50] = [0.6, 0.0, -0.8]
        ends[::7] = self.NO_SURFACE
        return eyes, directions, ends

    def assert_nothing_between(self, eyes, directions, begin, end):
        """Asserts that no weather stands on the rays `begin` to `end` metres from their eyes, down to the depth
        under which the sea is solid and no march ever goes."""
        there = end > begin + 0.01  # more than the rounding of a ray's length
        self.assertGreater(there.sum(), 500, "too few rays to say anything")
        along = begin[there] + (end - begin)[there] * self.ALONG
        points = eyes[there] + directions[there] * along[..., None]
        points = points[points[..., 1] > in_the_shader("SEA_LOWEST_M")]
        self.assertLess(self.clouds.weather_at(points).max(), 1.0e-6)

    def test_the_march_leaves_out_no_weather(self):
        eyes, directions, ends = self.rays()
        last = np.minimum(ends, in_the_shader("SEA_REACH_M"))
        for storm in self.FAIR:
            for _ in range(4):
                self.clouds.set_weather(storm, self.random.uniform(0, 6144, 2), self.random.uniform(0, 2 * np.pi))
                begin, end = self.clouds.sea_reaches(eyes, directions, ends).T
                nowhere = begin >= end
                with self.subTest(storm=storm):
                    self.assert_nothing_between(eyes, directions, 0 * last, np.where(nowhere, last, begin))
                    self.assert_nothing_between(eyes, directions, np.where(nowhere, last, end), last)

    def test_under_the_upper_cloud_of_a_storm_every_ray_is_marched_from_the_eye(self):
        eyes, directions, ends = self.rays()
        for storm in (0.6, 1.0):
            self.clouds.set_weather(storm)
            begin, _ = self.clouds.sea_reaches(eyes, directions, ends).T
            with self.subTest(storm=storm):
                self.assertEqual(begin.max(), 0)

    def test_in_fair_weather_the_cameras_look_at_the_city_is_not_marched(self):
        count = 2000
        city, ends = self.place(count, 400, 1, 60), self.random.uniform(40, 2000, count)
        lowest, steepest_look, _ = camera_limits()
        pitch, yaw = np.radians(self.random.uniform(lowest, steepest_look, count)), self.random.uniform(0, 2 * np.pi, count)
        back = np.stack([np.cos(pitch) * np.sin(yaw), np.sin(pitch), np.cos(pitch) * np.cos(yaw)], -1)
        for storm in self.FAIR:
            self.clouds.set_weather(storm)
            begin, end = self.clouds.sea_reaches(city + back * ends[:, None], -back, ends).T
            with self.subTest(storm=storm):
                self.assertEqual((begin < end).sum(), 0)

    def test_from_far_out_the_march_ends_where_the_clear_air_begins(self):
        self.clouds.set_weather(0.0)
        eye, city = np.array([[0.0, 510.0, 2500.0]]), np.array([[0.0, 1.0, 100.0]])
        way = city - eye
        end = np.linalg.norm(way, axis=1)
        marched = self.clouds.sea_reaches(eye, way / end, end)[0, 1]
        self.assertLess(marched, 0.2 * end[0])

    def test_a_look_down_at_the_sea_is_marched(self):
        self.clouds.set_weather(0.0)
        begin, end = self.clouds.sea_reaches(np.array([[0.0, 300.0, 900.0]]), np.array([[0.0, -0.6, 0.8]]),
                                             np.array([self.NO_SURFACE]))[0]
        self.assertGreater(end, begin + 100)


class HopTest(unittest.TestCase):
    """The long hops through fair weather leave out no cloud that the short hops, as in rain, find."""
    WITHOUT_RAIN = (0.0, 0.3, 0.42)  # at the last a storm's upper cloud stands, and its rain does not fall yet
    SKIN_M = 15.0  # what a look may take for clear right at a cloud, a step or two

    def setUp(self):
        require_compiler(self)
        self.clouds = sea_on_the_cpu()

    def test_a_look_vouches_for_the_air_in_every_direction(self):
        """So where the looks from both ends of a hop meet, not even a thin cloud stands between them. Only in the skin
        of a cloud close by does a rare look vouch for too much."""
        random = np.random.default_rng(23)
        for storm in self.WITHOUT_RAIN:
            for far in (500.0, 3000.0, 8000.0):
                self.clouds.set_weather(storm, random.uniform(0, 6144, 2), random.uniform(0, 2 * np.pi))
                points = np.stack([random.uniform(-9000, 9000, 120_000), random.uniform(-250, 2500, 120_000),
                                   random.uniform(-9000, 9000, 120_000)], -1)
                points[::3, ::2] *= 0.1
                clear = self.clouds.clear_round(points, far)
                there, clear = points[clear > self.SKIN_M], clear[clear > self.SKIN_M]
                ways = random.normal(size=there.shape)
                ways /= np.linalg.norm(ways, axis=1)[:, None]
                along = np.linspace(0, 1, 41)[:, None, None] * clear[:, None]
                found = self.clouds.thick_at(there + ways * along).reshape(41, -1).max(0)
                with self.subTest(storm=storm, far=far):
                    self.assertGreater(len(there), 50_000)
                    wrong = clear[found > 1.0e-6]
                    self.assertLess(len(wrong), len(there) / 20_000)
                    self.assertLess(wrong.max(initial=0), 50)

    def test_a_needle_between_two_looks_is_found(self):
        """No real tower is as thin and high as this one, so nothing else fails when a hop that reached too far stands."""
        with tempfile.TemporaryDirectory() as folder:
            clouds = CloudsOnTheCpu(folder)
        _, _, tops, deck, extra, _ = clouds.kept
        clear_sky = -3.0
        for level in deck:
            level[:] = clear_sky
        at, height, steepest = np.array([0.0, 6000.0]), 2100.0, 5.5
        for level in extra:
            level[..., 0] = 1 / np.hypot(1, steepest)
        for level in tops:
            across = ((np.arange(level.shape[0]) + 0.5) / level.shape[0] - 0.5) * 2 * in_the_shader("RING_HALF_M")
            east, south = np.meshgrid(across, across)
            level[:] = np.maximum(height - steepest * np.hypot(east - at[0], south - at[1]), -1500)[..., None]
        under_its_tip = in_the_shader("SEA_BASE_M") + height - 100
        away = np.linspace(3800, 4200, 400)
        eyes = np.stack([at[0] + away, np.full(400, under_its_tip), np.full(400, at[1])], -1)
        ahead = np.tile([-1.0, 0.0, 0.0], (400, 1))
        clouds.set_weather(0.0)
        shows = clouds.sea_trans(eyes, ahead, away + 1500, 0.9)
        self.assertLess(shows.max(), 0.01)

    def test_the_fog_before_the_waterfall_hides_as_much_as_its_fine_sum(self):
        """The fog stands far from any cloud: a march that hops or steps over it shows the water's end."""
        random = np.random.default_rng(1)
        count, fine = 800, 1000
        lowest, _, _ = camera_limits()
        for height in (-60.0, -80.0, -110.0, -130.0):
            water = np.stack([222 + random.uniform(-20, 20, count), np.full(count, height), np.full(count, 322.0)], -1)
            pitch, yaw = np.radians(random.uniform(lowest, 40, count)), random.uniform(-0.7, 0.7, count)
            back = np.stack([np.cos(pitch) * np.sin(yaw), np.sin(pitch), np.cos(pitch) * np.cos(yaw)], -1)
            ends = random.uniform(300, 1300, count)
            eyes = water + back * ends[:, None]
            along = (np.arange(fine) + 0.5) / fine * ends[:, None]
            points = eyes[:, None] - back[:, None] * along[..., None]
            self.clouds.set_weather(0.0)
            thick = self.clouds.thick_at(points).reshape(count, fine).mean(1) * ends
            for least_rain, hops in ((0.0, "long"), (1.0e-30, "short")):
                self.clouds.set_weather(0.0, least_rain=least_rain)
                shows = np.mean([self.clouds.sea_trans(eyes, -back, ends, (start + 0.5) / 4) for start in range(4)])
                with self.subTest(height=height, hops=hops):
                    self.assertAlmostEqual(shows, np.exp(-thick).mean(), delta=0.01)

    def test_long_hops_find_the_clouds_that_short_hops_find(self):
        random = np.random.default_rng(17)
        count = 6000
        focus = np.stack([random.uniform(-400, 400, count), np.zeros(count), random.uniform(-400, 400, count)], -1)
        pitch, yaw = np.radians(random.uniform(-12, 60, count)), random.uniform(0, 2 * np.pi, count)
        ahead = np.stack([np.cos(pitch) * np.sin(yaw), -np.sin(pitch), np.cos(pitch) * np.cos(yaw)], -1)
        eyes = focus - ahead * random.uniform(40, 2400, count)[:, None]
        eyes[:, 1] = np.maximum(eyes[:, 1], 10)
        ends = np.full(count, 1.0e7)
        for storm in self.WITHOUT_RAIN:
            drift, turn = random.uniform(0, 6144, 2), random.uniform(0, 2 * np.pi)
            self.clouds.set_weather(storm, drift, turn, least_rain=1.0e-30)
            short, other_short = (self.clouds.sea_trans(eyes, ahead, ends, jitter) for jitter in (0.3, 0.8))
            self.clouds.set_weather(storm, drift, turn)
            found = self.clouds.sea_trans(eyes, ahead, ends, 0.3)
            with self.subTest(storm=storm):
                self.assertGreater((short < 0.5).sum(), 1000, "too little cloud to say anything")
                self.assertGreater((short > 0.9).sum(), 300, "too little sky to say anything")
                # Another start of the same march differs by as much.
                lost, noise = found - short, np.abs(other_short - short)
                for share in (0.1, 0.25):
                    self.assertLessEqual((lost > share).sum(), (noise > share).sum(), f"more than {share} of a cloud lost")
                self.assertLess(lost.max(), 0.5)
                self.assertLess(lost.mean(), 0.005)


class StillStartTest(unittest.TestCase):
    def test_a_texels_march_starts_at_the_same_place_every_frame(self):
        """TAA does not average a start that moves where a step is longer than what it looks at: the mist at the cliff
        and the far clouds flickered."""
        body = re.search(r"^fn sea_jitter\(.*?\{\n(.*?)^\}", SHADER.read_text(), re.S | re.M)[1]
        self.assertEqual(body.strip(), "return tile_jitter(texel);")


class FogTest(unittest.TestCase):
    """The fog under the island, against the release the outline map was baked from: where its rock ends below, how low
    the city is built into the cliff, and where the great waterfall's water ends."""
    # East, height and south of the lowest corners of the two lifts, their surround, the gallery and the quays.
    BUILT = np.array([(-367, -120.5, 273), (-308, -120.5, 273), (-62, -120.5, 357), (-18, -120.5, 357),
                      (-14, -113.7, 371), (-323, -98.8, 300), (-48, -98.8, 376), (286, -87.1, 282)], float)
    # Every 15 degrees from the north by the west, the lowest point of the rock's outer 40 metres.
    ROCK_TIPS = np.array([(23, -84, -347), (-112, -79, -326), (-198, -86, -349), (-389, -73, -347), (-452, -94, -279),
                          (-442, -85, -152), (-443, -95, 27), (-423, -109, 143), (-380, -143, 237), (-302, -143, 295),
                          (-189, -152, 313), (-101, -150, 358), (11, -139, 361), (68, -126, 349), (145, -85, 296),
                          (277, -81, 259), (352, -56, 231), (415, -48, 135), (436, -52, 30), (457, -45, -150),
                          (441, -49, -291), (376, -39, -337), (226, -44, -349), (97, -75, -343)], float)
    # So many metres under each of them the fog is solid, with 6 to spare. The owner took the bare foot in the east and
    # beside the waterfall as it is.
    BARE_FOOT_M = np.array([30, 36, 30, 48, 24, 48, 54, 54, 24, 24, 18, 18,
                             30, 36, 84, 84, 84, 66, 60, 66, 60, 72, 66, 36], float)
    FALL_WIDTH_M, FALL_SOUTH_M, WATER_END_M = (197.0, 248.0), 326.0, -208.8

    def setUp(self):
        require_compiler(self)
        self.clouds = sea_on_the_cpu()
        self.clouds.set_weather(0.0)

    def let_through(self, places, pitches, yaws=(-60, -30, 0, 30, 60), length=900.0):
        """What the fog lets through of the light from each place to eyes out from the island, pitch by pitch."""
        step = 3.0
        along = np.arange(step / 2, length, step)[:, None]
        outward = np.arctan2(places[:, 0], places[:, 2])
        found = np.empty((len(pitches), len(yaws), len(places)))
        for i, pitch in enumerate(np.radians(pitches)):
            for j, yaw in enumerate(np.radians(yaws)):
                bearing = outward + yaw
                to_eye = np.stack([np.cos(pitch) * np.sin(bearing), np.full(len(places), np.sin(pitch)),
                                   np.cos(pitch) * np.cos(bearing)], -1)
                fog = self.clouds.fog_at(places[:, None] + to_eye[:, None] * along).reshape(len(places), -1)
                found[i, j] = np.exp(-step * fog.sum(-1))
        return found

    def fog_added_by_a_flash(self, points, first=1.0, second=0.0, place=(300.0, 480.0), reach=300.0):
        dark = self.clouds.fog_colours(points)
        self.clouds.set_weather(0.0, flash=(place[0], first, place[1], reach), flash_rgb=(0.5, 0.75, 1.0, second))
        return self.clouds.fog_colours(points)[:, 2] - dark[:, 2]

    def fogs_top(self, places):
        """The points of the fog's top over the places on the map (x, z) that have fog, to a metre."""
        heights = np.arange(-260.0, -45.0, 1.0)
        column = np.stack([np.repeat(places[:, :1], len(heights), 1), np.tile(heights, (len(places), 1)),
                           np.repeat(places[:, 1:], len(heights), 1)], -1)
        solid = self.clouds.fog_at(column.reshape(-1, 3)).reshape(len(places), -1) > 0
        top = heights[len(heights) - 1 - solid[:, ::-1].argmax(1)]
        return np.stack([places[:, 0], top, places[:, 1]], -1)[solid.any(1)]

    def test_a_flash_lights_only_what_is_near_one_of_its_two_cores(self):
        places = np.random.default_rng(5).uniform((-300, 0), (900, 900), (4_000, 2))
        points = self.fogs_top(places)
        added = self.fog_added_by_a_flash(points, second=0.6)
        far = np.linalg.norm(points[:, ::2] - (300, 480), axis=1) > 300 * (0.65 + 0.7)
        self.assertGreater(far.sum(), 1_000)
        self.assertTrue((added[far] == 0).all())
        self.assertTrue((added >= -1e-6).all() and (added <= 1.6).all())

    def test_the_fogs_hollows_glow_and_its_billows_stay_dark(self):
        """A flash is seen as the fog's own shapes, not as a round spot on it."""
        places = np.random.default_rng(6).uniform((220, 400), (380, 560), (3_000, 2))
        points = self.fogs_top(places)
        added = self.fog_added_by_a_flash(points)
        lowest, highest = np.percentile(points[:, 1], (15, 85))
        in_hollows, on_billows = added[points[:, 1] < lowest].mean(), added[points[:, 1] > highest].mean()
        self.assertGreater(in_hollows, 3 * on_billows)

    def test_every_flash_round_the_island_shows_on_the_fogs_top(self):
        """The top is 90 metres higher in the east than in the south: a glow at one height was lost under it."""
        for bearing in np.radians(np.arange(0, 360, 15)):
            for out in (60, 260):
                place = np.array([np.sin(bearing) * (450 + out), np.cos(bearing) * (360 + out)])
                near = place + np.random.default_rng(7).uniform(-150, 150, (300, 2))
                self.clouds.set_weather(0.0)
                points = self.fogs_top(near)
                added = self.fog_added_by_a_flash(points, place=place)
                with self.subTest(bearing=round(np.degrees(bearing)), out=out):
                    self.assertGreater(len(points), 150)
                    self.assertGreater(np.percentile(added, 90), 0.35)

    def test_nothing_hangs_before_what_is_built_into_the_cliff(self):
        lowest, steepest_look, _ = camera_limits()
        for minute in range(0, 11, 2):
            self.clouds.set_weather(0.0, seconds=60.0 * minute)
            with self.subTest(minute=minute):
                self.assertGreater(self.let_through(self.BUILT, (lowest, 30, 60, steepest_look)).min(), 0.95)

    def test_the_rock_ends_no_farther_over_solid_fog_than_the_owner_took(self):
        lowest, steepest_look, _ = camera_limits()
        under_the_rock = self.ROCK_TIPS - np.outer(self.BARE_FOOT_M, (0, 1, 0))
        for minute in range(0, 11, 2):
            self.clouds.set_weather(0.0, seconds=60.0 * minute)
            with self.subTest(minute=minute):
                seen = self.let_through(under_the_rock, (lowest, 30, 60, steepest_look), yaws=(-30, 0, 30))
                self.assertLess(seen.max(), 0.02)

    def test_the_water_is_clear_above_and_lost_long_before_its_end(self):
        lowest, _, _ = camera_limits()
        for minute in range(0, 11, 2):
            self.clouds.set_weather(0.0, seconds=60.0 * minute)
            def shown(height):
                across = np.linspace(*self.FALL_WIDTH_M, 7)
                water = np.stack([across, np.full(7, height), np.full(7, self.FALL_SOUTH_M)], -1)
                return self.let_through(water, (lowest, 30, 60))
            fade = [shown(height).mean() for height in np.arange(-100, self.WATER_END_M, -8)]
            with self.subTest(minute=minute):
                self.assertGreater(shown(-100.0).min(), 0.95)
                self.assertLess(shown(self.WATER_END_M + 20).max(), 0.02)
                self.assertLess(np.diff(fade).max(), 0.02, "never clearer farther down")
                self.assertLess(-np.diff(fade).min(), 0.45, "no step in the fade")

    def test_the_march_hops_over_no_fog(self):
        """Nowhere nearer than the gap says is there fog, whichever way a ray goes on."""
        random = np.random.default_rng(13)
        for seconds in (0.0, 250.0, 3600.0):
            self.clouds.set_weather(0.0, seconds=seconds)
            places = random.uniform((-1400, -310, -1300), (1400, 60, 1300), (20_000, 3))
            gaps = np.array([self.clouds.fog_gap_at(place) for place in places])
            in_fog = self.clouds.fog_at(places) > 1.0e-5
            with self.subTest(seconds=seconds):
                self.assertGreater(in_fog.sum(), 1000)
                self.assertGreater((gaps > 0).sum(), 1000)
                self.assertEqual(gaps[in_fog].max(), 0.0)
                ways = random.normal(size=(8, len(places), 3))
                ways *= random.uniform(0, 1, (8, len(places), 1)) / np.linalg.norm(ways, axis=-1, keepdims=True)
                reached = (places + ways * gaps[:, None])[:, gaps > 0].reshape(-1, 3)
                self.assertLess(self.clouds.fog_at(reached).max(), 1.0e-5)

    def test_no_part_of_the_line_is_above_the_highest(self):
        text = SHADER.read_text()
        line = re.search(r"const FOG_LINE_M.*?\(\n(.*?)\);", text, re.S)[1]
        highest = float(re.search(r"const FOG_HIGHEST_M: f32 = (.*?);", text)[1])
        self.assertLessEqual(max(float(height) for height in re.findall(r"-?\d+\.\d+", line)), highest)


class SkyBehindTest(unittest.TestCase):
    """The sky of home_clear_sky.wesl, in colours of no hour: what holds for any holds for the game's."""

    def setUp(self):
        require_compiler(self)
        self.clouds = sea_on_the_cpu()
        self.random = np.random.default_rng(13)
        self.plain = self.random.uniform(0.1, 2.0, (9, 3))

    def rays(self, lowest, highest):
        """Rays at every bearing whose heights' sines lie between the two."""
        bearing = self.random.uniform(0, 2 * np.pi, 20_000)
        height = self.random.uniform(lowest, highest, len(bearing))
        flat = np.sqrt(1 - height ** 2)
        return np.stack([flat * np.sin(bearing), height, flat * np.cos(bearing)], -1).astype(np.float32)

    def test_far_cloud_fades_into_the_skys_own_gradient(self):
        self.clouds.set_sky((0.6, 0.6, 0.529, 0.0), self.plain)
        sky, haze = self.clouds.sky_and_haze(self.rays(-0.03, 1.0))
        np.testing.assert_allclose(sky, haze, rtol=1e-5)

    def test_in_the_storm_too_down_to_the_horizon(self):
        # Higher up the overcast has its folds, and the towers stand before it.
        self.clouds.set_sky((0.6, 0.6, 0.529, 1.0), self.plain)
        sky, haze = self.clouds.sky_and_haze(self.rays(-0.03, 0.0))
        np.testing.assert_allclose(sky, haze, rtol=1e-5)

    def test_far_below_the_horizon_only_the_dark_is_left(self):
        deep = (0.01, 0.02, 0.05)
        for storm in (0.0, 1.0):
            self.clouds.set_sky((0.6, 0.6, 0.529, storm), self.plain, halo=(1, 1, 1), stars=1.0, deep=deep)
            sky, _ = self.clouds.sky_and_haze(self.rays(-1.0, -0.31))
            np.testing.assert_allclose(sky, np.broadcast_to(np.float32(deep), sky.shape), rtol=1e-5)

    def test_no_star_has_a_hard_edge(self):
        """A star cut off at once, or narrower than a pixel, would flicker as the camera turns."""
        self.clouds.set_sky((0.6, 0.6, 0.529, 0.0), np.zeros((9, 3)), stars=1.0)
        pixel = 0.001
        across, up = np.meshgrid(np.arange(-0.1, 0.1, pixel / 8), np.arange(0.4, 0.6, pixel / 8))
        rays = np.stack([across, up, -np.ones_like(up)], -1)
        stars, _ = self.clouds.sky_and_haze(rays / np.linalg.norm(rays, axis=-1, keepdims=True), pixel)
        brightest = stars.max()
        self.assertGreater(brightest, 0.2, "no star in view")
        step = max(np.abs(np.diff(stars, axis=axis)).max() for axis in (0, 1))
        self.assertLess(step, 0.2 * brightest)


class OutlyingIslandsTest(unittest.TestCase):
    """The light and the air of the islands far out, in colours of no hour."""
    PAINTED = np.array([0.12, 0.15, 0.09])
    LAND = np.array([0.5, 0.25, 0.1])

    def setUp(self):
        require_compiler(self)
        self.clouds = sea_on_the_cpu()
        self.plain = np.random.default_rng(17).uniform(0.1, 2.0, (9, 3))

    def set_sky(self, **land):
        self.clouds.set_sky((0.6, 0.6, 0.529, 0.4), self.plain, **land)

    def island_at(self, distance, toward=(0.6, -0.36, -0.714)):
        return self.clouds.island_at(self.PAINTED, distance * np.array(toward) / np.linalg.norm(toward))

    def test_near_by_an_island_only_takes_the_light(self):
        self.set_sky(land=self.LAND, haze_m=7600.0)
        np.testing.assert_allclose(self.island_at(900.0), self.PAINTED * self.LAND, rtol=1e-5)

    def test_as_painted_nothing_changes_at_any_distance(self):
        self.set_sky()
        for distance in (500.0, 2500.0, 8000.0):
            np.testing.assert_allclose(self.island_at(distance), self.PAINTED, rtol=1e-5)

    def test_distance_turns_an_island_into_what_it_turns_a_cloud_into(self):
        self.set_sky(land=self.LAND, haze_m=7600.0)
        for toward in ((0.6, -0.36, -0.714), (-0.9, -0.1, 0.42), (0.0, -0.2, 0.98)):
            ray = np.array([toward], np.float32)
            ray /= np.linalg.norm(ray)
            _, haze = self.clouds.sky_and_haze(ray)
            lit = self.PAINTED * self.LAND
            before = 0.0
            for distance in (1500.0, 2500.0, 5000.0, 2.0e5):
                share = (self.island_at(distance, toward) - lit) / (haze[0] - lit)
                self.assertLess(np.ptp(share), 1e-3, "another colour than the haze's")
                self.assertGreater(share.mean(), before)
                before = share.mean()
            self.assertGreater(before, 0.999)


class MeanCoverTest(unittest.TestCase):
    """At Low and High a pixel nearer than every marched texel takes the bank's and the mist's mean cover, which
    write the numbers of their densities a second time."""
    PAST_THE_ENTRY_M = (0.0, 450.0, 1000.0, 1300.0)  # beyond the ray's scene entry, into both clouds' fades
    FARTHEST_GAP = 0.09  # of the densest marched, at any one height
    SHARE_SLACK = 0.004

    def test_the_banks_mean_cover_counts_the_banks_density(self):
        self.assert_counted_as_marched("bank", np.arange(-74.0, -199.0, -3.0), counted_share=0.983)

    def test_the_mists_mean_cover_counts_the_mists_density(self):
        self.assert_counted_as_marched("mist", np.arange(300.0, -261.0, -10.0), counted_share=0.996)

    def assert_counted_as_marched(self, cloud, heights, counted_share):
        """`counted_share` is what the mean counts, over all heights together, of what the march takes."""
        require_compiler(self)
        clouds = older_clouds_on_the_cpu()
        found = np.array([[clouds.densities(cloud, height, past) for height in heights]
                          for past in self.PAST_THE_ENTRY_M])
        marched, counted = found[..., 0], found[..., 1]
        self.assertAlmostEqual(counted.sum() / marched.sum(), counted_share, delta=self.SHARE_SLACK)
        self.assertLess(np.abs(counted - marched).max(), self.FARTHEST_GAP * marched.max())

    def test_the_numbers_both_write_are_the_same(self):
        # Exact, since some hardly show in the cover: the bank is thin where its top fades.
        for marched, marched_term, mean, mean_term in (
                ("bank_field", r"(\(-y - [\d.]+\) \* [\d.]+)", "mean_bank_cover", None),
                ("bank_density", r"(smoothstep\([\d.]+, [\d.]+, -y\))", "mean_bank_cover", None),
                ("bank_density", r"d\) \* ([\d.]+) \*", "mean_bank_cover", r"optical \+= ([\d.]+) \*"),
                ("cliff_mist", r"(- \(y \+ [\d.]+\) \* [\d.]+)", "mean_mist_cover", None),
                ("cliff_mist", r"let rho = ([\d.]+) \*", "mean_mist_cover", r"optical \+= ([\d.]+) \*")):
            with self.subTest(marched=marched, term=marched_term):
                self.assertEqual(written_in(mean, mean_term or marched_term), written_in(marched, marched_term))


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

// What record.c (the main program, the raster and the plants) and edges.c (what stands and the soft
// edge of its shade) declare for each other.
#ifndef SUN_RECORD_H
#define SUN_RECORD_H

#include <stddef.h>
#include <stdint.h>

typedef struct {
    uint32_t wide, high, wrap_u, wrap_v;
    uint8_t *held;  // Which points of the picture cast.
} Picture;

typedef struct {
    float corner[3][3], uv[3][2];
    uint32_t picture;
} CutTriangle;

typedef struct {
    size_t solids, cuts;
    float *solid;  // 9 floats each.
    CutTriangle *cut;
    const Picture *pictures;
} Soup;

typedef struct {
    int side, margin, disc, threads;
    long low_x, low_y;  // The square's first point, counted over the whole sun plane.
    double point_m;
    double sun_radius;    // Of the sun's disc, as a slope aside from the sun's middle.
    double ground_slope;  // Of the city's level 0: metres towards the sun per metre up the plane.
    double middle_rise;   // Of the receivers, towards the sun over the city's level 0.
    size_t scene_bytes;   // What the pictures, the meshes and the plants keep in memory.
} Square;

typedef struct {
    double aside_x, aside_y, jitter_x, jitter_y, stretch, slide;
} SunPoint;

typedef struct {
    float *height;
    int side, first_row, end_row;
    long left, bottom;
} Canvas;

typedef struct {
    const Picture *picture;
    const float *uv[3];
} CutAt;

typedef void (*Throw)(const Canvas *canvas, const SunPoint *sun, const void *things);
typedef void (*Count)(const Canvas *canvases, const SunPoint *suns, int many, void *tally);

static const float NOTHING = -1e9f, HELD = -1e8f;
static const float LIFT_M = .03f;  // What is less above a surface throws nothing on it.

// record.c
void fail(const char *what);
void *allocate(size_t count, size_t size);
void write_values(const char *folder, const char *name, const void *values, size_t size,
                  size_t count);
void place_point(const Canvas *canvas, const SunPoint *sun, double point_m, const float point[3],
                 double out[3]);
void draw(const Canvas *canvas, double corner[3][3], const float *lid, const CutAt *cut);
long looked_up(const Canvas *canvas, const SunPoint *sun, const Square *square, int i, int j,
               float w);
void sweep_the_disc(const Square *square, size_t held_bytes, Throw throw_all, const void *things,
                    Count count, void *tally);

// edges.c
void measure_standing(Square *square, const Soup *soup, float *first, const char *folder);

#endif

// The soft edge of what stands: for the first standing surface on each of the sun's rays, and for a
// second one, the share of the sun's disc that reaches it. Behind an outline the sun's middle is
// hidden but part of its disc is not: that is the second surface's share. record.c holds the main
// program and the raster.
#include <math.h>
#include <omp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

// ---- shared with record.c -----------------------------------------------------------------------

typedef struct {
    uint32_t wide, high, wrap_u, wrap_v;
    uint8_t *held;
} Picture;

typedef struct {
    float corner[3][3], uv[3][2];
    uint32_t picture;
} CutTriangle;

typedef struct {
    size_t solids, cuts;
    float *solid;
    CutTriangle *cut;
    const Picture *pictures;
} Soup;

typedef struct {
    int side, margin, disc, threads;
    long low_x, low_y;
    double point_m;
    double ground_slope, middle_rise;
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
void measure_standing(Square *square, const Soup *soup, float *first, const char *folder);

static const float NOTHING = -1e9f, HELD = -1e8f;
static const float LIFT_M = .03f;

// ---- this file's own ----------------------------------------------------------------------------

// A thrower so near may be the surface's own slope: only there is it shaved by a point.
static const float OWN_SLOPE_M = .15f;
// The first standing surface and the five peeled under it.
enum { LAYERS = 6 };
// So much of the disc still reaches the lowest surface that is kept as the second.
enum { SECOND_LIT_PERCENT = 2 };

typedef struct {
    Square *square;
    const Soup *soup;
    float *layer[LAYERS];
    uint16_t *lit;  // For each layer, for each point: how many sun points reach it.
} Standing;

static void throw_under(const Canvas *canvas, const SunPoint *sun, double point_m, const Soup *soup,
                        const float *lid) {
    double placed[3][3];
    for (size_t t = 0; t < soup->solids; t++) {
        for (int q = 0; q < 3; q++)
            place_point(canvas, sun, point_m, soup->solid + 9 * t + 3 * q, placed[q]);
        draw(canvas, placed, lid, NULL);
    }
    for (size_t t = 0; t < soup->cuts; t++) {
        const CutTriangle *triangle = soup->cut + t;
        for (int q = 0; q < 3; q++)
            place_point(canvas, sun, point_m, triangle->corner[q], placed[q]);
        CutAt cut = {soup->pictures + triangle->picture,
                     {triangle->uv[0], triangle->uv[1], triangle->uv[2]}};
        draw(canvas, placed, lid, &cut);
    }
}

static void throw_all(const Canvas *canvas, const SunPoint *sun, const void *things) {
    const Standing *standing = things;
    throw_under(canvas, sun, standing->square->point_m, standing->soup, NULL);
}

// Each layer is peeled from the one before, seen from the sun's middle.
static void peel(Standing *standing) {
    const Square *square = standing->square;
    size_t cells = (size_t)square->side * square->side;
    const SunPoint middle = {.stretch = 1};
    for (int l = 0; l < LAYERS; l++) {
        float *height = standing->layer[l] = allocate(cells, sizeof(float));
        for (size_t k = 0; k < cells; k++) height[k] = NOTHING;
        const float *lid = l ? standing->layer[l - 1] : NULL;
#pragma omp parallel for num_threads(square->threads) schedule(static, 1)
        for (int band = 0; band < square->threads; band++) {
            Canvas rows = {height, square->side,
                           (int)((long)square->side * band / square->threads),
                           (int)((long)square->side * (band + 1) / square->threads),
                           square->low_x, square->low_y};
            throw_under(&rows, &middle, square->point_m, standing->soup, lid);
        }
    }
}

// Halfway between the lowest and the highest surface over the city's level 0: the maps are laid
// round it.
static double middle_rise(const Standing *standing) {
    const Square *square = standing->square;
    size_t cells = (size_t)square->side * square->side;
    double lowest = INFINITY, highest = -INFINITY;
    for (int l = 0; l < LAYERS; l++)
        for (size_t k = 0; k < cells; k++) {
            float w = standing->layer[l][k];
            if (w < HELD) continue;
            double v = (square->low_y + (long)(k / square->side) + .5) * square->point_m;
            lowest = fmin(lowest, w - square->ground_slope * v);
            highest = fmax(highest, w - square->ground_slope * v);
        }
    return highest >= lowest ? (lowest + highest) / 2 : 0;
}

// Whether all of the three by three points round `at` are higher than `than`: so a slope does not
// shade itself.
static int higher_all_round(const Canvas *canvas, long at, float than) {
    long x = at % canvas->side, y = at / canvas->side;
    for (long j = y > 0 ? y - 1 : y; j <= y + 1 && j < canvas->side; j++)
        for (long i = x > 0 ? x - 1 : x; i <= x + 1 && i < canvas->side; i++)
            if (!(canvas->height[j * canvas->side + i] > than)) return 0;
    return 1;
}

static int shaded(const Canvas *canvas, long at, float w) {
    return canvas->height[at] > w + OWN_SLOPE_M || higher_all_round(canvas, at, w + LIFT_M);
}

static void count_reached(const Canvas *canvases, const SunPoint *suns, int many, void *tally) {
    Standing *standing = tally;
    const Square *square = standing->square;
    size_t cells = (size_t)square->side * square->side;
#pragma omp parallel for schedule(dynamic, 16)
    for (int j = 0; j < square->side; j++) {
        for (int l = 0; l < LAYERS; l++) {
            for (int i = 0; i < square->side; i++) {
                size_t k = (size_t)j * square->side + i;
                float w = standing->layer[l][k];
                if (w < HELD) continue;
                for (int b = 0; b < many; b++) {
                    long at = looked_up(&canvases[b], &suns[b], square, i, j, w);
                    if (at < 0 || !shaded(&canvases[b], at, w)) standing->lit[l * cells + k]++;
                }
            }
        }
    }
}

// Right under a roof lies its own underside, which no sun reaches: the second surface is not the
// next one down but the lowest that the disc still reaches, else the next one down.
static int second_layer(const Standing *standing, size_t k) {
    size_t cells = (size_t)standing->square->side * standing->square->side;
    int best = 1;
    for (int l = 2; l < LAYERS; l++)
        if (standing->layer[l][k] > HELD
            && standing->lit[l * cells + k] * 100 > standing->square->disc * SECOND_LIT_PERCENT)
            best = l;
    return best;
}

static uint8_t as_share(uint16_t lit, int disc) { return (uint8_t)lroundf(255.f * lit / disc); }

static void write_surfaces(const Standing *standing, const char *folder) {
    const Square *square = standing->square;
    size_t cells = (size_t)square->side * square->side;
    uint8_t *share1 = allocate(cells, 1), *share2 = allocate(cells, 1);
    write_values(folder, "first.f32", standing->layer[0], sizeof(float), cells);
    // The second layer's place takes the chosen surface; every point is chosen on its own.
    for (size_t k = 0; k < cells; k++) {
        int best = second_layer(standing, k);
        standing->layer[1][k] = standing->layer[best][k];
        share1[k] = as_share(standing->lit[k], square->disc);
        share2[k] = as_share(standing->lit[best * cells + k], square->disc);
    }
    write_values(folder, "second.f32", standing->layer[1], sizeof(float), cells);
    write_values(folder, "share1.u8", share1, 1, cells);
    write_values(folder, "share2.u8", share2, 1, cells);
    free(share1);
    free(share2);
}

// Writes the two surfaces and their shares; `first` gets the heights of the first one.
void measure_standing(Square *square, const Soup *soup, float *first, const char *folder) {
    size_t cells = (size_t)square->side * square->side;
    Standing standing = {.square = square, .soup = soup};
    peel(&standing);
    square->middle_rise = middle_rise(&standing);
    standing.lit = allocate(cells * LAYERS, sizeof(uint16_t));
    size_t held = soup->solids * 9 * sizeof(float) + soup->cuts * sizeof *soup->cut
                  + cells * (LAYERS * (sizeof(float) + sizeof(uint16_t)) + sizeof *first);
    sweep_the_disc(square, held, throw_all, &standing, count_reached, &standing);
    for (size_t k = 0; k < cells; k++) first[k] = standing.layer[0][k];
    write_surfaces(&standing, folder);
    for (int l = 0; l < LAYERS; l++) free(standing.layer[l]);
    free(standing.lit);
}

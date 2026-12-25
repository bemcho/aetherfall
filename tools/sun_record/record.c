// What the sun finds on each ray of a square, for record.py, which writes SCENE and builds this
// file together with edges.c into one program.
//
// usage: sun_record SCENE FOLDER SIDE POINT_M LOW_X LOW_Y MARGIN DISC THREADS
//
// FOLDER gets SIDE * SIDE values each, row by row up the sun plane: first.f32, second.f32,
// share1.u8 and share2.u8 of what stands (edges.c), leaf.f32 and plants.u8 of the plants.
//
// A point is a place (u, v) of the plane square to the sun, w is the height towards the sun. For a
// point of the sun's disc (sx, sy) from its middle, a surface point P is in the shade of Q where
// both have the same (u - sx w, v - sy w) and Q is higher: so what throws is drawn once for each
// point of the disc, sheared by it, keeping the highest w. Points are counted over the whole sun
// plane, and each map is stretched so that a point on the city's level 0 keeps its place: so two
// squares that meet are recorded on one raster, and no large shear lies between a map and the
// ground, where the sun's points would fall into step with their jitter.
#include <math.h>
#include <omp.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// ---- shared with edges.c ------------------------------------------------------------------------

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
    double ground_slope;  // Of the city's level 0: metres towards the sun per metre up the plane.
    double middle_rise;   // Of the receivers, towards the sun over the city's level 0.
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
static const float LIFT_M = .03f;  // What is less above a surface throws nothing on it.
static const float GAP_M = .10f;   // Each further surface lies so much under the one before.

// ---- this file's own ----------------------------------------------------------------------------

#define SUN_RADIUS 0.00465
#define GOLDEN_TURN 2.3999632
// A point's middle on the edge that two triangles share is in both: rounding must not give it to
// neither.
#define EDGE_SLACK 1e-9
// What the program holds: as many maps of the sun's points are drawn at once as this leaves room
// for, one at least.
#define MEMORY_BYTES_AT_MOST 3500000000ull
// Room round a plant's sphere for the sway and rounding.
#define CULL_SLACK 0.1f
enum { GLTF_CLAMP = 33071, GLTF_MIRROR = 33648 };

typedef struct {
    float sway, across_east, across_south, low_strength, tree_strength, tree_from_m, tree_to_m,
        hanging_sway, hanging_shortest_m, gust_at_most, breeze;
} Wind;

typedef struct {
    uint32_t pictures, solids, cuts, meshes, plants, swayed;
    float frame[3][3];  // Right, up and towards the sun.
    Wind wind;
} Head;

typedef struct {
    uint32_t verts, tris;
    int32_t picture;  // Below 0: whole.
    uint32_t one_sided;
    float *position, *weights, *uv;
    uint32_t *corner;
} Mesh;

typedef struct {
    uint32_t mesh;
    float yaw, wide, high, root[3], model_height;  // Below 0: it hangs.
} Plant;

typedef struct {
    const Head *head;
    const Mesh *meshes;
    const Plant *plants;
    float (*spheres)[4];  // (u, v, w) of each plant's root and how far its points can be.
    const Picture *pictures;
    double point_m;
    size_t most_verts;
} Planting;

typedef struct {
    const Square *square;
    const float *first;
    uint16_t *dark;
} Shade;

void fail(const char *what) {
    fprintf(stderr, "sun_record: %s\n", what);
    exit(1);
}

void *allocate(size_t count, size_t size) {
    void *memory = calloc(count ? count : 1, size);
    if (!memory) fail("out of memory");
    return memory;
}

static void *take(FILE *file, size_t count, size_t size) {
    void *memory = allocate(count, size);
    if (fread(memory, size, count, file) != count) fail("the scene ends too early");
    return memory;
}

void write_values(const char *folder, const char *name, const void *values, size_t size,
                  size_t count) {
    char path[4096];
    if (snprintf(path, sizeof path, "%s/%s", folder, name) >= (int)sizeof path)
        fail("the folder's name is too long");
    FILE *file = fopen(path, "wb");
    if (!file || fwrite(values, size, count, file) != count || fclose(file))
        fail("a record cannot be written");
}

static float smooth(float from, float to, float x) {
    float t = fminf(fmaxf((x - from) / (to - from), 0), 1);
    return t * t * (3 - 2 * t);
}

// ---- the raster ---------------------------------------------------------------------------------

static double wrapped(double at, uint32_t mode) {
    if (mode == GLTF_CLAMP) return fmin(fmax(at, 0), 1);
    if (mode == GLTF_MIRROR) {
        double twice = fmod(fabs(at), 2);
        return twice > 1 ? 2 - twice : twice;
    }
    return at - floor(at);
}

// The picture's place at the barycentric (e, g) of a triangle, along one of its two axes.
static double uv_at(const CutAt *cut, int axis, double e, double g) {
    double from = cut->uv[0][axis];
    return from + e * (cut->uv[1][axis] - from) + g * (cut->uv[2][axis] - from);
}

static int holds(const CutAt *cut, double e, double g) {
    const Picture *picture = cut->picture;
    long i = (long)(wrapped(uv_at(cut, 0, e, g), picture->wrap_u) * picture->wide);
    long j = (long)(wrapped(uv_at(cut, 1, e, g), picture->wrap_v) * picture->high);
    if (i >= (long)picture->wide) i = picture->wide - 1;
    if (j >= (long)picture->high) j = picture->high - 1;
    return picture->held[(size_t)j * picture->wide + i];
}

// Where the point (u, v, w) falls in a sun point's map, in points from the sun plane's origin.
static void sheared(const SunPoint *sun, double point_m, double u, double v, double w,
                    double out[2]) {
    double up = (v - sun->aside_y * w) * sun->stretch;
    out[0] = (u - sun->aside_x * w + sun->slide * up) / point_m + sun->jitter_x;
    out[1] = up / point_m + sun->jitter_y;
}

void place_point(const Canvas *canvas, const SunPoint *sun, double point_m, const float point[3],
                 double out[3]) {
    sheared(sun, point_m, point[0], point[1], point[2], out);
    out[0] -= canvas->left;
    out[1] -= canvas->bottom;
    out[2] = point[2];
}

// The highest w over each point's middle, among those GAP_M under `lid` where there is one and
// where the picture holds where there is a cut. The corners are in the canvas's points.
void draw(const Canvas *canvas, double corner[3][3], const float *lid, const CutAt *cut) {
    const double *a = corner[0], *b = corner[1], *c = corner[2];
    double x0 = fmin(a[0], fmin(b[0], c[0])), x1 = fmax(a[0], fmax(b[0], c[0]));
    double y0 = fmin(a[1], fmin(b[1], c[1])), y1 = fmax(a[1], fmax(b[1], c[1]));
    if (x1 < 0 || y1 < canvas->first_row || x0 > canvas->side || y0 > canvas->end_row) return;
    int i0 = (int)ceil(fmax(x0, 0) - .5), i1 = (int)floor(fmin(x1, canvas->side) - .5);
    int j0 = (int)ceil(fmax(y0, canvas->first_row) - .5);
    int j1 = (int)floor(fmin(y1, canvas->end_row) - .5);
    double area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    if (area == 0) return;
    double share = 1 / area;
    for (int j = j0; j <= j1; j++) {
        for (int i = i0; i <= i1; i++) {
            double x = i + .5 - a[0], y = j + .5 - a[1];
            double e = (x * (c[1] - a[1]) - y * (c[0] - a[0])) * share;
            double g = ((b[0] - a[0]) * y - (b[1] - a[1]) * x) * share;
            if (e < -EDGE_SLACK || g < -EDGE_SLACK || e + g > 1 + EDGE_SLACK) continue;
            float w = (float)(a[2] + e * (b[2] - a[2]) + g * (c[2] - a[2]));
            size_t k = (size_t)j * canvas->side + i;
            if (w <= canvas->height[k] || (lid && !(w < lid[k] - GAP_M))) continue;
            if (cut && !holds(cut, e, g)) continue;
            canvas->height[k] = w;
        }
    }
}

// ---- the sun's disc -----------------------------------------------------------------------------

static SunPoint sun_point(int k, const Square *square) {
    double radius = SUN_RADIUS * sqrt((k + .5) / square->disc), turn = k * GOLDEN_TURN;
    double aside_x = radius * cos(turn), aside_y = radius * sin(turn);
    return (SunPoint){aside_x, aside_y, fmod(k * .7548777, 1) - .5, fmod(k * .5698403, 1) - .5,
                      1 / (1 - aside_y * square->ground_slope), aside_x * square->ground_slope};
}

// Where the ray from the square's point (i, j) at height w towards a sun point is found in that sun
// point's map; -1 outside it.
long looked_up(const Canvas *canvas, const SunPoint *sun, const Square *square, int i, int j,
               float w) {
    double at[2];
    sheared(sun, square->point_m, (square->low_x + i + .5) * square->point_m,
            (square->low_y + j + .5) * square->point_m, w, at);
    long x = (long)floor(at[0]) - canvas->left, y = (long)floor(at[1]) - canvas->bottom;
    if (x < 0 || y < 0 || x >= canvas->side || y >= canvas->side) return -1;
    return y * canvas->side + x;
}

static void clear(const Canvas *canvas) {
    size_t cells = (size_t)canvas->side * canvas->side;
    for (size_t k = 0; k < cells; k++) canvas->height[k] = NOTHING;
}

// Draws what throws for each point of the sun, as many maps at a time as there is room for beside
// what is held already, and hands them to `count`.
void sweep_the_disc(const Square *square, size_t held_bytes, Throw throw_all, const void *things,
                    Count count, void *tally) {
    int side = square->side + 2 * square->margin;
    size_t cells = (size_t)side * side;
    size_t spare = held_bytes < MEMORY_BYTES_AT_MOST ? MEMORY_BYTES_AT_MOST - held_bytes : 0;
    size_t room = spare / (cells * sizeof(float));
    int batch = square->threads < square->disc ? square->threads : square->disc;
    if ((size_t)batch > room) batch = room ? (int)room : 1;
    Canvas *canvases = allocate(batch, sizeof *canvases);
    SunPoint *suns = allocate(batch, sizeof *suns);
    for (int b = 0; b < batch; b++)
        canvases[b] = (Canvas){allocate(cells, sizeof(float)), side, 0, side, 0, 0};
    for (int first = 0; first < square->disc; first += batch) {
        int many = square->disc - first < batch ? square->disc - first : batch;
#pragma omp parallel for num_threads(many) schedule(static, 1)
        for (int b = 0; b < many; b++) {
            suns[b] = sun_point(first + b, square);
            double rise = square->middle_rise / square->point_m;
            canvases[b].left = square->low_x - square->margin + lround(-suns[b].aside_x * rise);
            canvases[b].bottom = square->low_y - square->margin + lround(-suns[b].aside_y * rise);
            clear(&canvases[b]);
            throw_all(&canvases[b], &suns[b], things);
        }
        count(canvases, suns, many, tally);
    }
    for (int b = 0; b < batch; b++) free(canvases[b].height);
    free(canvases);
    free(suns);
}

// ---- the plants ---------------------------------------------------------------------------------

// garden_position and hanging_position of assets/shaders/garden_motion.wesl in the wind's mean
// pose: the sway at its constant part, every sine and the pulse at zero, and no body near.
static void sway(const Wind *wind, const Plant *plant, float bend, float point[3]) {
    int hangs = plant->model_height < 0;
    float up = point[1] - plant->root[1], h = hangs ? fabsf(up) : fmaxf(0, up);
    float height = fabsf(plant->model_height) * plant->high;
    float tree = smooth(wind->tree_from_m, wind->tree_to_m, height);
    float strength = hangs ? wind->hanging_sway / sqrtf(fmaxf(wind->hanging_shortest_m, height))
                           : wind->low_strength + (wind->tree_strength - wind->low_strength) * tree;
    float push = wind->sway * fminf(fmaxf(wind->breeze, 0), 2) * strength * h * bend;
    float east = wind->across_east * push, south = wind->across_south * push;
    if (hangs) {
        float outward_east = sinf(plant->yaw), outward_south = cosf(plant->yaw);
        float outward = east * outward_east + south * outward_south, away = fmaxf(0, outward);
        float folded = away * away / fmaxf(1e-6f, hypotf(east, south));
        east += (folded - outward) * outward_east;
        south += (folded - outward) * outward_south;
    }
    float cap = fminf(1, wind->gust_at_most * strength * h / fmaxf(1e-6f, hypotf(east, south)));
    east *= cap;
    south *= cap;
    float left = sqrtf(fmaxf(0, h * h - east * east - south * south));
    point[0] += east;
    point[2] += south;
    point[1] += hangs && up < 0 ? h - left : left - h;
}

static float dot(const float a[3], const float b[3]) {
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}

// The plant's points in the sun's frame.
static void stand(const Planting *planting, const Plant *plant, const Mesh *mesh, float *out) {
    float cos_yaw = cosf(plant->yaw), sin_yaw = sinf(plant->yaw);
    for (uint32_t k = 0; k < mesh->verts; k++) {
        float x = mesh->position[3 * k] * plant->wide, y = mesh->position[3 * k + 1] * plant->high;
        float z = mesh->position[3 * k + 2] * plant->wide;
        float point[3] = {plant->root[0] + cos_yaw * x + sin_yaw * z, plant->root[1] + y,
                          plant->root[2] - sin_yaw * x + cos_yaw * z};
        if (planting->head->swayed) sway(&planting->head->wind, plant, mesh->weights[2 * k], point);
        for (int axis = 0; axis < 3; axis++)
            out[3 * k + axis] = dot(point, planting->head->frame[axis]);
    }
}

static int may_show(const Canvas *canvas, const SunPoint *sun, double point_m,
                    const float sphere[4]) {
    float centre[3] = {sphere[0], sphere[1], sphere[2]};
    double placed[3], reach = sphere[3] / point_m + 2;
    place_point(canvas, sun, point_m, centre, placed);
    return placed[0] + reach >= 0 && placed[0] - reach <= canvas->side
           && placed[1] + reach >= canvas->first_row && placed[1] - reach <= canvas->end_row;
}

// A one-sided triangle casts only where its front is to the sun: seen from there, its corners go
// round against the clock.
static int faces_the_sun(const float *a, const float *b, const float *c) {
    return (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0;
}

static void throw_mesh(const Canvas *canvas, const SunPoint *sun, const Planting *planting,
                       const Mesh *mesh, const float *stood) {
    for (uint32_t t = 0; t < mesh->tris; t++) {
        const uint32_t *corner = mesh->corner + 3 * t;
        const float *a = stood + 3ul * corner[0], *b = stood + 3ul * corner[1];
        const float *c = stood + 3ul * corner[2];
        if (mesh->one_sided && !faces_the_sun(a, b, c)) continue;
        double placed[3][3];
        place_point(canvas, sun, planting->point_m, a, placed[0]);
        place_point(canvas, sun, planting->point_m, b, placed[1]);
        place_point(canvas, sun, planting->point_m, c, placed[2]);
        if (mesh->picture < 0) {
            draw(canvas, placed, NULL, NULL);
            continue;
        }
        CutAt cut = {planting->pictures + mesh->picture,
                     {mesh->uv + 2ul * corner[0], mesh->uv + 2ul * corner[1],
                      mesh->uv + 2ul * corner[2]}};
        draw(canvas, placed, NULL, &cut);
    }
}

static void throw_plants(const Canvas *canvas, const SunPoint *sun, const void *things) {
    const Planting *planting = things;
    float *stood = allocate(planting->most_verts, 3 * sizeof(float));
    for (uint32_t i = 0; i < planting->head->plants; i++) {
        if (!may_show(canvas, sun, planting->point_m, planting->spheres[i])) continue;
        const Plant *plant = planting->plants + i;
        const Mesh *mesh = planting->meshes + plant->mesh;
        stand(planting, plant, mesh, stood);
        throw_mesh(canvas, sun, planting, mesh, stood);
    }
    free(stood);
}

static void measure_spheres(Planting *planting) {
    planting->spheres = allocate(planting->head->plants, sizeof *planting->spheres);
    for (uint32_t i = 0; i < planting->head->plants; i++) {
        const Plant *plant = planting->plants + i;
        const Mesh *mesh = planting->meshes + plant->mesh;
        float farthest = 0;
        for (uint32_t k = 0; k < mesh->verts; k++) {
            float x = mesh->position[3 * k] * plant->wide;
            float y = mesh->position[3 * k + 1] * plant->high;
            float z = mesh->position[3 * k + 2] * plant->wide;
            farthest = fmaxf(farthest, sqrtf(x * x + y * y + z * z));
        }
        for (int axis = 0; axis < 3; axis++)
            planting->spheres[i][axis] = dot(plant->root, planting->head->frame[axis]);
        planting->spheres[i][3] = farthest * (1 + CULL_SLACK) + CULL_SLACK;
    }
}

static void count_leaves(const Canvas *canvases, const SunPoint *suns, int many, void *tally) {
    Shade *shade = tally;
    const Square *square = shade->square;
#pragma omp parallel for schedule(dynamic, 16)
    for (int j = 0; j < square->side; j++) {
        for (int i = 0; i < square->side; i++) {
            size_t k = (size_t)j * square->side + i;
            float w = shade->first[k];
            if (w < HELD) continue;
            for (int b = 0; b < many; b++) {
                long at = looked_up(&canvases[b], &suns[b], square, i, j, w);
                if (at >= 0 && canvases[b].height[at] > w + LIFT_M) shade->dark[k]++;
            }
        }
    }
}

// The first leaf on each ray, towards the sun's middle.
static void write_leaves(const Square *square, const Planting *planting, const char *folder) {
    size_t cells = (size_t)square->side * square->side;
    float *height = allocate(cells, sizeof(float));
    Canvas whole = {height, square->side, 0, square->side, square->low_x, square->low_y};
    clear(&whole);
    const SunPoint middle = {.stretch = 1};
#pragma omp parallel for num_threads(square->threads) schedule(static, 1)
    for (int band = 0; band < square->threads; band++) {
        Canvas rows = whole;
        rows.first_row = (int)((long)square->side * band / square->threads);
        rows.end_row = (int)((long)square->side * (band + 1) / square->threads);
        throw_plants(&rows, &middle, planting);
    }
    write_values(folder, "leaf.f32", height, sizeof(float), cells);
    free(height);
}

static void write_shade(const Square *square, const Planting *planting, const float *first,
                        const char *folder) {
    size_t cells = (size_t)square->side * square->side;
    Shade shade = {square, first, allocate(cells, sizeof(uint16_t))};
    size_t held = cells * (sizeof *first + sizeof *shade.dark);
    sweep_the_disc(square, held, throw_plants, planting, count_leaves, &shade);
    uint8_t *left = allocate(cells, 1);
    for (size_t k = 0; k < cells; k++)
        left[k] = (uint8_t)lroundf(255.f * (1 - (float)shade.dark[k] / square->disc));
    write_values(folder, "plants.u8", left, 1, cells);
    free(left);
    free(shade.dark);
}

// ---- the scene ----------------------------------------------------------------------------------

static Picture *read_pictures(FILE *file, uint32_t count) {
    Picture *pictures = allocate(count, sizeof *pictures);
    for (uint32_t i = 0; i < count; i++) {
        uint32_t *size = take(file, 4, sizeof(uint32_t));
        pictures[i] = (Picture){size[0], size[1], size[2], size[3], NULL};
        pictures[i].held = take(file, (size_t)size[0] * size[1], 1);
        free(size);
    }
    return pictures;
}

static Mesh *read_meshes(FILE *file, uint32_t count, size_t *most_verts) {
    Mesh *meshes = allocate(count, sizeof *meshes);
    *most_verts = 0;
    for (uint32_t i = 0; i < count; i++) {
        uint32_t *head = take(file, 4, sizeof(uint32_t));
        Mesh *mesh = &meshes[i];
        *mesh = (Mesh){head[0], head[1], (int32_t)head[2], head[3], NULL, NULL, NULL, NULL};
        mesh->position = take(file, mesh->verts, 3 * sizeof(float));
        mesh->weights = take(file, mesh->verts, 2 * sizeof(float));
        mesh->uv = take(file, mesh->verts, 2 * sizeof(float));
        mesh->corner = take(file, mesh->tris, 3 * sizeof(uint32_t));
        if (mesh->verts > *most_verts) *most_verts = mesh->verts;
        free(head);
    }
    return meshes;
}

static void into_the_suns_frame(float *point, const float frame[3][3]) {
    float placed[3] = {dot(point, frame[0]), dot(point, frame[1]), dot(point, frame[2])};
    memcpy(point, placed, sizeof placed);
}

static void turn_the_soup(Soup *soup, const float frame[3][3]) {
    for (size_t k = 0; k < 3 * soup->solids; k++) into_the_suns_frame(soup->solid + 3 * k, frame);
    for (size_t t = 0; t < soup->cuts; t++)
        for (int q = 0; q < 3; q++) into_the_suns_frame(soup->cut[t].corner[q], frame);
}

int main(int argc, char **argv) {
    if (argc != 10)
        fail("usage: sun_record SCENE FOLDER SIDE POINT_M LOW_X LOW_Y MARGIN DISC THREADS");
    const char *folder = argv[2];
    Square square = {.side = atoi(argv[3]), .point_m = atof(argv[4]), .low_x = atol(argv[5]),
                     .low_y = atol(argv[6]), .margin = atoi(argv[7]), .disc = atoi(argv[8]),
                     .threads = atoi(argv[9])};
    if (square.side <= 0 || square.disc <= 0 || square.disc > UINT16_MAX || square.threads <= 0)
        fail("the square's numbers are out of range");
    omp_set_num_threads(square.threads);
    FILE *file = fopen(argv[1], "rb");
    if (!file) fail("the scene cannot be opened");
    Head *head = take(file, 1, sizeof *head);
    Picture *pictures = read_pictures(file, head->pictures);
    Soup soup = {head->solids, head->cuts, NULL, NULL, pictures};
    soup.solid = take(file, soup.solids, 9 * sizeof(float));
    soup.cut = take(file, soup.cuts, sizeof *soup.cut);
    Planting planting = {.head = head, .pictures = pictures, .point_m = square.point_m};
    planting.meshes = read_meshes(file, head->meshes, &planting.most_verts);
    planting.plants = take(file, head->plants, sizeof *planting.plants);
    fclose(file);

    square.ground_slope = -head->frame[1][1] / head->frame[2][1];
    turn_the_soup(&soup, head->frame);
    float *first = allocate((size_t)square.side * square.side, sizeof(float));
    measure_standing(&square, &soup, first, folder);
    free(soup.solid);
    free(soup.cut);
    measure_spheres(&planting);
    write_leaves(&square, &planting, folder);
    write_shade(&square, &planting, first, folder);
    return 0;
}

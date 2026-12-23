// For each point of a plant: does the city keep the sun from it, and if not, how far does its
// shadow travel until it meets the city? trace.py compiles and runs this.
//
// usage: trace SOUP RAYS OUT SUN_X SUN_Y SUN_Z REACH
//   SOUP  int64 n, then n triangles of 9 floats: what stops the sun
//   RAYS  points of 3 floats each
//   OUT   one float for each point: -1 where the city keeps the sun from it, else the distance to
//         what its shadow falls on, or REACH where it meets nothing that near
//   SUN   the direction to the sun, of length one
//
// The triangles are sorted into the cells of a grid, and a ray asks only the cells it crosses.
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#define CELL_M 2.0f
#define NEAREST_HIT_M 0.005f
// The shadow's ray starts this far toward the sun from its point. Each ray passes over what is
// nearer to its own start than NEAREST_HIT_M: without the overlap both would pass over a surface
// that close to the point, and the shadow of a line that begins at the ground would go through it.
#define OVERLAP_M (3 * NEAREST_HIT_M)
// A ray this little past a triangle's edge, as a share of the triangle, still hits it: rounding
// must not let a ray through between two triangles that share an edge.
#define EDGE_SHARE 1e-5f
#define SHADED -1.0f
#define CORNER_NUMBERS 9

typedef struct {
    long count;
    float *corners;
} Triangles;

typedef struct {
    float low[3];
    int cells[3];
    long *first;  // Cell k holds members[first[k]] to members[first[k + 1] - 1].
    int *members;
    const Triangles *triangles;
} Grid;

static void fail(const char *what) {
    fprintf(stderr, "trace: %s\n", what);
    exit(1);
}

static void *allocate(size_t count, size_t size) {
    void *memory = calloc(count ? count : 1, size);
    if (!memory) fail("out of memory");
    return memory;
}

static FILE *open_file(const char *path, const char *mode) {
    FILE *file = fopen(path, mode);
    if (!file) fail("a file cannot be opened");
    return file;
}

static void read_exactly(void *into, size_t size, size_t count, FILE *file) {
    if (fread(into, size, count, file) != count) fail("a file ends too early");
}

static Triangles read_triangles(const char *path) {
    FILE *file = open_file(path, "rb");
    int64_t count = 0;
    read_exactly(&count, sizeof count, 1, file);
    if (count <= 0 || count > INT32_MAX) fail("no triangles, or too many");
    Triangles triangles = {(long)count, allocate(count, CORNER_NUMBERS * sizeof(float))};
    read_exactly(triangles.corners, CORNER_NUMBERS * sizeof(float), count, file);
    fclose(file);
    return triangles;
}

static float *read_points(const char *path, long *count) {
    FILE *file = open_file(path, "rb");
    if (fseek(file, 0, SEEK_END)) fail("the points cannot be measured");
    *count = ftell(file) / (long)(3 * sizeof(float));
    rewind(file);
    float *points = allocate(*count, 3 * sizeof(float));
    read_exactly(points, 3 * sizeof(float), *count, file);
    fclose(file);
    return points;
}

static long cell_index(const Grid *grid, int x, int y, int z) {
    return ((long)y * grid->cells[2] + z) * grid->cells[0] + x;
}

// The cells that the box round a triangle touches.
static void cell_span(const Grid *grid, const float *corners, int low[3], int high[3]) {
    for (int axis = 0; axis < 3; axis++) {
        float a = corners[axis], b = corners[3 + axis], c = corners[6 + axis];
        low[axis] = (int)((fminf(a, fminf(b, c)) - grid->low[axis]) / CELL_M);
        high[axis] = (int)((fmaxf(a, fmaxf(b, c)) - grid->low[axis]) / CELL_M);
    }
}

static void measure_grid(Grid *grid) {
    float high[3] = {-INFINITY, -INFINITY, -INFINITY};
    for (int axis = 0; axis < 3; axis++) grid->low[axis] = INFINITY;
    for (long i = 0; i < 3 * grid->triangles->count; i++) {
        for (int axis = 0; axis < 3; axis++) {
            float value = grid->triangles->corners[3 * i + axis];
            grid->low[axis] = fminf(grid->low[axis], value);
            high[axis] = fmaxf(high[axis], value);
        }
    }
    for (int axis = 0; axis < 3; axis++) {
        grid->low[axis] -= 0.01f;
        grid->cells[axis] = (int)((high[axis] - grid->low[axis]) / CELL_M) + 1;
    }
}

// Counts the triangles of each cell two places ahead, sums the counts, and then fills each cell
// through the entry one ahead, which so ends up at the cell's own end.
static Grid build_grid(const Triangles *triangles) {
    Grid grid = {.triangles = triangles};
    measure_grid(&grid);
    long cells = (long)grid.cells[0] * grid.cells[1] * grid.cells[2];
    grid.first = allocate(cells + 2, sizeof(long));
    for (int filling = 0; filling < 2; filling++) {
        for (long i = 0; i < triangles->count; i++) {
            int low[3], high[3];
            cell_span(&grid, triangles->corners + CORNER_NUMBERS * i, low, high);
            for (int y = low[1]; y <= high[1]; y++)
                for (int z = low[2]; z <= high[2]; z++)
                    for (int x = low[0]; x <= high[0]; x++) {
                        long cell = cell_index(&grid, x, y, z);
                        if (filling)
                            grid.members[grid.first[cell + 1]++] = (int)i;
                        else
                            grid.first[cell + 2]++;
                    }
        }
        if (!filling) {
            for (long cell = 2; cell < cells + 2; cell++) grid.first[cell] += grid.first[cell - 1];
            grid.members = allocate(grid.first[cells + 1], sizeof(int));
        }
    }
    return grid;
}

static void cross(const float a[3], const float b[3], float out[3]) {
    out[0] = a[1] * b[2] - a[2] * b[1];
    out[1] = a[2] * b[0] - a[0] * b[2];
    out[2] = a[0] * b[1] - a[1] * b[0];
}

static float dot(const float a[3], const float b[3]) {
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
}

// The distance along the ray to the triangle, from either side; INFINITY where it misses.
static float distance_to(const float *corners, const float from[3], const float way[3]) {
    float first[3], second[3], offset[3], across[3], turned[3];
    for (int axis = 0; axis < 3; axis++) {
        first[axis] = corners[3 + axis] - corners[axis];
        second[axis] = corners[6 + axis] - corners[axis];
        offset[axis] = from[axis] - corners[axis];
    }
    cross(way, second, across);
    float determinant = dot(first, across);
    if (fabsf(determinant) < 1e-12f) return INFINITY;
    float u = dot(offset, across) / determinant;
    if (u < -EDGE_SHARE || u > 1 + EDGE_SHARE) return INFINITY;
    cross(offset, first, turned);
    float v = dot(way, turned) / determinant;
    if (v < -EDGE_SHARE || u + v > 1 + EDGE_SHARE) return INFINITY;
    float distance = dot(second, turned) / determinant;
    return distance > NEAREST_HIT_M ? distance : INFINITY;
}

// The distance to the nearest triangle on the ray, walking it cell by cell; `reach` where there is
// none that near.
static float first_hit(const Grid *grid, const float from[3], const float way[3], float reach) {
    int cell[3], step[3];
    float next[3], per_cell[3];  // Distances along the ray to the next cell, and across one.
    for (int axis = 0; axis < 3; axis++) {
        float place = (from[axis] - grid->low[axis]) / CELL_M;
        cell[axis] = (int)floorf(place);
        step[axis] = way[axis] > 0 ? 1 : -1;
        int crosses = fabsf(way[axis]) >= 1e-9f;
        per_cell[axis] = crosses ? CELL_M / fabsf(way[axis]) : INFINITY;
        float share = way[axis] > 0 ? cell[axis] + 1 - place : place - cell[axis];
        next[axis] = crosses ? share * per_cell[axis] : INFINITY;
    }
    float nearest = reach, entered = 0;
    while (entered < nearest) {
        int inside = 1;
        for (int axis = 0; axis < 3; axis++) {
            if (cell[axis] >= 0 && cell[axis] < grid->cells[axis]) continue;
            if (step[axis] > 0 ? cell[axis] >= 0 : cell[axis] < 0) return nearest;
            inside = 0;
        }
        if (inside) {
            long here = cell_index(grid, cell[0], cell[1], cell[2]);
            for (long j = grid->first[here]; j < grid->first[here + 1]; j++) {
                const float *corners = grid->triangles->corners + CORNER_NUMBERS * (long)grid->members[j];
                nearest = fminf(nearest, distance_to(corners, from, way));
            }
        }
        int axis = next[0] < next[1] ? (next[0] < next[2] ? 0 : 2) : (next[1] < next[2] ? 1 : 2);
        entered = next[axis];
        next[axis] += per_cell[axis];
        cell[axis] += step[axis];
    }
    return nearest;
}

// How far the shadow of a point in the sun goes; `reach` where it meets nothing that near.
static float shadow_distance(const Grid *grid, const float point[3], const float to_sun[3],
                             float reach) {
    float start[3], from_sun[3];
    for (int axis = 0; axis < 3; axis++) {
        start[axis] = point[axis] + OVERLAP_M * to_sun[axis];
        from_sun[axis] = -to_sun[axis];
    }
    float hit = first_hit(grid, start, from_sun, reach);
    return hit < reach ? fmaxf(hit - OVERLAP_M, 0) : reach;
}

int main(int argc, char **argv) {
    if (argc != 8) fail("usage: trace SOUP RAYS OUT SUN_X SUN_Y SUN_Z REACH");
    Triangles triangles = read_triangles(argv[1]);
    long count = 0;
    float *points = read_points(argv[2], &count);
    const float to_sun[3] = {strtof(argv[4], NULL), strtof(argv[5], NULL), strtof(argv[6], NULL)};
    const float reach = strtof(argv[7], NULL);
    Grid grid = build_grid(&triangles);
    float *found = allocate(count, sizeof(float));
#pragma omp parallel for schedule(dynamic, 5000)
    for (long i = 0; i < count; i++) {
        const float *point = points + 3 * i;
        int shaded = first_hit(&grid, point, to_sun, reach) < reach;
        found[i] = shaded ? SHADED : shadow_distance(&grid, point, to_sun, reach);
    }
    FILE *out = open_file(argv[3], "wb");
    if (fwrite(found, sizeof(float), count, out) != (size_t)count || fclose(out))
        fail("the distances cannot be written");
    return 0;
}

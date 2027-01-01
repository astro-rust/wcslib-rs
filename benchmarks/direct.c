/* The work of examples/throughput.rs with direct calls of WCSLIB.
 * scripts/benchmark.py builds and runs both programs. */
#define _POSIX_C_SOURCE 200809L
#include <limits.h>
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <wcs.h>
#include <wcshdr.h>

#define MAX_CARDS 64

struct header {
    char cards[80 * MAX_CARDS];
    int count;
};

static void check(int ok, const char *description)
{
    if (!ok) {
        fprintf(stderr, "%s\n", description);
        exit(EXIT_FAILURE);
    }
}

static double now(void)
{
    struct timespec time;
    check(clock_gettime(CLOCK_MONOTONIC, &time) == 0, "clock_gettime failed");
    return (double)time.tv_sec + (double)time.tv_nsec * 1e-9;
}

static void *allocate(size_t count, size_t size)
{
    void *memory = calloc(count, size);
    check(memory != NULL, "could not allocate the arrays");
    return memory;
}

static struct header read_header(const char *path)
{
    struct header header = {.count = 0};
    char line[82];
    FILE *file = fopen(path, "r");
    check(file != NULL, "run the benchmark from the root of the repository");
    memset(header.cards, ' ', sizeof(header.cards));
    while (fgets(line, sizeof(line), file)) {
        size_t length = strcspn(line, "\n");
        check(length <= 80 && header.count < MAX_CARDS, "the header is too long");
        memcpy(&header.cards[80 * header.count++], line, length);
    }
    fclose(file);
    return header;
}

static struct wcsprm *open_wcs(struct header *header, int *count)
{
    int rejected = 0;
    struct wcsprm *wcs = NULL;
    check(wcspih(header->cards, header->count, WCSHDR_none, 0, &rejected, count, &wcs) == 0 &&
              *count == 1 && wcsset(wcs) == 0,
          "the header has no usable WCS");
    return wcs;
}

static void measure(const char *image, struct wcsprm *wcs, int rows, int total)
{
    const int naxis = wcs->naxis;
    const size_t values = (size_t)naxis * (size_t)rows;
    double *pixels = allocate(values, sizeof(*pixels));
    double *world = allocate(values, sizeof(*world));
    double *back = allocate(values, sizeof(*back));
    double *intermediate = allocate(values, sizeof(*intermediate));
    double *phi = allocate(rows, sizeof(*phi));
    double *theta = allocate(rows, sizeof(*theta));
    int *status = allocate(rows, sizeof(*status));
    for (int i = 0; i < rows; ++i) {
        const double pixel[3] = {32.0 + i % 160 * 1.25, 32.0 + i / 160 % 160 * 1.25, 1.0 + i % 64};
        memcpy(&pixels[i * naxis], pixel, naxis * sizeof(*pixel));
    }

    const int repeats = total > rows ? total / rows : 1;
    for (int inverse = 0; inverse < 2; ++inverse) {
        const char *direction = inverse ? "inverse" : "forward";
        const double start = total ? now() : 0.0;
        for (int i = 0; i < repeats; ++i) {
            check((inverse ? wcss2p(wcs, rows, naxis, world, phi, theta, intermediate, back, status)
                           : wcsp2s(wcs, rows, naxis, pixels, intermediate, phi, theta, world,
                                    status)) == 0,
                  "a coordinate is invalid");
        }
        if (total) {
            const double time = (now() - start) * 1e9 / ((double)repeats * rows);
            printf("%s %s %d c %.1f\n", image, direction, rows, time);
        } else {
            for (int row = 0; row < rows; ++row) {
                check(status[row] == 0, "an invalid row was returned");
            }
            printf("%s %s %d", image, direction, rows);
            const double *output = inverse ? back : world;
            for (size_t i = 0; i < values; ++i) {
                check(isfinite(output[i]), "a coordinate is not finite");
                printf(" %.17g", output[i]);
            }
            printf("\n");
        }
    }
    free(status);
    free(theta);
    free(phi);
    free(intermediate);
    free(back);
    free(world);
    free(pixels);
}

int main(int argc, char **argv)
{
    int total = 1000000;
    if (argc > 1 && strcmp(argv[1], "--check") == 0) {
        total = 0; // One call per transformation, without timing.
    } else if (argc > 1) {
        char *end;
        long requested = strtol(argv[1], &end, 10);
        check(*end == '\0' && requested > 0 && requested <= INT_MAX,
              "give a positive number of rows");
        total = (int)requested;
    }
    const char *names[] = {"tan", "cube"};
    struct header headers[] = {read_header("examples/tan.hdr"), read_header("examples/cube.hdr")};
    int count;
    for (int image = 0; total && image < 2; ++image) {
        const int repeats = total > 250 ? total / 250 : 1;
        const double start = now();
        for (int i = 0; i < repeats; ++i) {
            struct wcsprm *wcs = open_wcs(&headers[image], &count);
            wcsvfree(&count, &wcs);
        }
        printf("%s header 1 c %.1f\n", names[image], (now() - start) * 1e9 / repeats);
    }
    for (int image = 0; image < 2; ++image) {
        struct wcsprm *wcs = open_wcs(&headers[image], &count);
        const int rows[] = {1, 10, 1000, 100000};
        for (int i = 0; i < 4; ++i) {
            measure(names[image], wcs, rows[i], total);
        }
        wcsvfree(&count, &wcs);
    }
}

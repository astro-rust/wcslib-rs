/* Direct WCSLIB benchmark on the data used by examples/throughput.rs. */
#define _POSIX_C_SOURCE 200809L
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <wcs.h>
#include <wcshdr.h>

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

static struct wcsprm *open_wcs(char *header, int cards, int *count)
{
    int rejected = 0;
    struct wcsprm *wcs = NULL;
    check(wcspih(header, cards, WCSHDR_strict, 0, &rejected, count, &wcs) == 0 &&
              rejected == 0 && *count == 1,
          "fixture did not parse into a single WCS");
    wcs->flag = 1;
    check(wcsset(wcs) == 0 && wcs->naxis == 2 && wcs->lng == 0 && wcs->lat == 1,
          "fixture is not a two-dimensional, longitude-first celestial WCS");
    return wcs;
}

static void transform(struct wcsprm *wcs, int size, int repeats)
{
    double *pixels = calloc(2 * size, sizeof(*pixels));
    double *world = calloc(2 * size, sizeof(*world));
    double *back = calloc(2 * size, sizeof(*back));
    double *image = calloc(2 * size, sizeof(*image));
    double *phi = calloc(size, sizeof(*phi));
    double *theta = calloc(size, sizeof(*theta));
    int *status = calloc(size, sizeof(*status));
    check(pixels && world && back && image && phi && theta && status,
          "could not allocate benchmark arrays");
    for (int i = 0; i < size; ++i) {
        pixels[2 * i] = 32.0 + (i % 160) * 1.25;
        pixels[2 * i + 1] = 32.0 + (i / 160 % 160) * 1.25;
    }

    double start = now();
    for (int i = 0; i < repeats; ++i) {
        check(wcsp2s(wcs, size, 2, pixels, image, phi, theta, world, status) == 0,
              "fixture contains an invalid pixel coordinate");
    }
    double forward = now() - start;
    start = now();
    for (int i = 0; i < repeats; ++i) {
        check(wcss2p(wcs, size, 2, world, phi, theta, image, back, status) == 0,
              "fixture contains an invalid world coordinate");
    }
    double inverse = now() - start;

    double rows = (double)size * repeats;
    int last = 2 * (size - 1);
    printf("%d %d %.1f %.1f %.9f %.9f %.9f %.9f\n", size, repeats,
           forward * 1e9 / rows, inverse * 1e9 / rows, world[last], world[last + 1],
           back[last], back[last + 1]);
    free(status);
    free(theta);
    free(phi);
    free(image);
    free(back);
    free(world);
    free(pixels);
}

int main(int argc, char **argv)
{
    int rows = 250000;
    if (argc > 1) {
        char *end;
        long requested = strtol(argv[1], &end, 10);
        check(*end == '\0' && requested > 0 && requested <= INT_MAX,
              "supply a positive target row count that fits in int");
        rows = (int)requested;
    }
    FILE *fixture = fopen("examples/tan.hdr", "r");
    check(fixture != NULL, "run the benchmark from the repository root");
    char header[80 * 32];
    char line[82];
    memset(header, ' ', sizeof(header));
    int cards = 0;
    while (fgets(line, sizeof(line), fixture)) {
        size_t length = strcspn(line, "\n");
        check(length <= 80 && cards < 32, "fixture exceeded its card limits");
        memcpy(&header[80 * cards++], line, length);
    }
    check(!ferror(fixture), "fixture read failed");
    fclose(fixture);

    int count;
    int repeats = rows >= 250 ? rows / 250 : 1;
    double start = now();
    for (int i = 0; i < repeats; ++i) {
        struct wcsprm *wcs = open_wcs(header, cards, &count);
        wcsvfree(&count, &wcs);
    }
    printf("parse_ns_per_header=%.1f\n", (now() - start) * 1e9 / repeats);
    puts("size repetitions forward_ns_per_row inverse_ns_per_row check_lon check_lat check_x check_y");
    struct wcsprm *wcs = open_wcs(header, cards, &count);
    const int sizes[] = {1, 16, 17, 32, 64, 128, 129, 1024, 1025, 100000};
    for (size_t i = 0; i < sizeof(sizes) / sizeof(sizes[0]); ++i) {
        int size = sizes[i];
        transform(wcs, size, rows >= size ? rows / size : 1);
    }
    wcsvfree(&count, &wcs);
}

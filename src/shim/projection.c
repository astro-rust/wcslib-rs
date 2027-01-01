// Access to struct prjprm of prj.h, for src/projection.rs.
#include "projection.h"

#include <stdlib.h>
#include <string.h>

// Values of a projection after prjset. src/projection.rs mirrors this as Info.
struct wcsr_prj_info {
    double r0;
    double phi0;
    double theta0;
    double x0;
    double y0;
    int category; // 1 to 8 in the order of ProjectionCategory
    int pvrange;
    int simplezen;
    int equiareal;
    int conformal;
    int global;
    int divergent;
    int bounds;
    char name[40];
    char code[8];
};

_Static_assert(sizeof(struct wcsr_prj_info) ==
                   5 * sizeof(double) + 8 * sizeof(int) + 48,
               "struct wcsr_prj_info must match Info in Rust");

int wcsr_prj_code_count(void)
{
    return prj_ncode;
}

const char *wcsr_prj_code(int index)
{
    return prj_codes[index];
}

const char *wcsr_prj_text(int status)
{
    return status >= 0 && status <= PRJERR_BAD_WORLD ? prj_errmsg[status] : NULL;
}

int wcsr_prj_kind(int status)
{
    switch (status) {
    case PRJERR_NULL_POINTER:
        return WCSR_KIND_NULL_POINTER;
    case PRJERR_BAD_PARAM:
        return WCSR_KIND_INVALID_PARAMETER;
    case PRJERR_BAD_PIX:
        return WCSR_KIND_INVALID_PIXEL;
    case PRJERR_BAD_WORLD:
        return WCSR_KIND_INVALID_WORLD;
    default:
        return WCSR_KIND_OTHER;
    }
}

void wcsr_prj_store(struct prjprm *projection,
                    const struct wcsr_prj_settings *settings)
{
    prjini(projection);
    memcpy(projection->code, settings->code, sizeof(projection->code));
    projection->r0 = settings->r0;
    for (int m = 0; m < WCSR_PVN; ++m) {
        if (settings->pv_given & (1u << m)) {
            projection->pv[m] = settings->pv[m];
        }
    }
    if (settings->fiducial_given) {
        projection->phi0 = settings->phi0;
        projection->theta0 = settings->theta0;
    }
    projection->bounds = settings->bounds;
}

void wcsr_prj_free(struct prjprm *projection)
{
    prjfree(projection);
    free(projection);
}

// Create and set up a projection.
int wcsr_prj_new(const struct wcsr_prj_settings *settings,
                 struct prjprm **output, struct wcsr_error *error)
{
    struct prjprm *projection = calloc(1, sizeof(*projection));
    if (projection == NULL) {
        return WCSR_NO_MEMORY;
    }
    wcsr_prj_store(projection, settings);
    const int status = prjset(projection);
    if (status != PRJERR_SUCCESS) {
        wcsr_copy_error(projection->err, error);
        wcsr_prj_free(projection);
        return status;
    }
    *output = projection;
    return PRJERR_SUCCESS;
}

struct prjprm *wcsr_prj_copy(const struct prjprm *projection)
{
    struct prjprm *copy = malloc(sizeof(*copy));
    if (copy != NULL) {
        // The error record is the only memory that a prjprm owns.
        *copy = *projection;
        copy->err = NULL;
    }
    return copy;
}

void wcsr_prj_info(const struct prjprm *projection, struct wcsr_prj_info *info)
{
    const int categories[] = {ZENITHAL,     CYLINDRICAL, PSEUDOCYLINDRICAL,
                              CONVENTIONAL, CONIC,       POLYCONIC,
                              QUADCUBE,     HEALPIX};
    memset(info, 0, sizeof(*info));
    info->r0 = projection->r0;
    info->phi0 = projection->phi0;
    info->theta0 = projection->theta0;
    info->x0 = projection->x0;
    info->y0 = projection->y0;
    for (int i = 0; i < 8; ++i) {
        if (projection->category == categories[i]) {
            info->category = i + 1;
        }
    }
    info->pvrange = projection->pvrange;
    info->simplezen = projection->simplezen;
    info->equiareal = projection->equiareal;
    info->conformal = projection->conformal;
    info->global = projection->global;
    info->divergent = projection->divergent;
    info->bounds = projection->bounds;
    wcsr_copy_text(info->name, projection->name, sizeof(info->name));
    wcsr_copy_text(info->code, projection->code, sizeof(projection->code));
}

// Rust checks that index is below WCSR_PVN.
double wcsr_prj_pv(const struct prjprm *projection, int index)
{
    return projection->pv[index];
}

void wcsr_prj_set_bounds(struct prjprm *projection, int bounds)
{
    projection->bounds = bounds;
}

int wcsr_prj_print(const struct prjprm *projection)
{
    return prjprt(projection);
}

// Transform count pairs. Returns 0 also if single points are invalid (then
// their stat is nonzero), otherwise the status of the failed call.
int wcsr_prj_transform(struct prjprm *projection, int to_native, int count,
                       const double *input, double *output, int *stat,
                       struct wcsr_error *error)
{
    const int status =
        to_native ? prjx2s(projection, count, 0, 2, 2, input, input + 1,
                           output, output + 1, stat)
                  : prjs2x(projection, count, 0, 2, 2, input, input + 1,
                           output, output + 1, stat);
    if (status == PRJERR_SUCCESS || status == PRJERR_BAD_PIX ||
        status == PRJERR_BAD_WORLD) {
        return PRJERR_SUCCESS;
    }
    wcsr_copy_error(projection->err, error);
    return status;
}

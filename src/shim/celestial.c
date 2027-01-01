// Access to struct celprm of cel.h, for src/celestial.rs.
#include "projection.h"

#include <cel.h>
#include <stdlib.h>

// Settings of a celestial transformation besides the projection.
// src/celestial.rs mirrors this as Settings.
struct wcsr_cel_settings {
    double reference[2];
    double lonpole;
    double latpole;
    double phi0;
    double theta0;
    int lonpole_given;
    int latpole_given;
    int phi0_given;
    int theta0_given;
    int offset;
    int reserved;
};

_Static_assert(sizeof(struct wcsr_cel_settings) ==
                   6 * sizeof(double) + 6 * sizeof(int),
               "struct wcsr_cel_settings must match Settings in Rust");

// Values after celset. src/celestial.rs mirrors this as Info.
struct wcsr_cel_info {
    double reference[4];
    double phi0;
    double theta0;
    double euler[5];
    int offset;
    int latpreq;
    int isolat;
    int reserved;
};

_Static_assert(sizeof(struct wcsr_cel_info) ==
                   11 * sizeof(double) + 4 * sizeof(int),
               "struct wcsr_cel_info must match Info in Rust");

const char *wcsr_cel_text(int status)
{
    return status >= 0 && status <= CELERR_BAD_WORLD ? cel_errmsg[status] : NULL;
}

int wcsr_cel_kind(int status)
{
    switch (status) {
    case CELERR_NULL_POINTER:
        return WCSR_KIND_NULL_POINTER;
    case CELERR_BAD_PARAM:
        return WCSR_KIND_INVALID_PARAMETER;
    case CELERR_BAD_COORD_TRANS:
        return WCSR_KIND_INVALID_TRANSFORMATION;
    case CELERR_ILL_COORD_TRANS:
        return WCSR_KIND_ILL_CONDITIONED_TRANSFORMATION;
    case CELERR_BAD_PIX:
        return WCSR_KIND_INVALID_PIXEL;
    case CELERR_BAD_WORLD:
        return WCSR_KIND_INVALID_WORLD;
    default:
        return WCSR_KIND_OTHER;
    }
}

// celset replaces the message of prjset by a general text. Prefer the record
// of the projection, under the status of celset.
static void copy_error(const struct celprm *celestial, int status,
                       struct wcsr_error *error)
{
    if (status == CELERR_BAD_PARAM && celestial->prj.err != NULL) {
        wcsr_copy_error(celestial->prj.err, error);
        error->status = status;
    } else {
        wcsr_copy_error(celestial->err, error);
    }
}

void wcsr_cel_free(struct celprm *celestial)
{
    celfree(celestial);
    free(celestial);
}

// Create and set up a celestial transformation.
int wcsr_cel_new(const struct wcsr_prj_settings *projection,
                 const struct wcsr_cel_settings *settings,
                 struct celprm **output, struct wcsr_error *error)
{
    struct celprm *celestial = calloc(1, sizeof(*celestial));
    if (celestial == NULL) {
        return WCSR_NO_MEMORY;
    }
    celini(celestial);
    wcsr_prj_store(&celestial->prj, projection);
    celestial->offset = settings->offset;
    celestial->ref[0] = settings->reference[0];
    celestial->ref[1] = settings->reference[1];
    if (settings->lonpole_given) {
        celestial->ref[2] = settings->lonpole;
    }
    if (settings->latpole_given) {
        celestial->ref[3] = settings->latpole;
    }
    if (settings->phi0_given) {
        celestial->phi0 = settings->phi0;
    }
    if (settings->theta0_given) {
        celestial->theta0 = settings->theta0;
    }
    const int status = celset(celestial);
    if (status != CELERR_SUCCESS) {
        copy_error(celestial, status, error);
        wcsr_cel_free(celestial);
        return status;
    }
    *output = celestial;
    return CELERR_SUCCESS;
}

struct celprm *wcsr_cel_copy(const struct celprm *celestial)
{
    struct celprm *copy = malloc(sizeof(*copy));
    if (copy != NULL) {
        // The two error records are the only memory that a celprm owns.
        *copy = *celestial;
        copy->err = NULL;
        copy->prj.err = NULL;
    }
    return copy;
}

struct prjprm *wcsr_cel_projection(const struct celprm *celestial)
{
    return wcsr_prj_copy(&celestial->prj);
}

void wcsr_cel_info(const struct celprm *celestial, struct wcsr_cel_info *info)
{
    for (int i = 0; i < 4; ++i) {
        info->reference[i] = celestial->ref[i];
    }
    info->phi0 = celestial->phi0;
    info->theta0 = celestial->theta0;
    for (int i = 0; i < 5; ++i) {
        info->euler[i] = celestial->euler[i];
    }
    info->offset = celestial->offset;
    info->latpreq = celestial->latpreq;
    info->isolat = celestial->isolat;
    info->reserved = 0;
}

void wcsr_cel_set_bounds(struct celprm *celestial, int bounds)
{
    celestial->prj.bounds = bounds;
}

int wcsr_cel_print(const struct celprm *celestial)
{
    return celprt(celestial);
}

// Transform count pairs. phi and theta have room for count values each.
// Returns 0 also if single points are invalid (then their stat is nonzero),
// otherwise the status of the failed call.
int wcsr_cel_transform(struct celprm *celestial, int to_sky, int count,
                       const double *input, double *phi, double *theta,
                       double *output, int *stat, struct wcsr_error *error)
{
    const int status =
        to_sky ? celx2s(celestial, count, 0, 2, 2, input, input + 1, phi,
                        theta, output, output + 1, stat)
               : cels2x(celestial, count, 0, 2, 2, input, input + 1, phi,
                        theta, output, output + 1, stat);
    if (status == CELERR_SUCCESS || status == CELERR_BAD_PIX ||
        status == CELERR_BAD_WORLD) {
        return CELERR_SUCCESS;
    }
    copy_error(celestial, status, error);
    return status;
}

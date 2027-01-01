// Operations on a whole struct wcsprm that is set up.
//
// Functions that can fail return a WCSLIB status, or -1 if the shim itself
// could not allocate.
#include "wcsr.h"

#include <stdlib.h>
#include <wcslimits.h>

void wcsr_free(struct wcsprm *wcs);

// Name CNAMEia of axis index, 72 characters, or null.
const char *wcsr_ops_cname(const struct wcsprm *wcs, int index)
{
    return wcs->cname != NULL ? wcs->cname[index] : NULL;
}

// Extract the axes with the given distinct one-based numbers, zero for a new
// axis. WCSLIB can write to axes. The result is not set up.
int wcsr_ops_sub(const struct wcsprm *wcs, int count, int *axes,
                 struct wcsprm **output, struct wcsr_error *error)
{
    // Face, longitude and latitude of a quad-cube belong together. Without the
    // face, WCSLIB takes each position to be on the same one.
    if (wcs->cubeface >= 0) {
        int parts = 0;
        for (int i = 0; i < count; ++i) {
            const int axis = axes[i] - 1;
            parts += axis >= 0
                     && (axis == wcs->cubeface || axis == wcs->lng || axis == wcs->lat);
        }
        if (parts == 1 || parts == 2) {
            memset(error, 0, sizeof(*error));
            error->status = WCSERR_NON_SEPARABLE;
            wcsr_copy_text(error->message,
                           "The CUBEFACE axis is not separable from the celestial axes",
                           sizeof(error->message));
            return WCSERR_NON_SEPARABLE;
        }
    }

    struct wcsprm *sub = calloc(1, sizeof(*sub));
    if (sub == NULL) {
        return -1;
    }
    sub->flag = -1;
    int status = wcssub(1, wcs, &count, axes, sub);
    if (status) {
        wcsr_copy_error(sub->err, error);
        wcsr_free(sub);
        return status;
    }
    *output = sub;
    return 0;
}

int wcsr_ops_compare(const struct wcsprm *a, const struct wcsprm *b,
                     int ignore_ancillary, int ignore_tiling, int ignore_crpix,
                     double tolerance, int *equal)
{
    int flags = (ignore_ancillary ? WCSCOMPARE_ANCILLARY : 0) |
                (ignore_tiling ? WCSCOMPARE_TILING : 0) |
                (ignore_crpix ? WCSCOMPARE_CRPIX : 0);
    return wcscompare(flags, tolerance, a, b, equal);
}

// world, intermediate and pixel hold naxis values.
int wcsr_ops_mix(struct wcsprm *wcs, int pixel_axis, int latitude_given,
                 const double span[2], double step, int halvings, double *world,
                 double *phi, double *theta, double *intermediate, double *pixel,
                 struct wcsr_error *error)
{
    double native_lng[NAXMAX] = {0.0}, native_lat[NAXMAX] = {0.0};
    int status = wcsmix(wcs, pixel_axis, latitude_given ? 2 : 1, span, step, halvings,
                        world, native_lng, native_lat, intermediate, pixel);
    *phi = native_lng[0];
    *theta = native_lat[0];
    if (status) {
        wcsr_copy_error(wcs->err, error);
    }
    return status;
}

int wcsr_ops_get_bounds(const struct wcsprm *wcs)
{
    return wcs->cel.prj.bounds;
}

void wcsr_ops_set_bounds(struct wcsprm *wcs, int bounds)
{
    wcsbchk(wcs, bounds);
}

// The struct must be discarded after an error.
int wcsr_ops_translate_spectral(struct wcsprm *wcs, char ctype[9],
                                struct wcsr_error *error)
{
    int axis = -1;
    int status = wcssptr(wcs, &axis, ctype);
    if (status) {
        // The record of the spectral routines has the cause, with a status of
        // their own.
        wcsr_copy_error(wcs->spc.err != NULL ? wcs->spc.err : wcs->err, error);
        error->status = status;
    }
    return status;
}

// The struct must be discarded after an error. A null radesys, an equinox of
// zero and a null alternate keep the values.
int wcsr_ops_change_celestial(struct wcsprm *wcs, double lng2p1, double lat2p1,
                              double lng1p2, const char *lng, const char *lat,
                              const char *radesys, double equinox,
                              struct wcsr_error *error)
{
    int status = wcsccs(wcs, lng2p1, lat2p1, lng1p2, lng, lat, radesys, equinox, NULL);
    if (status) {
        wcsr_copy_error(wcs->err, error);
    }
    return status;
}

int wcsr_ops_print(const struct wcsprm *wcs)
{
    return wcsprt(wcs);
}

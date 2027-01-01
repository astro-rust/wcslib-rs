// struct wcsprm: life cycle, setup, transforms and the keywords needed to
// build a WCS.
//
// Functions that can fail return a WCSLIB status, or WCSR_NO_MEMORY if the
// shim itself could not allocate.
#include "wcsr.h"

#include <dis.h>
#include <stdio.h>
#include <stdlib.h>
#include <tab.h>
#include <wcshdr.h>
#include <wcslimits.h>

enum { WCSR_NO_MEMORY = -1 };

int wcsr_wcs_kind(int status)
{
    switch (status) {
    case WCSERR_NULL_POINTER:
        return WCSR_KIND_NULL_POINTER;
    case WCSERR_MEMORY:
        return WCSR_KIND_MEMORY;
    case WCSERR_SINGULAR_MTX:
        return WCSR_KIND_SINGULAR_MATRIX;
    case WCSERR_BAD_CTYPE:
        return WCSR_KIND_INCONSISTENT_AXIS_TYPES;
    case WCSERR_BAD_PARAM:
        return WCSR_KIND_INVALID_PARAMETER;
    case WCSERR_BAD_COORD_TRANS:
        return WCSR_KIND_INVALID_TRANSFORMATION;
    case WCSERR_ILL_COORD_TRANS:
        return WCSR_KIND_ILL_CONDITIONED_TRANSFORMATION;
    case WCSERR_BAD_PIX:
        return WCSR_KIND_INVALID_PIXEL;
    case WCSERR_BAD_WORLD:
    case WCSERR_BAD_WORLD_COORD:
        return WCSR_KIND_INVALID_WORLD;
    case WCSERR_NO_SOLUTION:
        return WCSR_KIND_NO_SOLUTION;
    case WCSERR_BAD_SUBIMAGE:
        return WCSR_KIND_INVALID_SUBIMAGE;
    case WCSERR_NON_SEPARABLE:
        return WCSR_KIND_NON_SEPARABLE_SUBIMAGE;
    case WCSERR_UNSET:
        return WCSR_KIND_UNSET;
    default:
        return WCSR_KIND_OTHER;
    }
}

const char *wcsr_wcs_text(int status)
{
    return status >= 0 && status <= WCSERR_UNSET ? wcs_errmsg[status] : NULL;
}

int wcsr_wcshdr_kind(int status)
{
    switch (status) {
    case WCSHDRERR_NULL_POINTER:
        return WCSR_KIND_NULL_POINTER;
    case WCSHDRERR_MEMORY:
        return WCSR_KIND_MEMORY;
    case WCSHDRERR_BAD_COLUMN:
    case WCSHDRERR_BAD_NAXIS:
        return WCSR_KIND_INVALID_PARAMETER;
    case WCSHDRERR_PARSER:
        return WCSR_KIND_PARSER;
    case WCSHDRERR_BAD_TABULAR_PARAMS:
        return WCSR_KIND_INVALID_TABLE;
    default:
        return WCSR_KIND_OTHER;
    }
}

const char *wcsr_wcshdr_text(int status)
{
    return status >= 0 && status <= WCSHDRERR_BAD_NAXIS
               ? wcshdr_errmsg[status]
               : NULL;
}

// Life cycle -----------------------------------------------------------------

int wcsr_max_axes(void)
{
    return NAXMAX;
}

void wcsr_free(struct wcsprm *wcs)
{
    wcsfree(wcs);
    free(wcs);
}

static struct wcsprm *allocate(void)
{
    struct wcsprm *wcs = calloc(1, sizeof(*wcs));
    if (wcs != NULL) {
        wcs->flag = -1;
    }
    return wcs;
}

static int finish(struct wcsprm *wcs, int status, struct wcsprm **output,
                  struct wcsr_error *error)
{
    if (status) {
        wcsr_copy_error(wcs->err, error);
        wcsr_free(wcs);
        return status;
    }
    *output = wcs;
    return 0;
}

int wcsr_new(int naxis, struct wcsprm **output, struct wcsr_error *error)
{
    struct wcsprm *wcs = allocate();
    if (wcs == NULL) {
        return WCSR_NO_MEMORY;
    }
    return finish(wcs, wcsinit(1, naxis, wcs, 0, 0, 0), output, error);
}

// Deep copy. The copy is not set up. WCSLIB leaves out wtb.
int wcsr_copy(const struct wcsprm *source, struct wcsprm **output,
              struct wcsr_error *error)
{
    struct wcsprm *wcs = allocate();
    if (wcs == NULL) {
        return WCSR_NO_MEMORY;
    }
    return finish(wcs, wcssub(1, source, NULL, NULL, wcs), output, error);
}

// Forget the errors of earlier calls in the parts of wcs.
static void clear_errors(struct wcsprm *wcs)
{
    wcserr_clear(&wcs->err);
    wcserr_clear(&wcs->cel.prj.err);
    wcserr_clear(&wcs->cel.err);
    wcserr_clear(&wcs->spc.err);
    wcserr_clear(&wcs->lin.err);
    if (wcs->lin.dispre != NULL) {
        wcserr_clear(&wcs->lin.dispre->err);
    }
    if (wcs->lin.disseq != NULL) {
        wcserr_clear(&wcs->lin.disseq->err);
    }
    for (int itab = 0; itab < wcs->ntab; ++itab) {
        wcserr_clear(&wcs->tab[itab].err);
    }
}

// Copy the error of a failed setup. The record of the innermost part has the
// cause, and those around it often only the general text of their status.
static void copy_cause(const struct wcsprm *wcs, int status, struct wcsr_error *error)
{
    const struct wcserr *parts[6] = {
        wcs->cel.prj.err,
        wcs->cel.err,
        wcs->spc.err,
        wcs->lin.dispre != NULL ? wcs->lin.dispre->err : NULL,
        wcs->lin.disseq != NULL ? wcs->lin.disseq->err : NULL,
        wcs->lin.err,
    };
    const struct wcserr *cause = NULL;
    for (int i = 0; i < 6 && cause == NULL; ++i) {
        cause = parts[i];
    }
    for (int itab = 0; itab < wcs->ntab && cause == NULL; ++itab) {
        cause = wcs->tab[itab].err;
    }
    wcsr_copy_error(cause != NULL ? cause : wcs->err, error);
    error->status = status;
}

// WCSLIB refuses such an axis in every transform.
static int check_logarithmic(struct wcsprm *wcs, struct wcsr_error *error)
{
    for (int i = 0; i < wcs->naxis; ++i) {
        if (wcs->types[i] / 100 % 10 == 4 && wcs->crval[i] <= 0.0) {
            memset(error, 0, sizeof(*error));
            error->status = WCSERR_BAD_PARAM;
            snprintf(error->message, sizeof(error->message),
                     "The logarithmic axis %d needs a positive CRVAL", i + 1);
            return WCSERR_BAD_PARAM;
        }
    }
    return 0;
}

// Set up in bypass mode: later calls into WCSLIB do not repeat the setup.
int wcsr_set(struct wcsprm *wcs, struct wcsr_error *error)
{
    // wcstab() copied these when it derived the tables.
    for (int itab = 0; itab < wcs->ntab; ++itab) {
        struct tabprm *tab = wcs->tab + itab;
        for (int m = 0; m < tab->M; ++m) {
            tab->crval[m] = wcs->crval[tab->map[m]];
        }
    }
    clear_errors(wcs);
    wcs->flag = 1;
    int status = wcsset(wcs);
    if (status) {
        copy_cause(wcs, status, error);
    } else {
        status = check_logarithmic(wcs, error);
    }
    if (status) {
        wcs->flag = 0;
    }
    return status;
}

void wcsr_unset(struct wcsprm *wcs)
{
    wcs->flag = 0;
}

// Transforms -----------------------------------------------------------------

// Transform count rows of naxis values each. A status that only reports
// invalid rows becomes 0, because row_status has the details. For any other
// status see wcsr_last_error().
int wcsr_transform(struct wcsprm *wcs, int inverse, int count, const double *input,
                   double *output, double *intermediate, double *phi, double *theta,
                   int *row_status)
{
    int status = inverse ? wcss2p(wcs, count, wcs->naxis, input, phi, theta,
                                  intermediate, output, row_status)
                         : wcsp2s(wcs, count, wcs->naxis, input, intermediate, phi,
                                  theta, output, row_status);
    if (status == (inverse ? WCSERR_BAD_WORLD : WCSERR_BAD_PIX)) {
        return 0;
    }
    return status;
}

// The error of the last call. This is a function of its own because the record
// is large in comparison to the transform of one row.
void wcsr_last_error(const struct wcsprm *wcs, struct wcsr_error *error)
{
    wcsr_copy_error(wcs->err, error);
}

// Derived values -------------------------------------------------------------

int wcsr_get_naxis(const struct wcsprm *wcs) { return wcs->naxis; }
int wcsr_get_lng(const struct wcsprm *wcs) { return wcs->lng; }
int wcsr_get_lat(const struct wcsprm *wcs) { return wcs->lat; }
int wcsr_get_spec(const struct wcsprm *wcs) { return wcs->spec; }
int wcsr_get_time(const struct wcsprm *wcs) { return wcs->time; }
int wcsr_get_cubeface(const struct wcsprm *wcs) { return wcs->cubeface; }
int wcsr_get_ntab(const struct wcsprm *wcs) { return wcs->ntab; }
const int *wcsr_get_types(const struct wcsprm *wcs) { return wcs->types; }

int wcsr_has_distortion(const struct wcsprm *wcs)
{
    return wcs->lin.dispre != NULL || wcs->lin.disseq != NULL;
}

// Keywords -------------------------------------------------------------------

WCSR_AXIS_DOUBLES(crpix)
WCSR_AXIS_DOUBLES(cdelt)
WCSR_AXIS_DOUBLES(crval)
WCSR_AXIS_DOUBLES(crota)
WCSR_DOUBLES(pc, (size_t)wcs->naxis * (size_t)wcs->naxis)
WCSR_DOUBLES(cd, (size_t)wcs->naxis * (size_t)wcs->naxis)
WCSR_AXIS_TEXTS(cunit)
WCSR_AXIS_TEXTS(ctype)
WCSR_DOUBLE(lonpole)
WCSR_DOUBLE(latpole)
WCSR_DOUBLE(restfrq)
WCSR_DOUBLE(restwav)
WCSR_DOUBLE(equinox)
WCSR_INT(altlin)
WCSR_INT(velref)
WCSR_TEXT(wcsname)
WCSR_TEXT(radesys)
WCSR_TEXT(specsys)

int wcsr_get_alt(const struct wcsprm *wcs)
{
    return wcs->alt[0];
}

void wcsr_set_alt(struct wcsprm *wcs, int key)
{
    memset(wcs->alt, 0, sizeof(wcs->alt));
    wcs->alt[0] = (char)key;
    wcs->flag = 0;
}

_Static_assert(sizeof(((struct pscard *)0)->value) == 72, "pscard value size");

int wcsr_get_npv(const struct wcsprm *wcs) { return wcs->npv; }
int wcsr_get_nps(const struct wcsprm *wcs) { return wcs->nps; }

void wcsr_get_pv(const struct wcsprm *wcs, int index, int *axis, int *parameter,
                 double *value)
{
    *axis = wcs->pv[index].i;
    *parameter = wcs->pv[index].m;
    *value = wcs->pv[index].value;
}

const char *wcsr_get_ps(const struct wcsprm *wcs, int index, int *axis, int *parameter)
{
    *axis = wcs->ps[index].i;
    *parameter = wcs->ps[index].m;
    return wcs->ps[index].value;
}

// Replace all PV cards by count zeroed ones, to be filled by wcsr_set_pv().
int wcsr_resize_pv(struct wcsprm *wcs, int count)
{
    struct pvcard *cards = NULL;
    if (count > 0 && (cards = calloc((size_t)count, sizeof(*cards))) == NULL) {
        return WCSR_NO_MEMORY;
    }
    // WCSLIB owns the array through m_pv.
    free(wcs->m_pv);
    wcs->pv = wcs->m_pv = cards;
    wcs->npv = wcs->npvmax = count;
    wcs->flag = 0;
    return 0;
}

void wcsr_set_pv(struct wcsprm *wcs, int index, int axis, int parameter, double value)
{
    wcs->pv[index].i = axis;
    wcs->pv[index].m = parameter;
    wcs->pv[index].value = value;
}

// As wcsr_resize_pv() for the PS cards.
int wcsr_resize_ps(struct wcsprm *wcs, int count)
{
    struct pscard *cards = NULL;
    if (count > 0 && (cards = calloc((size_t)count, sizeof(*cards))) == NULL) {
        return WCSR_NO_MEMORY;
    }
    free(wcs->m_ps);
    wcs->ps = wcs->m_ps = cards;
    wcs->nps = wcs->npsmax = count;
    wcs->flag = 0;
    return 0;
}

void wcsr_set_ps(struct wcsprm *wcs, int index, int axis, int parameter,
                 const char *field)
{
    wcs->ps[index].i = axis;
    wcs->ps[index].m = parameter;
    memcpy(wcs->ps[index].value, field, sizeof(wcs->ps[index].value));
}

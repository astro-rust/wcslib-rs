// Repair of non-standard keyvalues: wcsfix.h.
//
// The functions return the status of the WCSLIB function and leave the
// struct marked as changed.
#include "wcsr.h"

#include <math.h>
#include <wcsfix.h>
#include <wcsmath.h>

_Static_assert(CDFIX == 0 && DATFIX == 1 && OBSFIX == 2 && UNITFIX == 3 && SPCFIX == 4
                   && CELFIX == 5 && CYLFIX == 6,
               "enum Fixer in src/fix.rs has the order of wcsfix.h");

int wcsr_fix_kind(int status)
{
    switch (status) {
    case FIXERR_NULL_POINTER:
        return WCSR_KIND_NULL_POINTER;
    case FIXERR_MEMORY:
        return WCSR_KIND_MEMORY;
    case FIXERR_SINGULAR_MTX:
        return WCSR_KIND_SINGULAR_MATRIX;
    case FIXERR_BAD_CTYPE:
        return WCSR_KIND_INCONSISTENT_AXIS_TYPES;
    case FIXERR_BAD_PARAM:
        return WCSR_KIND_INVALID_PARAMETER;
    case FIXERR_BAD_COORD_TRANS:
        return WCSR_KIND_INVALID_TRANSFORMATION;
    case FIXERR_ILL_COORD_TRANS:
        return WCSR_KIND_ILL_CONDITIONED_TRANSFORMATION;
    case FIXERR_BAD_CORNER_PIX:
    case FIXERR_NO_REF_PIX_COORD:
        return WCSR_KIND_INVALID_PIXEL;
    case FIXERR_NO_REF_PIX_VAL:
        return WCSR_KIND_INVALID_WORLD;
    default:
        return WCSR_KIND_OTHER;
    }
}

const char *wcsr_fix_text(int status)
{
    return status >= 0 && status <= FIXERR_NO_REF_PIX_VAL ? wcsfix_errmsg[status] : NULL;
}

int wcsr_fix_no_change(void)
{
    return FIXERR_NO_CHANGE;
}

// Take the message out of wcs->err. Its own status marks the kind of repair
// and can differ from the returned one, so record the returned one.
static int finish(struct wcsprm *wcs, int status, struct wcsr_error *error)
{
    int relevant = status > 0
                   || (status == 0 && wcs->err != NULL && wcs->err->status < 0);
    if (relevant) {
        wcsr_copy_error(wcs->err, error);
        error->status = status;
    }
    wcserr_clear(&wcs->err);
    wcs->flag = 0;
    return status;
}

// Run one function. control is the ctrl argument of obsfix or unitfix, naxis
// has the axis lengths for cylfix.
int wcsr_fix(struct wcsprm *wcs, int fixer, int control, const int *naxis,
             struct wcsr_error *error)
{
    int status = FIXERR_NO_CHANGE;
    wcserr_clear(&wcs->err);
    switch (fixer) {
    case CDFIX:
        status = cdfix(wcs);
        break;
    case DATFIX:
        status = datfix(wcs);
        break;
    case OBSFIX:
        status = obsfix(control, wcs);
        break;
    case UNITFIX:
        status = unitfix(control, wcs);
        break;
    case SPCFIX:
        status = spcfix(wcs);
        break;
    case CELFIX:
        status = celfix(wcs);
        break;
    case CYLFIX:
        status = cylfix(naxis, wcs);
        break;
    }
    return finish(wcs, status, error);
}

// Split CDi_j. The result is in use as PCi_j and CDELTi. celestial tells
// whether the angles are defined.
int wcsr_split_cd(struct wcsprm *wcs, int recompose, int permute, double angles[2],
                  int *celestial, struct wcsr_error *error)
{
    wcserr_clear(&wcs->err);
    int status = wcspcx(wcs, recompose, permute, angles);
    *celestial = wcs->lng >= 0 && wcs->lat >= 0;
    if (status == 0) {
        wcs->altlin = 1;
    }
    return finish(wcs, status, error);
}

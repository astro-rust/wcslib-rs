// Access to struct disprm of dis.h, for src/distortion.rs and src/linear.rs.
#include "wcsr.h"

#include <math.h>
#include <stdlib.h>
#include <dis.h>

int wcsr_dis_kind(int status)
{
    switch (status) {
    case DISERR_NULL_POINTER:
        return WCSR_KIND_NULL_POINTER;
    case DISERR_MEMORY:
        return WCSR_KIND_MEMORY;
    case DISERR_BAD_PARAM:
        return WCSR_KIND_INVALID_PARAMETER;
    case DISERR_DISTORT:
    case DISERR_DEDISTORT:
        return WCSR_KIND_DISTORTION;
    default:
        return WCSR_KIND_OTHER;
    }
}

const char *wcsr_dis_text(int status)
{
    return status >= DISERR_NULL_POINTER && status <= DISERR_DEDISTORT
               ? dis_errmsg[status]
               : NULL;
}

void wcsr_dis_free(struct disprm *dis)
{
    if (dis != NULL) {
        disfree(dis);
        free(dis);
    }
}

// Allocate parameters for naxis axes and at most records records.
int wcsr_dis_new(int naxis, int records, struct disprm **output,
                 struct wcsr_error *error)
{
    *output = NULL;
    struct disprm *dis = calloc(1, sizeof(*dis));
    if (dis == NULL) {
        return DISERR_MEMORY;
    }
    dis->flag = -1;
    const int status = disinit(1, naxis, dis, records);
    if (status != 0) {
        wcsr_copy_error(dis->err, error);
        wcsr_dis_free(dis);
        return status;
    }
    *output = dis;
    return 0;
}

int wcsr_dis_copy(const struct disprm *source, struct disprm **output,
                  struct wcsr_error *error)
{
    int status = wcsr_dis_new(source->naxis, source->ndpmax, output, error);
    if (status == 0) {
        status = discpy(1, source, *output);
        if (status == 0) {
            status = disset(*output);
        }
        if (status != 0) {
            wcsr_copy_error((*output)->err, error);
            wcsr_dis_free(*output);
            *output = NULL;
        }
    }
    return status;
}

// Set the type and the maximum correction of the zero-based axis.
void wcsr_dis_set_axis(struct disprm *dis, int axis, const char *type,
                       double maximum)
{
    memcpy(dis->dtype[axis], type, 72);
    dis->maxdis[axis] = maximum;
}

void wcsr_dis_set_total(struct disprm *dis, double maximum)
{
    dis->totdis = maximum;
}

// Append a record. keyword is "DP" or "DQ", axis is zero-based.
void wcsr_dis_add_record(struct disprm *dis, const char *keyword, int axis,
                         const char *field, int is_float, int integer,
                         double number)
{
    if (dis->ndp < dis->ndpmax) {
        dpfill(dis->dp + dis->ndp, keyword, field, axis + 1, is_float, integer,
               number);
        ++dis->ndp;
    }
}

int wcsr_dis_set(struct disprm *dis, struct wcsr_error *error)
{
    const int status = disset(dis);
    if (status != 0) {
        wcsr_copy_error(dis->err, error);
    }
    return status;
}

int wcsr_dis_naxis(const struct disprm *dis)
{
    return dis->naxis;
}

int wcsr_dis_records(const struct disprm *dis)
{
    return dis->ndp;
}

double wcsr_dis_total(const struct disprm *dis)
{
    return dis->totdis;
}

const char *wcsr_dis_axis(const struct disprm *dis, int axis, double *maximum)
{
    *maximum = dis->maxdis[axis];
    return dis->dtype[axis];
}

// The field name of a record after the keyword and its period. axis is
// one-based.
const char *wcsr_dis_record(const struct disprm *dis, int index, int *axis,
                            int *is_float, int *integer, double *number)
{
    const struct dpkey *record = dis->dp + index;
    *axis = record->j;
    *is_float = record->type != 0;
    *integer = record->type == 0 ? record->value.i : 0;
    *number = dpkeyd(record);
    const char *field = strchr(record->field, '.');
    return field == NULL ? record->field : field + 1;
}

static int mask_not_finite(const double *row, int naxis)
{
    int mask = 0;
    for (int axis = 0; axis < naxis; ++axis) {
        mask |= isfinite(row[axis]) ? 0 : 1 << axis;
    }
    return mask;
}

// Transform count rows. A row that WCSLIB cannot transform, or with input that is
// not finite, gets NaN and a bit mask in row_status. The caller checks that the
// output is finite.
int wcsr_dis_transform(const struct disprm *shared, int inverse, int count,
                       const double *input, double *output, int *row_status,
                       struct wcsr_error *error)
{
    // WCSLIB writes scratch members only.
    struct disprm *dis = (struct disprm *)shared;
    const int naxis = dis->naxis;
    for (int row = 0; row < count; ++row, input += naxis, output += naxis) {
        int mask = mask_not_finite(input, naxis);
        if (mask == 0) {
            const int status =
                inverse ? disx2p(dis, input, output) : disp2x(dis, input, output);
            if (status == DISERR_DISTORT || status == DISERR_DEDISTORT) {
                mask = (int)((1U << naxis) - 1U);
            } else if (status != 0) {
                wcsr_copy_error(dis->err, error);
                return status;
            }
        }
        if (mask != 0) {
            for (int axis = 0; axis < naxis; ++axis) {
                output[axis] = NAN;
            }
        }
        row_status[row] = mask;
    }
    return 0;
}

// max, mean and rms have naxis values for the axes and one for the total.
int wcsr_dis_warp(const struct disprm *shared, const double *start,
                  const double *end, const double *step, int *samples,
                  double *max, double *mean, double *rms,
                  struct wcsr_error *error)
{
    struct disprm *dis = (struct disprm *)shared;
    const int n = dis->naxis;
    const int status = diswarp(dis, start, end, step, samples, max, max + n,
                               mean, mean + n, rms, rms + n);
    if (status != 0) {
        wcsr_copy_error(dis->err, error);
    }
    return status;
}

void wcsr_dis_print(const struct disprm *dis)
{
    disprt(dis);
}

// Make wcshdo() write the distortions of a WCS as TPD records.
int wcsr_wcs_use_tpd(struct wcsprm *wcs, struct wcsr_error *error)
{
    struct disprm *both[2] = {wcs->lin.dispre, wcs->lin.disseq};
    for (int index = 0; index < 2; ++index) {
        if (both[index] != NULL && both[index]->ndis > 0) {
            const int status = dishdo(both[index]);
            if (status != 0) {
                wcsr_copy_error(both[index]->err, error);
                return status;
            }
        }
    }
    return 0;
}

const struct linprm *wcsr_wcs_lin(const struct wcsprm *wcs)
{
    return &wcs->lin;
}

// Give wcs, which is not set up, a copy of source as its prior distortion.
int wcsr_wcs_set_prior(struct wcsprm *wcs, const struct disprm *source,
                       struct wcsr_error *error)
{
    struct disprm *dis = calloc(1, sizeof(*dis));
    if (dis == NULL) {
        return WCSERR_MEMORY;
    }
    dis->flag = -1;
    wcs->flag = 0;
    // lindist() owns dis from here on, also if it fails.
    if (lindist(1, &wcs->lin, dis, source->ndpmax) != 0
        || discpy(1, source, dis) != 0) {
        wcsr_copy_error(wcs->lin.err != NULL ? wcs->lin.err : dis->err, error);
        return WCSERR_MEMORY;
    }
    return 0;
}

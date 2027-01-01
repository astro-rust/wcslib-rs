// Access to struct linprm of lin.h, for src/linear.rs.
#include "wcsr.h"

#include <math.h>
#include <stdlib.h>
#include <dis.h>
#include <lin.h>

// Values in the copy of the input that has FITS pixel coordinates. At least
// one row of the largest number of axes.
#define SCRATCH 512

int wcsr_lin_kind(int status)
{
    switch (status) {
    case LINERR_NULL_POINTER:
        return WCSR_KIND_NULL_POINTER;
    case LINERR_MEMORY:
        return WCSR_KIND_MEMORY;
    case LINERR_BAD_PARAM:
        return WCSR_KIND_INVALID_PARAMETER;
    case LINERR_SINGULAR_MTX:
        return WCSR_KIND_SINGULAR_MATRIX;
    case LINERR_DISTORT_INIT:
    case LINERR_DISTORT:
    case LINERR_DEDISTORT:
        return WCSR_KIND_DISTORTION;
    default:
        return WCSR_KIND_OTHER;
    }
}

const char *wcsr_lin_text(int status)
{
    return status >= LINERR_NULL_POINTER && status <= LINERR_DEDISTORT
               ? lin_errmsg[status]
               : NULL;
}

// Copy the error of lin with the more detailed one of its distortions.
static void copy_error(const struct linprm *lin, struct wcsr_error *output)
{
    wcsr_copy_error(lin->err, output);
    if (wcsr_lin_kind(output->status) != WCSR_KIND_DISTORTION) {
        return;
    }
    const struct disprm *both[2] = {lin->dispre, lin->disseq};
    for (int index = 0; index < 2; ++index) {
        if (both[index] != NULL && both[index]->err != NULL &&
            both[index]->err->status != 0) {
            const size_t length = strlen(output->message);
            const char *separator = length > 0 ? " " : "";
            const size_t used = length + strlen(separator);
            wcsr_copy_text(output->message + length, separator,
                           sizeof(output->message) - length);
            wcsr_copy_text(output->message + used, both[index]->err->msg,
                           sizeof(output->message) - used);
            return;
        }
    }
}

void wcsr_lin_free(struct linprm *lin)
{
    if (lin != NULL) {
        linfree(lin);
        free(lin);
    }
}

static int finish(int status, struct linprm *lin, struct linprm **output,
                  struct wcsr_error *error)
{
    if (status == 0) {
        status = linset(lin);
    }
    if (status != 0) {
        copy_error(lin, error);
        wcsr_lin_free(lin);
        return status;
    }
    *output = lin;
    return 0;
}

int wcsr_lin_new(int naxis, const double *crpix, const double *pc,
                 const double *cdelt, struct linprm **output,
                 struct wcsr_error *error)
{
    *output = NULL;
    struct linprm *lin = calloc(1, sizeof(*lin));
    if (lin == NULL) {
        return LINERR_MEMORY;
    }
    lin->flag = -1;
    const int status = lininit(1, naxis, lin, 0);
    if (status == 0) {
        const size_t count = (size_t)naxis;
        memcpy(lin->crpix, crpix, count * sizeof(double));
        memcpy(lin->pc, pc, count * count * sizeof(double));
        memcpy(lin->cdelt, cdelt, count * sizeof(double));
    }
    return finish(status, lin, output, error);
}

int wcsr_lin_copy(const struct linprm *source, struct linprm **output,
                  struct wcsr_error *error)
{
    *output = NULL;
    struct linprm *lin = calloc(1, sizeof(*lin));
    if (lin == NULL) {
        return LINERR_MEMORY;
    }
    lin->flag = -1;
    return finish(lincpy(1, source, lin), lin, output, error);
}

// Give lin a copy of source as its prior (sequence 1) or sequent (2)
// distortion, in memory that linfree() releases, and set it up again.
int wcsr_lin_attach(struct linprm *lin, int sequence,
                    const struct disprm *source, struct wcsr_error *error)
{
    struct disprm *dis = calloc(1, sizeof(*dis));
    if (dis == NULL) {
        return LINERR_MEMORY;
    }
    dis->flag = -1;
    // lindist() owns dis from here on, also if it fails.
    int status = lindist(sequence, lin, dis, source->ndpmax);
    if (status == 0 && discpy(1, source, dis) != 0) {
        status = LINERR_MEMORY;
    }
    if (status == 0) {
        status = linset(lin);
    }
    if (status != 0) {
        copy_error(lin, error);
    }
    return status;
}

int wcsr_lin_naxis(const struct linprm *lin)
{
    return lin->naxis;
}

const double *wcsr_lin_crpix(const struct linprm *lin)
{
    return lin->crpix;
}

const double *wcsr_lin_pc(const struct linprm *lin)
{
    return lin->pc;
}

const double *wcsr_lin_cdelt(const struct linprm *lin)
{
    return lin->cdelt;
}

int wcsr_lin_is_affine(const struct linprm *lin)
{
    return lin->affine;
}

const struct disprm *wcsr_lin_distortion(const struct linprm *lin, int sequence)
{
    return sequence == 1 ? lin->dispre : lin->disseq;
}

static int mask_not_finite(const double *row, int naxis)
{
    int mask = 0;
    for (int axis = 0; axis < naxis; ++axis) {
        mask |= isfinite(row[axis]) ? 0 : 1 << axis;
    }
    return mask;
}

// Transform count rows. offset is the difference between FITS pixel
// coordinates and those of the caller. A row that WCSLIB cannot transform,
// or with input or output that is not finite, gets NaN and a bit mask in
// row_status.
int wcsr_lin_transform(const struct linprm *shared, int inverse, int count,
                       double offset, const double *input, double *output,
                       int *row_status, struct wcsr_error *error)
{
    // WCSLIB writes scratch members only.
    struct linprm *lin = (struct linprm *)shared;
    const int naxis = lin->naxis;
    // With a distortion each row can fail, so it needs a call of its own.
    const int rows = lin->affine ? SCRATCH / naxis : 1;
    double scratch[SCRATCH];
    while (count > 0) {
        const int chunk = count < rows ? count : rows;
        const int values = chunk * naxis;
        for (int index = 0; index < values; ++index) {
            const double value = input[index] + (inverse ? 0.0 : offset);
            // Keep the other axes of a row usable for WCSLIB.
            scratch[index] = isfinite(value) ? value : 0.0;
        }
        const int status = inverse ? linx2p(lin, chunk, naxis, scratch, output)
                                   : linp2x(lin, chunk, naxis, scratch, output);
        const int failed =
            status == LINERR_DISTORT || status == LINERR_DEDISTORT;
        if (status != 0 && !failed) {
            copy_error(lin, error);
            return status;
        }
        for (int row = 0; row < chunk; ++row, input += naxis, output += naxis) {
            int mask = mask_not_finite(input, naxis);
            if (mask == 0) {
                mask = failed ? (int)((1U << naxis) - 1U)
                              : mask_not_finite(output, naxis);
            }
            for (int axis = 0; axis < naxis; ++axis) {
                if (mask != 0) {
                    output[axis] = NAN;
                } else if (inverse) {
                    output[axis] -= offset;
                }
            }
            *row_status++ = mask;
        }
        count -= chunk;
    }
    return 0;
}

// max, mean and rms have naxis values for the axes and one for the total.
int wcsr_lin_warp(const struct linprm *shared, const double *start,
                  const double *end, const double *step, int *samples,
                  double *max, double *mean, double *rms,
                  struct wcsr_error *error)
{
    struct linprm *lin = (struct linprm *)shared;
    const int n = lin->naxis;
    const int status = linwarp(lin, start, end, step, samples, max, max + n,
                               mean, mean + n, rms, rms + n);
    if (status != 0) {
        copy_error(lin, error);
    }
    return status;
}

void wcsr_lin_print(const struct linprm *lin)
{
    linprt(lin);
}

int wcsr_lin_is_unity(const struct linprm *lin) { return lin->unity; }

// naxis * naxis doubles, or null if the PC matrix is the unit matrix.
const double *wcsr_lin_piximg(const struct linprm *lin) { return lin->piximg; }
const double *wcsr_lin_imgpix(const struct linprm *lin) { return lin->imgpix; }

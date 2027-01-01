// Spectral variables and spectral axes: spx.h and spc.h.
#include "wcsr.h"

#include <stdlib.h>
#include <spc.h>
#include <spx.h>
#include <string.h>

// Result of wcsr_spc_new() without memory, outside the range of SPCERR_*.
enum { WCSR_SPC_NO_MEMORY = -2 };

const char *wcsr_spx_text(int status)
{
    return status < 0 || status > SPXERR_BAD_INSPEC_COORD ? NULL : spx_errmsg[status];
}

const char *wcsr_spc_text(int status)
{
    return status < 0 || status > SPCERR_BAD_SPEC ? NULL : spc_errmsg[status];
}

int wcsr_spx_kind(int status)
{
    switch (status) {
    case SPXERR_NULL_POINTER:
        return WCSR_KIND_NULL_POINTER;
    case SPXERR_BAD_SPEC_PARAMS:
    case SPXERR_BAD_SPEC_VAR:
        return WCSR_KIND_INVALID_SPECTRAL;
    case SPXERR_BAD_INSPEC_COORD:
        return WCSR_KIND_INVALID_WORLD;
    default:
        return WCSR_KIND_OTHER;
    }
}

int wcsr_spc_kind(int status)
{
    switch (status) {
    case SPCERR_NULL_POINTER:
        return WCSR_KIND_NULL_POINTER;
    case SPCERR_BAD_SPEC_PARAMS:
        return WCSR_KIND_INVALID_PARAMETER;
    case SPCERR_BAD_X:
        return WCSR_KIND_INVALID_PIXEL;
    case SPCERR_BAD_SPEC:
        return WCSR_KIND_INVALID_WORLD;
    default:
        return WCSR_KIND_OTHER;
    }
}

static int finish(int status, struct wcserr **err, struct wcsr_error *error)
{
    wcsr_copy_error(*err, error);
    wcserr_clear(err);
    return status;
}

// The 13 pairs of directly related variables, in the order of PAIRS in
// src/spectral.rs.
#define PAIRS(PAIR)                                                            \
    PAIR(freq, afrq)                                                           \
    PAIR(freq, ener)                                                           \
    PAIR(freq, wavn)                                                           \
    PAIR(freq, vrad)                                                           \
    PAIR(freq, wave)                                                           \
    PAIR(freq, awav)                                                           \
    PAIR(freq, velo)                                                           \
    PAIR(wave, vopt)                                                           \
    PAIR(wave, zopt)                                                           \
    PAIR(wave, awav)                                                           \
    PAIR(wave, velo)                                                           \
    PAIR(awav, velo)                                                           \
    PAIR(velo, beta)

// Values follow the order of SpectralVariable. For each pair (a, b) the
// derivatives are da/db and db/da.
int wcsr_specx(const char *type, double value, double restfrq, double restwav,
               double rest[2], int available[2], double values[11],
               double derivatives[26], struct wcsr_error *error)
{
    struct spxprm spx;
    memset(&spx, 0, sizeof(spx));
    int status = specx(type, value, restfrq, restwav, &spx);
    if (status == 0) {
        rest[0] = spx.restfrq;
        rest[1] = spx.restwav;
        available[0] = spx.wavetype;
        available[1] = spx.velotype;
        const double all[] = {spx.freq, spx.afrq, spx.ener, spx.wavn,
                              spx.vrad, spx.wave, spx.vopt, spx.zopt,
                              spx.awav, spx.velo, spx.beta};
        memcpy(values, all, sizeof(all));
#define DERIVATIVES(a, b) spx.d##a##b, spx.d##b##a,
        const double pairs[] = {PAIRS(DERIVATIVES)};
#undef DERIVATIVES
        memcpy(derivatives, pairs, sizeof(pairs));
    }
    return finish(status, &spx.err, error);
}

typedef int (*converter)(SPX_ARGS);

// Convert between pair / 2, forwards for even and backwards for odd numbers.
// The input and output arrays must not overlap.
int wcsr_spx_convert(int pair, double rest, int count, const double *input,
                     double *output, int *stat)
{
#define CONVERTERS(a, b) a##b, b##a,
    static const converter converters[] = {PAIRS(CONVERTERS)};
#undef CONVERTERS
    return converters[pair](rest, count, 1, 1, input, output, stat);
}

// Analyse a CTYPE. The caller has checked the algorithm code.
int wcsr_spctype(const char ctype[9], char stype[5], char name[22],
                 char units[8], char *xtype, int *restreq,
                 struct wcsr_error *error)
{
    struct wcserr *err = NULL;
    int status = spctype(ctype, stype, NULL, name, units, NULL, xtype, restreq, &err);
    return finish(status, &err, error);
}

int wcsr_spcspxe(const char ctype[9], double crval, double restfrq,
                 double restwav, double *value, double *derivative,
                 struct wcsr_error *error)
{
    struct wcserr *err = NULL;
    char ptype, xtype;
    int restreq;
    int status = spcspxe(ctype, crval, restfrq, restwav, &ptype, &xtype,
                         &restreq, value, derivative, &err);
    return finish(status, &err, error);
}

int wcsr_spcxpse(const char ctype[9], double value, double restfrq,
                 double restwav, double *crval, double *derivative,
                 struct wcsr_error *error)
{
    struct wcserr *err = NULL;
    char ptype, xtype;
    int restreq;
    int status = spcxpse(ctype, value, restfrq, restwav, &ptype, &xtype,
                         &restreq, crval, derivative, &err);
    return finish(status, &err, error);
}

// target holds the new variable and "-???", and receives the complete type.
int wcsr_spctrne(const char ctype[9], double crval, double cdelt,
                 double restfrq, double restwav, char target[9],
                 double *new_crval, double *new_cdelt, struct wcsr_error *error)
{
    struct wcserr *err = NULL;
    int status = spctrne(ctype, crval, cdelt, restfrq, restwav, target,
                         new_crval, new_cdelt, &err);
    return finish(status, &err, error);
}

// Returns SPCERR_NO_CHANGE for a type that needs no translation.
int wcsr_spcaips(const char ctype[9], int velref, char output[9],
                 char specsys[9])
{
    memset(output, 0, 9);
    memset(specsys, 0, 9);
    return spcaips(ctype, velref, output, specsys);
}

void wcsr_spc_free(struct spcprm *spc)
{
    if (spc != NULL) {
        spcfree(spc);
        free(spc);
    }
}

// Allocate and set up a spectral axis. pv is null or holds 7 values.
int wcsr_spc_new(const char type[5], const char code[4], double crval,
                 double restfrq, double restwav, const double *pv,
                 struct spcprm **output, struct wcsr_error *error)
{
    struct spcprm *spc = calloc(1, sizeof(*spc));
    if (spc == NULL) {
        return WCSR_SPC_NO_MEMORY;
    }
    spcini(spc);
    memcpy(spc->type, type, 5);
    memcpy(spc->code, code, 4);
    spc->crval = crval;
    spc->restfrq = restfrq;
    spc->restwav = restwav;
    if (pv != NULL) {
        memcpy(spc->pv, pv, sizeof(spc->pv));
    }
    int status = spcset(spc);
    if (status) {
        wcsr_copy_error(spc->err, error);
        wcsr_spc_free(spc);
        return status;
    }
    *output = spc;
    return 0;
}

// Copy a set-up axis. Null without memory.
struct spcprm *wcsr_spc_copy(const struct spcprm *source)
{
    struct spcprm *spc = malloc(sizeof(*spc));
    if (spc != NULL) {
        *spc = *source;
        // The error record is the only memory a spcprm owns.
        spc->err = NULL;
    }
    return spc;
}

// Values derived by the setup. The first is the rest value.
void wcsr_spc_derived(const struct spcprm *spc, double derived[6])
{
    memcpy(derived, spc->w, sizeof(spc->w));
}

int wcsr_spcx2s(struct spcprm *spc, int count, const double *x, double *spec,
                int *stat, struct wcsr_error *error)
{
    int status = spcx2s(spc, count, 1, 1, x, spec, stat);
    return finish(status, &spc->err, error);
}

int wcsr_spcs2x(struct spcprm *spc, int count, const double *spec, double *x,
                int *stat, struct wcsr_error *error)
{
    int status = spcs2x(spc, count, 1, 1, spec, x, stat);
    return finish(status, &spc->err, error);
}

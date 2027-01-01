// Unit specifications: wcsunits.h.
#include "wcsr.h"

#include <wcsunits.h>

// The base dimensions in the order of `Dimension` in src/units.rs.
static const int dimensions[] = {
    WCSUNITS_PLANE_ANGLE, WCSUNITS_SOLID_ANGLE, WCSUNITS_CHARGE,
    WCSUNITS_MOLE,        WCSUNITS_TEMPERATURE, WCSUNITS_LUMINTEN,
    WCSUNITS_MASS,        WCSUNITS_LENGTH,      WCSUNITS_TIME,
    WCSUNITS_BEAM,        WCSUNITS_BIN,         WCSUNITS_BIT,
    WCSUNITS_COUNT,       WCSUNITS_MAGNITUDE,   WCSUNITS_PIXEL,
    WCSUNITS_SOLRATIO,    WCSUNITS_VOXEL,
};

enum { NDIMENSION = sizeof(dimensions) / sizeof(dimensions[0]) };

_Static_assert(NDIMENSION == WCSUNITS_NTYPE,
               "every WCSLIB unit type needs a Dimension in src/units.rs");

// Results of wcsr_units_translate() besides an error status.
enum { WCSR_UNITS_UNCHANGED = -1, WCSR_UNITS_TRANSLATED = 0, WCSR_UNITS_AMBIGUOUS = -2 };

static int finish(int status, struct wcserr **err, struct wcsr_error *error)
{
    wcsr_copy_error(*err, error);
    wcserr_clear(err);
    return status;
}

const char *wcsr_units_errmsg(int status)
{
    if (status < 0 || status > UNITSERR_UNSAFE_TRANS) {
        return NULL;
    }
    return wcsunits_errmsg[status];
}

const char *wcsr_units_dimension_name(int dimension)
{
    return wcsunits_types[dimensions[dimension]];
}

const char *wcsr_units_dimension_unit(int dimension)
{
    return wcsunits_units[dimensions[dimension]];
}

int wcsr_units_parse(const char *unit, int *function, double *scale,
                     double exponents[NDIMENSION], struct wcsr_error *error)
{
    struct wcserr *err = NULL;
    double units[WCSUNITS_NTYPE];
    int status = wcsulexe(unit, function, scale, units, &err);
    if (status == 0) {
        for (int i = 0; i < NDIMENSION; i++) {
            exponents[i] = units[dimensions[i]];
        }
    }
    return finish(status, &err, error);
}

int wcsr_units_conversion(const char *have, const char *want, double *scale,
                          double *offset, double *power, struct wcsr_error *error)
{
    struct wcserr *err = NULL;
    int status = wcsunitse(have, want, scale, offset, power, &err);
    return finish(status, &err, error);
}

// Translates in place. unit is a character array of 72 bytes.
int wcsr_units_translate(int seconds, int hours, int days, char unit[72],
                         struct wcsr_error *error)
{
    struct wcserr *err = NULL;
    int ctrl = (seconds ? 1 : 0) | (hours ? 2 : 0) | (days ? 4 : 0);
    int status = wcsutrne(ctrl, unit, &err);
    if (status == UNITSERR_UNSAFE_TRANS) {
        status = WCSR_UNITS_AMBIGUOUS;
    } else if (status < 0) {
        status = WCSR_UNITS_UNCHANGED;
    }
    return finish(status, &err, error);
}

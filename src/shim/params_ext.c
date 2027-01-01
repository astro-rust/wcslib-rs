// struct wcsprm: the members that describe the axes, times, observer and
// spectral frame, the auxiliary struct, and values derived by wcsset().
#include "wcsr.h"

#include <stddef.h>

// Axes -----------------------------------------------------------------------

WCSR_AXIS_TEXTS(cname)
WCSR_AXIS_DOUBLES(crder)
WCSR_AXIS_DOUBLES(csyer)
WCSR_AXIS_DOUBLES(czphs)
WCSR_AXIS_DOUBLES(cperi)
WCSR_INT(colnum)

const int *wcsr_get_colax(const struct wcsprm *wcs)
{
    return wcs->colax;
}

void wcsr_set_colax(struct wcsprm *wcs, const int *columns)
{
    if (wcs->colax != NULL) {
        memcpy(wcs->colax, columns, (size_t)wcs->naxis * sizeof(int));
    }
    wcs->flag = 0;
}

// Time -----------------------------------------------------------------------

// As WCSR_DOUBLE for one element of an array.
#define ELEMENT(name, member)                                                  \
    double wcsr_get_##name(const struct wcsprm *wcs) { return wcs->member; }   \
    void wcsr_set_##name(struct wcsprm *wcs, double value)                     \
    {                                                                          \
        wcs->member = value;                                                   \
        wcs->flag = 0;                                                         \
    }

WCSR_TEXT(timesys)
WCSR_TEXT(trefpos)
WCSR_TEXT(trefdir)
WCSR_TEXT(plephem)
WCSR_TEXT(timeunit)
WCSR_TEXT(dateref)
ELEMENT(mjdrefi, mjdref[0])
ELEMENT(mjdreff, mjdref[1])
WCSR_DOUBLE(timeoffs)
WCSR_TEXT(dateobs)
WCSR_TEXT(datebeg)
WCSR_TEXT(dateavg)
WCSR_TEXT(dateend)
WCSR_DOUBLE(mjdobs)
WCSR_DOUBLE(mjdbeg)
WCSR_DOUBLE(mjdavg)
WCSR_DOUBLE(mjdend)
WCSR_DOUBLE(jepoch)
WCSR_DOUBLE(bepoch)
WCSR_DOUBLE(tstart)
WCSR_DOUBLE(tstop)
WCSR_DOUBLE(xposure)
WCSR_DOUBLE(telapse)
WCSR_DOUBLE(timsyer)
WCSR_DOUBLE(timrder)
WCSR_DOUBLE(timedel)
WCSR_DOUBLE(timepixr)

// Observer -------------------------------------------------------------------

ELEMENT(obsgeo_x, obsgeo[0])
ELEMENT(obsgeo_y, obsgeo[1])
ELEMENT(obsgeo_z, obsgeo[2])
ELEMENT(obsgeo_l, obsgeo[3])
ELEMENT(obsgeo_b, obsgeo[4])
ELEMENT(obsgeo_h, obsgeo[5])
WCSR_TEXT(obsorbit)

// Spectral frame -------------------------------------------------------------

WCSR_TEXT(ssysobs)
WCSR_DOUBLE(velosys)
WCSR_DOUBLE(zsource)
WCSR_TEXT(ssyssrc)
WCSR_DOUBLE(velangl)

// Auxiliary struct -----------------------------------------------------------

// Attach an auxiliary struct without values, or detach it.
int wcsr_attach_aux(struct wcsprm *wcs, struct wcsr_error *error)
{
    int status = wcsauxi(1, wcs);
    if (status) {
        wcsr_copy_error(wcs->err, error);
    }
    wcs->flag = 0;
    return status;
}

void wcsr_detach_aux(struct wcsprm *wcs)
{
    // WCSLIB still owns the memory through m_aux.
    wcs->aux = NULL;
    wcs->flag = 0;
}

// As WCSR_DOUBLE. Without the struct the value is undefined and cannot be set.
#define AUX_DOUBLE(name)                                                       \
    double wcsr_get_##name(const struct wcsprm *wcs)                           \
    {                                                                          \
        return wcs->aux != NULL ? wcs->aux->name : wcsr_undefined();           \
    }                                                                          \
    void wcsr_set_##name(struct wcsprm *wcs, double value)                     \
    {                                                                          \
        if (wcs->aux != NULL) {                                                \
            wcs->aux->name = value;                                            \
        }                                                                      \
        wcs->flag = 0;                                                         \
    }

AUX_DOUBLE(rsun_ref)
AUX_DOUBLE(dsun_obs)
AUX_DOUBLE(crln_obs)
AUX_DOUBLE(hgln_obs)
AUX_DOUBLE(hglt_obs)
AUX_DOUBLE(a_radius)
AUX_DOUBLE(b_radius)
AUX_DOUBLE(c_radius)
AUX_DOUBLE(blon_obs)
AUX_DOUBLE(blat_obs)
AUX_DOUBLE(bdis_obs)

// Values derived by wcsset() ---------------------------------------------------

// char[8]
const char *wcsr_get_lngtyp(const struct wcsprm *wcs) { return wcs->lngtyp; }
const char *wcsr_get_lattyp(const struct wcsprm *wcs) { return wcs->lattyp; }

_Static_assert(sizeof(((struct wcsprm *)0)->lngtyp) == 8, "lngtyp size");
_Static_assert(sizeof(((struct wcsprm *)0)->lattyp) == 8, "lattyp size");

// The projection, or null without celestial axes that use one.
const struct prjprm *wcsr_get_prj(const struct wcsprm *wcs)
{
    return wcs->lng >= 0 && wcs->types[wcs->lng] == 2200 ? &wcs->cel.prj : NULL;
}

// Celestial values. src/params_ext.rs mirrors this layout as RawCelestial.
struct wcsr_wcs_celestial {
    double reference[4];
    double fiducial[2];
    double euler[5];
    int offset;
    int latpreq;
    int isolat;
    int reserved;
};

_Static_assert(sizeof(struct wcsr_wcs_celestial) ==
                   11 * sizeof(double) + 4 * sizeof(int),
               "struct wcsr_wcs_celestial must match RawCelestial in Rust");

// Only for a struct with a projection.
void wcsr_get_celestial(const struct wcsprm *wcs, struct wcsr_wcs_celestial *output)
{
    const struct celprm *cel = &wcs->cel;
    memcpy(output->reference, cel->ref, sizeof(output->reference));
    output->fiducial[0] = cel->phi0;
    output->fiducial[1] = cel->theta0;
    memcpy(output->euler, cel->euler, sizeof(output->euler));
    output->offset = cel->offset;
    output->latpreq = cel->latpreq;
    output->isolat = cel->isolat;
    output->reserved = 0;
}

int wcsr_get_lin_unity(const struct wcsprm *wcs) { return wcs->lin.unity; }
int wcsr_get_lin_sequent(const struct wcsprm *wcs) { return wcs->lin.disseq != NULL; }

// naxis * naxis doubles, or null if the PC matrix is the unit matrix.
const double *wcsr_get_piximg(const struct wcsprm *wcs) { return wcs->lin.piximg; }
const double *wcsr_get_imgpix(const struct wcsprm *wcs) { return wcs->lin.imgpix; }

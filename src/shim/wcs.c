#include <stdlib.h>
#include <string.h>
#include <wcs.h>
#include <wcshdr.h>

struct wcsr_handle {
    struct wcsprm *all;
    struct wcsprm *selected;
    int count;
};

struct wcsr_metadata {
    unsigned char ctype[2][72];
    unsigned char radesys[72];
    int longitude_axis;
};

_Static_assert(sizeof(((struct wcsprm *)0)->ctype[0]) ==
                   sizeof(((struct wcsr_metadata *)0)->ctype[0]),
               "WCSLIB CTYPE string size must match adapter storage");
_Static_assert(sizeof(((struct wcsprm *)0)->radesys) ==
                   sizeof(((struct wcsr_metadata *)0)->radesys),
               "WCSLIB RADESYS string size must match adapter storage");

// The result is a status from this adapter. detail holds either nreject or a
// WCSLIB status (from wcspih or wcsset, as identified by the adapter status).
enum {
    WCSR_OK,
    WCSR_ALLOC,
    WCSR_PARSE,
    WCSR_REJECTED,
    WCSR_NO_WCS,
    WCSR_DIMENSION,
    WCSR_DISTORTION,
    WCSR_TABLE,
    WCSR_SETUP,
    WCSR_NON_CELESTIAL,
    WCSR_METADATA
};

static size_t field_length(const char *text, size_t size)
{
    const char *end = memchr(text, '\0', size);
    return end != NULL ? (size_t)(end - text) : size;
}

static int copy_field(unsigned char *output, const char *text, size_t size)
{
    size_t length = field_length(text, size);
    if (length == size) {
        return 0;
    }
    memcpy(output, text, length + 1);
    return 1;
}

void wcsr_free(struct wcsr_handle *handle)
{
    if (handle->all != NULL) {
        wcsvfree(&handle->count, &handle->all);
    }
    free(handle);
}

static int prepare(struct wcsr_handle *handle, char *header, int count, char key,
                   struct wcsr_metadata *metadata, int *detail)
{
    int rejected = 0;
    *detail = wcspih(header, count, WCSHDR_strict, 0, &rejected, &handle->count,
                     &handle->all);
    if (*detail != 0) {
        return WCSR_PARSE;
    }
    if (rejected != 0) {
        *detail = rejected;
        return WCSR_REJECTED;
    }
    for (int i = 0; i < handle->count; ++i) {
        if (handle->all[i].alt[0] == key) {
            handle->selected = &handle->all[i];
            break;
        }
    }
    struct wcsprm *wcs = handle->selected;
    if (wcs == NULL) {
        return WCSR_NO_WCS;
    }
    if (wcs->naxis != 2) {
        return WCSR_DIMENSION;
    }
    if (wcs->ntab || wcs->nwtb) {
        return WCSR_TABLE;
    }
    if (wcs->lin.dispre || wcs->lin.disseq) {
        return WCSR_DISTORTION;
    }
    for (int axis = 0; axis < 2; ++axis) {
        const char *ctype = wcs->ctype[axis];
        size_t length = field_length(ctype, sizeof(wcs->ctype[axis]));
        if (length == sizeof(wcs->ctype[axis])) {
            return WCSR_METADATA;
        }
        while (length > 0 && ctype[length - 1] == ' ') {
            --length;
        }
        if (length == 8 && memcmp(ctype + 4, "-TAB", 4) == 0) {
            return WCSR_TABLE;
        }
        if (length > 8 || (length == 8 && (memcmp(ctype + 4, "-TPV", 4) == 0 ||
                                           memcmp(ctype + 4, "-TPU", 4) == 0 ||
                                           memcmp(ctype + 4, "-TNX", 4) == 0 ||
                                           memcmp(ctype + 4, "-ZPX", 4) == 0))) {
            return WCSR_DISTORTION;
        }
    }

    // Set up the object once and place it in WCSLIB's bypass mode.
    wcs->flag = 1;
    *detail = wcsset(wcs);
    if (*detail != 0) {
        return WCSR_SETUP;
    }
    if (wcs->lng < 0 || wcs->lat < 0 || wcs->lng == wcs->lat ||
        wcs->lng > 1 || wcs->lat > 1 || wcs->types[wcs->lng] != 2200 ||
        wcs->types[wcs->lat] != 2201) {
        return WCSR_NON_CELESTIAL;
    }
    if (wcs->lin.dispre || wcs->lin.disseq) {
        return WCSR_DISTORTION;
    }
    metadata->longitude_axis = wcs->lng;
    if (!copy_field(metadata->ctype[0], wcs->ctype[wcs->lng], sizeof(metadata->ctype[0])) ||
        !copy_field(metadata->ctype[1], wcs->ctype[wcs->lat], sizeof(metadata->ctype[1])) ||
        !copy_field(metadata->radesys, wcs->radesys, sizeof(metadata->radesys))) {
        return WCSR_METADATA;
    }
    return WCSR_OK;
}

int wcsr_open(char *header, int count, char key, struct wcsr_handle **output,
              struct wcsr_metadata *metadata, int *detail)
{
    struct wcsr_handle *handle = calloc(1, sizeof(*handle));
    if (handle == NULL) {
        return WCSR_ALLOC;
    }
    int result = prepare(handle, header, count, key, metadata, detail);
    if (result != WCSR_OK) {
        wcsr_free(handle);
        return result;
    }
    *output = handle;
    return WCSR_OK;
}

const char *wcsr_message(int header_status, int status)
{
    if (header_status) {
        return status >= 0 && status <= WCSHDRERR_BAD_TABULAR_PARAMS
                   ? wcshdr_errmsg[status]
                   : "Unknown FITS WCS parser error";
    }
    return status >= 0 && status <= WCSERR_UNSET ? wcs_errmsg[status]
                                                : "Unknown WCSLIB error";
}

int wcsr_transform(struct wcsr_handle *handle, int inverse, int count,
                   const double *input, double *output, double *image,
                   double *phi, double *theta, int *row_status)
{
    if (inverse) {
        int result = wcss2p(handle->selected, count, 2, input, phi, theta, image,
                           output, row_status);
        return result == WCSERR_BAD_WORLD ? 0 : result;
    }
    int result = wcsp2s(handle->selected, count, 2, input, image, phi, theta,
                       output, row_status);
    return result == WCSERR_BAD_PIX ? 0 : result;
}

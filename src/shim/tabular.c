// tab.h: struct tabprm on its own, and the tables of a struct wcsprm.
//
// Functions that can fail return a TABERR status, or WCSR_NO_MEMORY if the
// shim itself could not allocate.
#include "wcsr.h"

#include <stdlib.h>
#include <string.h>
#include <tab.h>
#include <wcshdr.h>

enum { WCSR_NO_MEMORY = -1 };

const char *wcsr_tab_text(int status)
{
    return status >= 0 && status <= TABERR_BAD_WORLD ? tab_errmsg[status] : NULL;
}

int wcsr_tab_kind(int status)
{
    switch (status) {
    case TABERR_NULL_POINTER:
        return WCSR_KIND_NULL_POINTER;
    case TABERR_MEMORY:
        return WCSR_KIND_MEMORY;
    case TABERR_BAD_PARAMS:
        return WCSR_KIND_INVALID_TABLE;
    case TABERR_BAD_X:
        return WCSR_KIND_INVALID_PIXEL;
    case TABERR_BAD_WORLD:
        return WCSR_KIND_INVALID_WORLD;
    default:
        return WCSR_KIND_OTHER;
    }
}

void wcsr_tab_free(struct tabprm *tab)
{
    tabfree(tab);
    free(tab);
}

static double *copy_doubles(const double *values, size_t count)
{
    double *copy = calloc(count, sizeof(*copy));
    if (copy != NULL) {
        memcpy(copy, values, count * sizeof(*copy));
    }
    return copy;
}

static int finish(struct tabprm *tab, int status, struct tabprm **output,
                  struct wcsr_error *error)
{
    if (status == 0 && (status = tabset(tab)) != 0) {
        // The work arrays of this first setup are not available after a
        // failure.
        tab->sense = NULL;
        tab->p0 = NULL;
        tab->delta = NULL;
        tab->extrema = NULL;
    }
    if (status) {
        wcsr_copy_error(tab->err, error);
        wcsr_tab_free(tab);
        return status;
    }
    *output = tab;
    return 0;
}

static struct tabprm *allocate(void)
{
    struct tabprm *tab = calloc(1, sizeof(*tab));
    if (tab != NULL) {
        tab->flag = -1;
    }
    return tab;
}

// Build a table and set it up. index[m] is null for default indexing.
// Rust has checked all lengths and values.
int wcsr_tab_new(int axes, const int *lengths, const int *map, const double *crval,
                 const double *const *index, const double *coord,
                 struct tabprm **output, struct wcsr_error *error)
{
    struct tabprm *tab = allocate();
    if (tab == NULL) {
        return WCSR_NO_MEMORY;
    }
    // Without lengths WCSLIB leaves the index vectors and coordinates to us.
    int status = tabini(1, axes, NULL, tab);
    if (status) {
        return finish(tab, status, output, error);
    }
    int complete = 1;
    size_t count = (size_t)axes;
    for (int m = 0; m < axes; ++m) {
        tab->K[m] = lengths[m];
        tab->map[m] = map[m];
        tab->crval[m] = crval[m];
        count *= (size_t)lengths[m];
        if (index[m] != NULL) {
            tab->index[m] = copy_doubles(index[m], (size_t)lengths[m]);
            complete = complete && tab->index[m] != NULL;
        }
    }
    tab->coord = copy_doubles(coord, count);
    complete = complete && tab->coord != NULL;
    // Hand the arrays over to WCSLIB, which frees them.
    status = tabmem(tab);
    if (!complete) {
        wcsr_tab_free(tab);
        return WCSR_NO_MEMORY;
    }
    return finish(tab, status, output, error);
}

int wcsr_tab_copy(const struct tabprm *source, struct tabprm **output,
                  struct wcsr_error *error)
{
    struct tabprm *tab = allocate();
    if (tab == NULL) {
        return WCSR_NO_MEMORY;
    }
    return finish(tab, tabcpy(1, source, tab), output, error);
}

int wcsr_tab_axes(const struct tabprm *tab) { return tab->M; }
const int *wcsr_tab_lengths(const struct tabprm *tab) { return tab->K; }
const int *wcsr_tab_map(const struct tabprm *tab) { return tab->map; }
const double *wcsr_tab_crval(const struct tabprm *tab) { return tab->crval; }
const double *wcsr_tab_coord(const struct tabprm *tab) { return tab->coord; }

const double *wcsr_tab_index(const struct tabprm *tab, int axis)
{
    return tab->index[axis];
}

int wcsr_tab_equal(const struct tabprm *first, const struct tabprm *second,
                   double tolerance)
{
    int equal = 0;
    return tabcmp(0, tolerance, first, second, &equal) == 0 && equal;
}

void wcsr_tab_print(const struct tabprm *tab)
{
    tabprt(tab);
}

// Transform count rows of width values. A status that only reports invalid
// rows becomes 0, because row_status has the details.
int wcsr_tab_transform(struct tabprm *tab, int inverse, int count, int width,
                       const double *input, double *output, int *row_status,
                       struct wcsr_error *error)
{
    int status = inverse ? tabs2x(tab, count, width, input, output, row_status)
                         : tabx2s(tab, count, width, input, output, row_status);
    if (status == (inverse ? TABERR_BAD_WORLD : TABERR_BAD_X)) {
        return 0;
    }
    if (status) {
        wcsr_copy_error(tab->err, error);
    }
    return status;
}

// Tables of a struct wcsprm ---------------------------------------------------

// Table number index, below ntab, still owned by wcs.
const struct tabprm *wcsr_wcs_table(const struct wcsprm *wcs, int index)
{
    return wcs->tab + index;
}

// Derive empty tables from the axis types and parameters.
int wcsr_wcs_find_tables(struct wcsprm *wcs, struct wcsr_error *error)
{
    wcs->flag = 0;
    int status = wcstab(wcs);
    if (status) {
        wcsr_copy_error(wcs->err, error);
    }
    return status;
}

// Discard all tables, as wcstab() does before it derives new ones.
void wcsr_wcs_drop_tables(struct wcsprm *wcs)
{
    for (int itab = 0; itab < wcs->ntab; ++itab) {
        tabfree(wcs->m_tab + itab);
    }
    free(wcs->m_tab);
    free(wcs->m_wtb);
    wcs->ntab = wcs->nwtb = 0;
    wcs->tab = wcs->m_tab = NULL;
    wcs->wtb = wcs->m_wtb = NULL;
    wcs->flag = 0;
}

// Hand new arrays over to WCSLIB, which frees them.
static int take_arrays(struct wcsprm *wcs, struct tabprm *tab, struct wcsr_error *error)
{
    wcs->flag = 0;
    int status = tabmem(tab);
    if (status) {
        wcsr_copy_error(tab->err, error);
    }
    return status;
}

// Give the table its coordinate array. Its members are still unset.
int wcsr_wcs_supply_coord(struct wcsprm *wcs, int index, const int *lengths,
                          const double *values, struct wcsr_error *error)
{
    struct tabprm *tab = wcs->tab + index;
    size_t count = (size_t)tab->M;
    for (int m = 0; m < tab->M; ++m) {
        count *= (size_t)lengths[m];
    }
    double *coord = copy_doubles(values, count);
    if (coord == NULL) {
        return WCSR_NO_MEMORY;
    }
    memcpy(tab->K, lengths, (size_t)tab->M * sizeof(*lengths));
    tab->coord = coord;
    return take_arrays(wcs, tab, error);
}

// Give one axis of the table its index vector, of the length set before.
int wcsr_wcs_supply_index(struct wcsprm *wcs, int index, int axis,
                          const double *values, struct wcsr_error *error)
{
    struct tabprm *tab = wcs->tab + index;
    double *vector = copy_doubles(values, (size_t)tab->K[axis]);
    if (vector == NULL) {
        return WCSR_NO_MEMORY;
    }
    tab->index[axis] = vector;
    return take_arrays(wcs, tab, error);
}

// Shared declarations of the C shim between the Rust crate and WCSLIB.
//
// Every function here is private to the crate and starts with wcsr_. The
// shim is compiled against the headers of the linked WCSLIB, so struct
// layouts never appear in Rust.
#ifndef WCSR_H
#define WCSR_H

#include <math.h>
#include <stddef.h>
#include <string.h>
#include <wcs.h>
#include <wcserr.h>
#include <wcshdr.h>

// The crate wcslib needs WCSLIB 8.10 with the fixes of the branch `fixes` of
// https://github.com/astro-rust/wcslib-mirror. If the compiler stops here, the
// installed WCSLIB does not have them, although WCSLIB_SYSTEM_HAS_FIXES=1 is
// set. See the address in the message.
_Static_assert(WCSHDRERR_BAD_NAXIS > 0, "The crate wcslib needs WCSLIB 8.10 with the fixes of the branch `fixes` of astro-rust/wcslib-mirror, see https://github.com/astro-rust/wcslib-rs/blob/main/docs/wcslib-fixes.md");

// Copy of a struct wcserr with fixed-size, NUL-terminated strings.
// src/ffi.rs mirrors this layout as ShimError.
struct wcsr_error {
    int status;
    int line_no;
    char function[72];
    char file[72];
    char message[1024];
};

_Static_assert(sizeof(struct wcsr_error) == 2 * sizeof(int) + 72 + 72 + 1024,
               "struct wcsr_error must match ShimError in src/ffi.rs");

// Status of a shim function that could not allocate memory itself. It is
// outside the range of all status codes of WCSLIB. Mirrored in src/ffi.rs.
enum { WCSR_NO_MEMORY = -100 };

int wcsr_no_memory(void);

// Enable WCSLIB's error messages. Call once per process.
void wcsr_init(void);

// Store the major, minor and patch numbers of the linked library.
void wcsr_version(int version[3]);

// Copy err to output. A null err clears output. Long strings are cut.
void wcsr_copy_error(const struct wcserr *err, struct wcsr_error *output);

// Copy *err to output and free it. Returns status, for the end of a function.
int wcsr_take_error(int status, struct wcserr **err, struct wcsr_error *output);

// Copy at most size - 1 bytes of text (which may be null) and terminate them.
void wcsr_copy_text(char *output, const char *text, size_t size);

// Run call(data) and return a copy of all text it wrote through wcsprintf,
// or null without memory. Release the copy with wcsr_free_text(). Hold the
// crate's capture lock.
char *wcsr_capture(void (*call)(void *), void *data);
void wcsr_free_text(char *text);

// WCSLIB's marker for keyvalues that are not given.
double wcsr_undefined(void);

// Bit mask of the naxis values of row that are NaN or infinite. NAXMAX is 31.
static inline int wcsr_mask_not_finite(const double *row, int naxis)
{
    int mask = 0;
    for (int axis = 0; axis < naxis; ++axis) {
        mask |= isfinite(row[axis]) ? 0 : 1 << axis;
    }
    return mask;
}

// Free a struct of wcsr_new(), wcsr_copy() or wcsr_ops_sub(), in wcs.c.
void wcsr_free(struct wcsprm *wcs);

// Kinds of failure. ErrorKind::from_shim in src/error.rs mirrors the numbers.
// Each shim file maps the status names of its header to these.
enum wcsr_kind {
    WCSR_KIND_OTHER = 0,
    WCSR_KIND_MEMORY = 1,
    WCSR_KIND_INVALID_PARAMETER = 2,
    WCSR_KIND_SINGULAR_MATRIX = 3,
    WCSR_KIND_INCONSISTENT_AXIS_TYPES = 4,
    WCSR_KIND_INVALID_TRANSFORMATION = 5,
    WCSR_KIND_ILL_CONDITIONED_TRANSFORMATION = 6,
    WCSR_KIND_INVALID_PIXEL = 7,
    WCSR_KIND_INVALID_WORLD = 8,
    WCSR_KIND_NO_SOLUTION = 9,
    WCSR_KIND_INVALID_SUBIMAGE = 10,
    WCSR_KIND_NON_SEPARABLE_SUBIMAGE = 11,
    WCSR_KIND_UNSET = 12,
    WCSR_KIND_INVALID_UNIT = 13,
    WCSR_KIND_INVALID_SPECTRAL = 14,
    WCSR_KIND_INVALID_TABLE = 15,
    WCSR_KIND_DISTORTION = 16,
    WCSR_KIND_PARSER = 17,
    WCSR_KIND_NULL_POINTER = 18
};

// Kind and general text of a status of wcs.h and of wcshdr.h (in wcs.c).
int wcsr_wcs_kind(int status);
const char *wcsr_wcs_text(int status);
int wcsr_wcshdr_kind(int status);
const char *wcsr_wcshdr_text(int status);

// Accessors of struct wcsprm. src/params.rs has the matching Rust macros.
// Every setter marks the struct as changed. Array and text setters expect
// the full size, which Rust checks first.

// double wcsr_get_NAME(wcs), void wcsr_set_NAME(wcs, value)
#define WCSR_DOUBLE(name)                                                      \
    double wcsr_get_##name(const struct wcsprm *wcs) { return wcs->name; }     \
    void wcsr_set_##name(struct wcsprm *wcs, double value)                     \
    {                                                                          \
        wcs->name = value;                                                     \
        wcs->flag = 0;                                                         \
    }

// int wcsr_get_NAME(wcs), void wcsr_set_NAME(wcs, value)
#define WCSR_INT(name)                                                         \
    int wcsr_get_##name(const struct wcsprm *wcs) { return wcs->name; }        \
    void wcsr_set_##name(struct wcsprm *wcs, int value)                        \
    {                                                                          \
        wcs->name = value;                                                     \
        wcs->flag = 0;                                                         \
    }

// naxis doubles: const double *wcsr_get_NAME(wcs), which can be null, and
// int wcsr_set_NAME(wcs, values), nonzero if the member is null
#define WCSR_AXIS_DOUBLES(name) WCSR_DOUBLES(name, (size_t)wcs->naxis)

// As WCSR_AXIS_DOUBLES for an array of count doubles.
#define WCSR_DOUBLES(name, count)                                              \
    const double *wcsr_get_##name(const struct wcsprm *wcs)                    \
    {                                                                          \
        return wcs->name;                                                      \
    }                                                                          \
    int wcsr_set_##name(struct wcsprm *wcs, const double *values)              \
    {                                                                          \
        if (wcs->name == NULL) {                                               \
            return 1;                                                          \
        }                                                                      \
        memcpy(wcs->name, values, (count) * sizeof(double));                   \
        wcs->flag = 0;                                                         \
        return 0;                                                              \
    }

// char[72]: const char *wcsr_get_NAME(wcs), void wcsr_set_NAME(wcs, field)
#define WCSR_TEXT(name)                                                        \
    _Static_assert(sizeof(((struct wcsprm *)0)->name) == 72, #name " size");   \
    const char *wcsr_get_##name(const struct wcsprm *wcs)                      \
    {                                                                          \
        return wcs->name;                                                      \
    }                                                                          \
    void wcsr_set_##name(struct wcsprm *wcs, const char *field)                \
    {                                                                          \
        memcpy(wcs->name, field, 72);                                          \
        wcs->flag = 0;                                                         \
    }

// naxis times char[72]: const char *wcsr_get_NAME(wcs), which can be null,
// and int wcsr_set_NAME(wcs, fields), nonzero if the member is null
#define WCSR_AXIS_TEXTS(name)                                                  \
    _Static_assert(sizeof(((struct wcsprm *)0)->name[0]) == 72, #name " size"); \
    const char *wcsr_get_##name(const struct wcsprm *wcs)                      \
    {                                                                          \
        return (const char *)wcs->name;                                        \
    }                                                                          \
    int wcsr_set_##name(struct wcsprm *wcs, const char *fields)                \
    {                                                                          \
        if (wcs->name == NULL) {                                               \
            return 1;                                                          \
        }                                                                      \
        memcpy(wcs->name, fields, 72 * (size_t)wcs->naxis);                    \
        wcs->flag = 0;                                                         \
        return 0;                                                              \
    }

#endif

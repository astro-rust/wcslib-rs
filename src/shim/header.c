// Header parsing and writing, wcshdr.h and fitshdr.h.
#include "wcsr.h"

#include <fitshdr.h>
#include <stdio.h>
#include <stdlib.h>
#include <wcshdr.h>
#include <wcsutil.h>

// Flags ----------------------------------------------------------------------

static int flags(const int *values, size_t count, unsigned bits)
{
    int result = 0;
    for (size_t i = 0; i < count; ++i) {
        if (bits & (1u << i)) {
            result |= values[i];
        }
    }
    return result;
}

#define WCSR_FLAGS(values, bits) flags(values, sizeof(values) / sizeof(*values), bits)

// Each array has the order of the constants in Rust.

// ParseFlags in src/header.rs.
int wcsr_header_parse_flags(unsigned bits)
{
    static const int values[] = {
        WCSHDR_CROTAia,  WCSHDR_VELREFa,  WCSHDR_CD00i00j, WCSHDR_PC00i00j,
        WCSHDR_PROJPn,   WCSHDR_CD0i_0ja, WCSHDR_PC0i_0ja, WCSHDR_PV0i_0ma,
        WCSHDR_PS0i_0ma, WCSHDR_DOBSn,    WCSHDR_OBSGLBHn, WCSHDR_RADECSYS,
        WCSHDR_EPOCHa,   WCSHDR_VSOURCE,  WCSHDR_DATEREF,  WCSHDR_LONGKEY,
        WCSHDR_CNAMn,    WCSHDR_AUXIMG,   WCSHDR_ALLIMG,   WCSHDR_reject,
        WCSHDR_strict,
    };
    return WCSR_FLAGS(values, bits);
}

// KeywordTypes in src/header.rs.
int wcsr_header_keyword_types(unsigned bits)
{
    static const int values[] = {WCSHDR_IMGHEAD, WCSHDR_BIMGARR, WCSHDR_PIXLIST};
    return WCSR_FLAGS(values, bits);
}

// WriteFlags in src/header/write.rs.
int wcsr_header_write_flags(unsigned bits)
{
    static const int values[] = {
        WCSHDO_DOBSn,  WCSHDO_TPCn_ka, WCSHDO_PVn_ma,
        WCSHDO_CRPXna, WCSHDO_CNAMna,  WCSHDO_WCSNna,
    };
    return WCSR_FLAGS(values, bits);
}

// Format flags for 12 to 17 significant digits. Zero for other numbers.
int wcsr_header_write_format(int digits, int exponent)
{
    static const int values[] = {WCSHDO_P12, WCSHDO_P13, WCSHDO_P14,
                                 WCSHDO_P15, WCSHDO_P16, WCSHDO_P17};
    if (digits < 12 || digits > 17) {
        return 0;
    }
    return values[digits - 12] | (exponent ? WCSHDO_EFMT : 0);
}

// Parsing --------------------------------------------------------------------

struct wcsr_list {
    struct wcsprm *all;
    int count;
};

void wcsr_list_free(struct wcsr_list *list)
{
    if (list->all != NULL) {
        wcsvfree(&list->count, &list->all);
    }
    free(list);
}

static int finish(struct wcsr_list *list, int status, struct wcsr_list **output)
{
    if (status) {
        wcsr_list_free(list);
        return status;
    }
    *output = list;
    return 0;
}

// Parse count cards of an image header, which must have passed guard_cards in
// src/header.rs. For a negative ctrl, WCSLIB removes cards from the header
// and may write a terminator behind them. Release the list with
// wcsr_list_free().
int wcsr_parse(char *header, int count, int relax, int ctrl, int *rejected,
               struct wcsr_list **output)
{
    struct wcsr_list *list = calloc(1, sizeof(*list));
    if (list == NULL) {
        return WCSR_NO_MEMORY;
    }
    int status = wcspih(header, count, relax, ctrl, rejected, &list->count, &list->all);
    return finish(list, status, output);
}

// As wcsr_parse() for the header of a binary table. columns can be null.
int wcsr_parse_table(char *header, int count, int relax, int ctrl, int types,
                     int *columns, int *rejected, struct wcsr_list **output)
{
    struct wcsr_list *list = calloc(1, sizeof(*list));
    if (list == NULL) {
        return WCSR_NO_MEMORY;
    }
    int status = wcsbth(header, count, relax, ctrl, types, columns, rejected,
                        &list->count, &list->all);
    return finish(list, status, output);
}

int wcsr_list_count(const struct wcsr_list *list)
{
    return list->count;
}

// Element of the list, still owned by the list.
struct wcsprm *wcsr_list_get(struct wcsr_list *list, int index)
{
    return list->all + index;
}

// Writing --------------------------------------------------------------------

// Whether text fits on a card with its quotes doubled.
static int fits(const char *text)
{
    size_t length = 0;
    for (size_t i = 0; i < 72 && text[i] != '\0'; ++i) {
        length += text[i] == '\'' ? 2 : 1;
    }
    return length <= 68;
}

static int all_fit(const struct wcsprm *wcs)
{
    const char *const texts[] = {
        wcs->wcsname, wcs->timesys, wcs->trefpos, wcs->trefdir, wcs->plephem,
        wcs->timeunit, wcs->dateref, wcs->dateobs, wcs->datebeg, wcs->dateavg,
        wcs->dateend, wcs->obsorbit, wcs->radesys, wcs->specsys, wcs->ssysobs,
        wcs->ssyssrc,
    };
    for (size_t i = 0; i < sizeof(texts) / sizeof(*texts); ++i) {
        if (!fits(texts[i])) {
            return 0;
        }
    }
    for (int i = 0; i < wcs->naxis; ++i) {
        if (!fits(wcs->ctype[i]) || !fits(wcs->cunit[i]) ||
            (wcs->cname != NULL && !fits(wcs->cname[i]))) {
            return 0;
        }
    }
    for (int i = 0; i < wcs->nps; ++i) {
        if (!fits(wcs->ps[i].value)) {
            return 0;
        }
    }
    return 1;
}

enum { WCSR_LONG_TEXT = -2 };

// Write a struct that is set up as count cards. Release them with
// wcsr_header_free(), also after a failure.
int wcsr_header_write(struct wcsprm *wcs, int ctrl, int *count, char **cards,
                      struct wcsr_error *error)
{
    if (!all_fit(wcs)) {
        return WCSR_LONG_TEXT;
    }
    int status = wcshdo(ctrl, wcs, count, cards);
    if (status) {
        wcsr_copy_error(wcs->err, error);
    }
    return status;
}

void wcsr_header_free(char *cards)
{
    wcsdealloc(cards);
}

// Keyword records, fitshdr.h -------------------------------------------------

// src/header/records.rs mirrors this layout as NativeRecord.
struct wcsr_record {
    int kind;
    unsigned defects;
    int unit_length;
    char keyword[12];
    long long integer;
    double number[2];
    char text[80];
    char comment[88];
};

_Static_assert(sizeof(struct wcsr_record) ==
                   3 * sizeof(int) + 12 + sizeof(long long) + 2 * sizeof(double) +
                       80 + 88,
               "struct wcsr_record must match NativeRecord in Rust");
_Static_assert(sizeof(((struct fitskey *)0)->keyword) <= 12 &&
                   sizeof(((struct fitskey *)0)->comment) <= 88 &&
                   sizeof(((struct fitskey *)0)->keyvalue.s) <= 80 &&
                   sizeof(((struct fitskey *)0)->keyvalue.c) == 2 * sizeof(double),
               "struct wcsr_record must hold the members of struct fitskey");

int wcsr_records_kind(int status)
{
    switch (status) {
    case FITSHDRERR_NULL_POINTER:
        return WCSR_KIND_NULL_POINTER;
    case FITSHDRERR_MEMORY:
        return WCSR_KIND_MEMORY;
    case FITSHDRERR_FLEX_PARSER:
        return WCSR_KIND_PARSER;
    default:
        return WCSR_KIND_OTHER;
    }
}

// WCSLIB has no text for FITSHDRERR_DATA_TYPE.
const char *wcsr_records_text(int status)
{
    return status >= 0 && status <= FITSHDRERR_FLEX_PARSER ? fitshdr_errmsg[status]
                                                         : NULL;
}

// Parse count cards. Release the keys with wcsr_records_free(), also after a
// failure.
int wcsr_records_parse(const char *header, int count, struct fitskey **keys)
{
    int rejected = 0;
    return fitshdr(header, count, 0, NULL, &rejected, keys);
}

void wcsr_records_free(struct fitskey *keys)
{
    wcsdealloc(keys);
}

// WCSLIB stores 64-bit integers as such or in groups of nine digits.
static long long integer64(const struct fitskey *key)
{
#ifdef WCSLIB_INT64
    return (long long)key->keyvalue.k;
#else
    return (key->keyvalue.k[2] * 1000000000LL + key->keyvalue.k[1]) * 1000000000LL +
           key->keyvalue.k[0];
#endif
}

static void long_integer(const struct fitskey *key, char *text, size_t size)
{
    int last = 7;
    while (last > 0 && key->keyvalue.l[last] == 0) {
        --last;
    }
    int length = snprintf(text, size, "%d", key->keyvalue.l[last]);
    for (int i = last - 1; i >= 0; --i) {
        length += snprintf(text + length, size - (size_t)length, "%09d",
                           abs(key->keyvalue.l[i]));
    }
}

// Copy the key at index, which is below the number of cards. Returns 0 if
// WCSLIB did not use it.
int wcsr_records_get(const struct fitskey *keys, int index, struct wcsr_record *output)
{
    static const int defects[] = {FITSHDR_KEYWORD, FITSHDR_KEYVALUE, FITSHDR_COMMENT,
                                  FITSHDR_KEYREC, FITSHDR_TRAILER};
    const struct fitskey *key = keys + index;
    if (key->keyno == 0) {
        return 0;
    }
    memset(output, 0, sizeof(*output));
    output->kind = key->type;
    for (size_t i = 0; i < sizeof(defects) / sizeof(*defects); ++i) {
        if (key->status & defects[i]) {
            output->defects |= 1u << i;
        }
    }
    output->unit_length = key->ulen;
    memcpy(output->keyword, key->keyword, sizeof(key->keyword));
    memcpy(output->comment, key->comment, sizeof(key->comment));
    switch (key->type) {
    case 1:
    case 2:
        output->integer = key->keyvalue.i;
        break;
    case 3:
        output->integer = integer64(key);
        break;
    case 4:
        // At most eight groups of nine digits with a sign.
        long_integer(key, output->text, sizeof(output->text));
        break;
    case 5:
        output->number[0] = key->keyvalue.f;
        break;
    case 6:
    case 7:
        memcpy(output->number, key->keyvalue.c, sizeof(output->number));
        break;
    default:
        if (key->type > 0 && key->type % 10 == 8) {
            memcpy(output->text, key->keyvalue.s, sizeof(key->keyvalue.s));
        }
        break;
    }
    return 1;
}

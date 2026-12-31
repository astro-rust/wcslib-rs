#include "wcsr.h"

#include <string.h>
#include <wcs.h>
#include <wcsprintf.h>

void wcsr_init(void)
{
    wcserr_enable(1);
}

void wcsr_version(int version[3])
{
    wcslib_version(version);
}

void wcsr_copy_text(char *output, const char *text, size_t size)
{
    size_t length = 0;
    if (text != NULL) {
        while (length + 1 < size && text[length] != '\0') {
            ++length;
        }
        memcpy(output, text, length);
    }
    output[length] = '\0';
}

void wcsr_copy_error(const struct wcserr *err, struct wcsr_error *output)
{
    memset(output, 0, sizeof(*output));
    if (err == NULL) {
        return;
    }
    output->status = err->status;
    output->line_no = err->line_no;
    wcsr_copy_text(output->function, err->function, sizeof(output->function));
    wcsr_copy_text(output->file, err->file, sizeof(output->file));
    wcsr_copy_text(output->message, err->msg, sizeof(output->message));
}

int wcsr_capture_begin(void)
{
    return wcsprintf_set(NULL);
}

const char *wcsr_capture_text(void)
{
    return wcsprintf_buf();
}

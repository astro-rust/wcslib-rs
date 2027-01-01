// What all files of the shim share: errors, texts and captured output.
#include "wcsr.h"

#include <stdio.h>
#include <stdlib.h>
#include <wcsmath.h>
#include <wcsprintf.h>

int wcsr_no_memory(void)
{
    return WCSR_NO_MEMORY;
}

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

int wcsr_take_error(int status, struct wcserr **err, struct wcsr_error *output)
{
    wcsr_copy_error(*err, output);
    wcserr_clear(err);
    return status;
}

char *wcsr_capture(void (*call)(void *), void *data)
{
    if (wcsprintf_set(NULL)) {
        return NULL;
    }
    call(data);
    const char *buffer = wcsprintf_buf();
    size_t size = buffer != NULL ? strlen(buffer) + 1 : 1;
    char *text = malloc(size);
    if (text != NULL) {
        wcsr_copy_text(text, buffer, size);
    }
    // Release the buffer of this thread.
    wcsprintf_set(stdout);
    return text;
}

void wcsr_free_text(char *text)
{
    free(text);
}

double wcsr_undefined(void)
{
    return UNDEFINED;
}

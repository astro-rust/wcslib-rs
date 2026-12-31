// Shared declarations of the C shim between the Rust crate and WCSLIB.
//
// Every function here is private to the crate and starts with wcsr_. The
// shim is compiled against the headers of the linked WCSLIB, so struct
// layouts never appear in Rust.
#ifndef WCSR_H
#define WCSR_H

#include <stddef.h>
#include <wcserr.h>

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

// Enable WCSLIB's error messages. Call once per process.
void wcsr_init(void);

// Store the major, minor and patch numbers of the linked library.
void wcsr_version(int version[3]);

// Copy err to output. A null err clears output. Long strings are cut.
void wcsr_copy_error(const struct wcserr *err, struct wcsr_error *output);

// Copy at most size - 1 bytes of text (which may be null) and terminate them.
void wcsr_copy_text(char *output, const char *text, size_t size);

// Redirect wcsprintf output of this thread to an empty buffer. Nonzero if
// the buffer cannot be allocated.
int wcsr_capture_begin(void);

// Text written since wcsr_capture_begin(), or null.
const char *wcsr_capture_text(void);

#endif

// Projection parameters shared by projection.c and celestial.c.
#ifndef WCSR_PROJECTION_H
#define WCSR_PROJECTION_H

#include <prj.h>

#include "wcsr.h"

// Projection parameters that Rust passes in and reads back.
#define WCSR_PVN 30

_Static_assert(PVN >= WCSR_PVN, "WCSLIB must hold at least 30 parameters");

// Settings of a projection. src/projection.rs mirrors this as Settings.
struct wcsr_prj_settings {
    double r0; // zero for WCSLIB's default
    double pv[WCSR_PVN];
    double phi0;
    double theta0;
    unsigned int pv_given; // bit m: pv[m] is given
    int fiducial_given;    // phi0 and theta0 are given
    int bounds;
    char code[4];
};

_Static_assert(sizeof(struct wcsr_prj_settings) ==
                   33 * sizeof(double) + 4 * sizeof(int),
               "struct wcsr_prj_settings must match Settings in Rust");

// Initialize projection and store the settings. Does not call prjset.
void wcsr_prj_store(struct prjprm *projection,
                    const struct wcsr_prj_settings *settings);

// Independent copy of a projection, or null if memory is short.
struct prjprm *wcsr_prj_copy(const struct prjprm *projection);

#endif

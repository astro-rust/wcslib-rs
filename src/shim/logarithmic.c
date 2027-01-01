// Logarithmic axes: log.h.
#include "wcsr.h"

#include <log.h>

const char *wcsr_log_text(int status)
{
    return status >= 0 && status <= LOGERR_BAD_WORLD ? log_errmsg[status] : NULL;
}

int wcsr_log_kind(int status)
{
    switch (status) {
    case LOGERR_NULL_POINTER:
        return WCSR_KIND_NULL_POINTER;
    case LOGERR_BAD_LOG_REF_VAL:
        return WCSR_KIND_INVALID_PARAMETER;
    case LOGERR_BAD_X:
        return WCSR_KIND_INVALID_PIXEL;
    case LOGERR_BAD_WORLD:
        return WCSR_KIND_INVALID_WORLD;
    default:
        return WCSR_KIND_OTHER;
    }
}

int wcsr_logx2s(double crval, int count, const double *x, double *logc,
                int *stat)
{
    int status = logx2s(crval, count, 1, 1, x, logc, stat);
    return status == LOGERR_BAD_X ? 0 : status;
}

int wcsr_logs2x(double crval, int count, const double *logc, double *x,
                int *stat)
{
    int status = logs2x(crval, count, 1, 1, logc, x, stat);
    return status == LOGERR_BAD_WORLD ? 0 : status;
}

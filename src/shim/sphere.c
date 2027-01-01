// Rotations and offsets on the sphere: sph.h. These functions cannot fail.
#include <sph.h>
#include <wcstrig.h>

// Fill the cosine and sine of the second Euler angle.
void wcsr_sph_complete(double euler[5])
{
    euler[3] = cosd(euler[1]);
    euler[4] = sind(euler[1]);
}

// Rotate count [longitude, latitude] pairs.
void wcsr_sph_rotate(const double euler[5], int to_celestial, int count,
                     const double *input, double *output)
{
    if (to_celestial) {
        sphx2s(euler, count, 0, 2, 2, input, input + 1, output, output + 1);
    } else {
        sphs2x(euler, count, 0, 2, 2, input, input + 1, output, output + 1);
    }
}

// The four vectors are separate storage of count values each.
void wcsr_sph_distance(int count, double longitude, double latitude,
                       const double *lng, const double *lat, double *distance,
                       double *angle)
{
    sphdpa(count, longitude, latitude, lng, lat, distance, angle);
}

void wcsr_sph_offset(int count, double longitude, double latitude,
                     const double *distance, const double *angle, double *lng,
                     double *lat)
{
    sphpad(count, longitude, latitude, distance, angle, lng, lat);
}

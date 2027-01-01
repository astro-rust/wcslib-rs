//! Rotations and offsets on the sphere. Wraps `sph.h`.
//!
//! [`EulerAngles`] rotates between the native coordinates of a map projection
//! and celestial coordinates. [`distance_and_position_angle`] and
//! [`offset_by`] relate points of one coordinate system to each other.
//!
//! All angles are in degrees. Points are `[longitude, latitude]` pairs. A
//! point with a NaN or infinite value gives a NaN result. WCSLIB does not
//! check that latitudes are within ±90 degrees.
//!
//! ```
//! use wcslib_rust::sphere::{distance_and_position_angle, offset_by};
//!
//! // From Betelgeuse to Rigel, in right ascension and declination.
//! let betelgeuse = [88.792939, 7.407064];
//! let rigel = [78.634467, -8.201638];
//! let [[distance, position_angle]] = distance_and_position_angle(betelgeuse, &[rigel])[..]
//! else {
//!     unreachable!("one row per point")
//! };
//! assert!((distance - 18.6).abs() < 0.1);
//! assert!((position_angle - -146.8).abs() < 0.1); // measured from north to east
//!
//! let back = offset_by(betelgeuse, &[[distance, position_angle]]);
//! assert!((back[0][0] - rigel[0]).abs() < 1e-12);
//! assert!((back[0][1] - rigel[1]).abs() < 1e-12);
//! ```

use std::ffi::c_int;

use crate::error::Error;
use crate::projection::{CHUNK, is_finite};

/// Rotation between the native coordinates of a projection and celestial
/// coordinates.
///
/// Wraps the array `eul[5]` of `sphx2s` and `sphs2x`. A
/// [`Celestial`](crate::celestial::Celestial) reports its own rotation with
/// [`euler_angles`](crate::celestial::Celestial::euler_angles).
///
/// ```
/// use wcslib_rust::sphere::EulerAngles;
///
/// // Galactic coordinates as the "native" system of ICRS: the galactic pole
/// // in ICRS, and the galactic longitude of the celestial pole.
/// let galactic = EulerAngles::new(192.85948, 90.0 - 27.12825, 122.93192)?;
/// let centre = galactic.native_to_sky(&[[0.0, 0.0]]);
/// assert!((centre[0][0] - 266.40499).abs() < 1e-4);
/// assert!((centre[0][1] - -28.93617).abs() < 1e-4);
/// # Ok::<(), wcslib_rust::Error>(())
/// ```
#[doc(alias = "eul")]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EulerAngles([f64; 5]);

impl EulerAngles {
    /// Define a rotation.
    ///
    /// - `native_pole_longitude`: celestial longitude of the native pole.
    /// - `native_pole_colatitude`: celestial colatitude of the native pole,
    ///   which is 90 degrees minus its latitude.
    /// - `celestial_pole_longitude`: native longitude of the celestial pole.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for a value that is not finite.
    pub fn new(
        native_pole_longitude: f64,
        native_pole_colatitude: f64,
        celestial_pole_longitude: f64,
    ) -> Result<Self, Error> {
        let mut euler = [
            native_pole_longitude,
            native_pole_colatitude,
            celestial_pole_longitude,
            0.0,
            0.0,
        ];
        if euler.iter().any(|angle| !angle.is_finite()) {
            return Err(Error::invalid("angles", "must be finite"));
        }
        // SAFETY: the array has the five elements that the shim expects.
        unsafe { native::wcsr_sph_complete(euler.as_mut_ptr()) };
        Ok(Self(euler))
    }

    /// Adopt the array that WCSLIB computed.
    pub(crate) fn from_raw(euler: [f64; 5]) -> Self {
        Self(euler)
    }

    /// Celestial longitude of the native pole.
    #[must_use]
    pub fn native_pole_longitude(&self) -> f64 {
        self.0[0]
    }

    /// Celestial colatitude of the native pole, equal to the native
    /// colatitude of the celestial pole.
    #[must_use]
    pub fn native_pole_colatitude(&self) -> f64 {
        self.0[1]
    }

    /// Native longitude of the celestial pole.
    #[must_use]
    pub fn celestial_pole_longitude(&self) -> f64 {
        self.0[2]
    }

    /// Rotate native `[phi, theta]` to celestial `[longitude, latitude]`.
    /// Wraps `sphx2s`.
    ///
    /// Longitudes are in 0 to 360 degrees, or in −360 to 0 degrees if the
    /// celestial longitude of the native pole is negative.
    #[doc(alias = "sphx2s")]
    #[must_use]
    pub fn native_to_sky(&self, native: &[[f64; 2]]) -> Vec<[f64; 2]> {
        let mut celestial = native.to_vec();
        self.rotate(true, &mut celestial);
        celestial
    }

    /// [`Self::native_to_sky`] in place.
    pub fn native_to_sky_in_place(&self, points: &mut [[f64; 2]]) {
        self.rotate(true, points);
    }

    /// Rotate celestial `[longitude, latitude]` to native `[phi, theta]`.
    /// Wraps `sphs2x`.
    ///
    /// Longitudes are in −180 to 180 degrees.
    #[doc(alias = "sphs2x")]
    #[must_use]
    pub fn sky_to_native(&self, celestial: &[[f64; 2]]) -> Vec<[f64; 2]> {
        let mut native = celestial.to_vec();
        self.rotate(false, &mut native);
        native
    }

    /// [`Self::sky_to_native`] in place.
    pub fn sky_to_native_in_place(&self, points: &mut [[f64; 2]]) {
        self.rotate(false, points);
    }

    fn rotate(&self, to_celestial: bool, points: &mut [[f64; 2]]) {
        let mut rotated = [[0.0; 2]; CHUNK];
        for points in points.chunks_mut(CHUNK) {
            // SAFETY: both arrays hold points.len() <= CHUNK pairs.
            unsafe {
                native::wcsr_sph_rotate(
                    self.0.as_ptr(),
                    c_int::from(to_celestial),
                    points.len() as c_int,
                    points.as_ptr().cast(),
                    rotated.as_mut_ptr().cast(),
                );
            }
            store(points, &rotated);
        }
    }
}

/// Angular distance and position angle of `points` as seen from `reference`.
/// Wraps `sphdpa`.
///
/// Returns `[distance, position_angle]` rows. The distance is in 0 to 180
/// degrees. The position angle is in −180 to 180 degrees, zero towards the
/// pole of the coordinate system and positive towards increasing longitude,
/// for equatorial coordinates from north through east. It is arbitrary where
/// the distance is 0 or 180 degrees.
#[doc(alias = "sphdpa")]
#[must_use]
pub fn distance_and_position_angle(reference: [f64; 2], points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut rows = points.to_vec();
    around(
        reference,
        &mut rows,
        |count, [lng, lat], [distance, angle]| {
            // SAFETY: the caller passes separate arrays of at least count values.
            unsafe {
                native::wcsr_sph_distance(
                    count,
                    reference[0],
                    reference[1],
                    lng.as_ptr(),
                    lat.as_ptr(),
                    distance.as_mut_ptr(),
                    angle.as_mut_ptr(),
                );
            }
        },
    );
    rows
}

/// Points at given distances and position angles from `reference`.
/// Wraps `sphpad`.
///
/// Takes `[distance, position_angle]` rows and returns
/// `[longitude, latitude]` rows. This is the inverse of
/// [`distance_and_position_angle`]. Longitudes are in 0 to 360 degrees, or in
/// −360 to 0 degrees if the longitude of `reference` is negative.
#[doc(alias = "sphpad")]
#[must_use]
pub fn offset_by(reference: [f64; 2], offsets: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut rows = offsets.to_vec();
    around(
        reference,
        &mut rows,
        |count, [distance, angle], [lng, lat]| {
            // SAFETY: the caller passes separate arrays of at least count values.
            unsafe {
                native::wcsr_sph_offset(
                    count,
                    reference[0],
                    reference[1],
                    distance.as_ptr(),
                    angle.as_ptr(),
                    lng.as_mut_ptr(),
                    lat.as_mut_ptr(),
                );
            }
        },
    );
    rows
}

type Columns = [[f64; CHUNK]; 2];

/// Replace `rows` by the result of `call`, which works on separate columns.
fn around(
    reference: [f64; 2],
    rows: &mut [[f64; 2]],
    call: impl Fn(c_int, &Columns, &mut Columns),
) {
    if !is_finite(&reference) {
        rows.fill([f64::NAN; 2]);
        return;
    }
    let mut input = [[0.0; CHUNK]; 2];
    let mut output = [[0.0; CHUNK]; 2];
    for rows in rows.chunks_mut(CHUNK) {
        for (i, row) in rows.iter().enumerate() {
            input[0][i] = row[0];
            input[1][i] = row[1];
        }
        call(rows.len() as c_int, &input, &mut output);
        for (i, row) in rows.iter_mut().enumerate() {
            *row = if is_finite(row) {
                [output[0][i], output[1][i]]
            } else {
                [f64::NAN; 2]
            };
        }
    }
}

/// Copy results over their inputs, with NaN where the input is not finite.
fn store(points: &mut [[f64; 2]], results: &[[f64; 2]; CHUNK]) {
    for (point, result) in points.iter_mut().zip(results) {
        *point = if is_finite(point) {
            *result
        } else {
            [f64::NAN; 2]
        };
    }
}

mod native {
    use std::ffi::{c_double, c_int};

    unsafe extern "C" {
        pub fn wcsr_sph_complete(euler: *mut c_double);
        pub fn wcsr_sph_rotate(
            euler: *const c_double,
            to_celestial: c_int,
            count: c_int,
            input: *const c_double,
            output: *mut c_double,
        );
        pub fn wcsr_sph_distance(
            count: c_int,
            longitude: c_double,
            latitude: c_double,
            lng: *const c_double,
            lat: *const c_double,
            distance: *mut c_double,
            angle: *mut c_double,
        );
        pub fn wcsr_sph_offset(
            count: c_int,
            longitude: c_double,
            latitude: c_double,
            distance: *const c_double,
            angle: *const c_double,
            lng: *mut c_double,
            lat: *mut c_double,
        );
    }
}

//! Two-dimensional sky images. A typed layer over [`Wcs`].

use std::fmt;

use crate::coordinates::{PixelOrigin, Points, Status};
use crate::error::Error;
use crate::header::parser::header_constructors;
use crate::params::WcsParams;
use crate::wcs::{Direction, Wcs};

const SMALL_BATCH: usize = 16;
const MEDIUM_BATCH: usize = 128;
const CHUNK: usize = 1024;

/// The WCS of a two-dimensional image of the sky.
///
/// A [`Wcs`] with two axes, one celestial longitude and one latitude. World
/// coordinates are `[longitude, latitude]` in degrees, whatever the order of
/// the FITS axes, and every row has its own status.
///
/// Distortions that WCSLIB reads from the header, such as SIP, TPV, TNX, ZPX
/// and DSS, are part of the transformation.
///
/// Axes without a projection, such as `RA` and `DEC` or `GLON` and `GLAT`,
/// are accepted too. WCSLIB treats them as linear: the longitude is not wrapped
/// to 360 degrees, and a pixel beyond a pole is a
/// [`CoordinateError::LatitudeOutOfRange`](crate::error::CoordinateError::LatitudeOutOfRange).
///
/// Older SCAMP files describe a TPV distortion with `PVi_m` cards but call the
/// projection `TAN`. They are an [`Error::Library`] of `wcsset`, because TAN
/// has no such parameters. Read them with [`WcsParams`] and name the
/// distortion with [`set_ctype`](WcsParams::set_ctype)`(&["RA---TPV",
/// "DEC--TPV"])`, or drop the cards with [`set_pv`](WcsParams::set_pv)`(&[])`
/// if the header has SIP coefficients as well. Then call
/// [`into_wcs`](WcsParams::into_wcs) and convert the result.
///
/// Read the primary representation of a header directly, or convert a [`Wcs`]
/// with [`TryFrom`], for example an alternate representation of a
/// [`WcsHeader`](crate::header::WcsHeader).
/// [`Self::as_wcs`] gives access to everything else, in the order of the FITS
/// axes.
///
/// ```
/// use wcslib_rust::{CelestialWcs, PixelOrigin, Wcs};
///
/// # fn main() -> Result<(), wcslib_rust::Error> {
/// let wcs = CelestialWcs::try_from(
///     Wcs::builder(2)
///         .ctype(["DEC--TAN", "RA---TAN"])
///         .crval([22.0, 83.0])
///         .cdelt([0.01, -0.01])
///         .build()?,
/// )?;
/// let [ra, dec] = wcs.pixel_to_world_one([0.0, 0.0], PixelOrigin::OneBased)?;
/// assert!((ra - 83.0).abs() < 1e-12 && (dec - 22.0).abs() < 1e-12);
/// assert_eq!(wcs.as_wcs().crval(), [22.0, 83.0]);
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone)]
pub struct CelestialWcs {
    wcs: Wcs,
    longitude_axis: usize,
}

impl CelestialWcs {
    header_constructors!(read);

    /// Axis type of the longitude, for example `RA---TAN`.
    ///
    /// [`ctype`](WcsParams::ctype) and the other keyword values are in
    /// the order of the FITS axes.
    pub fn longitude_ctype(&self) -> &str {
        self.wcs.ctype()[self.longitude_axis]
    }

    /// Axis type of the latitude, for example `DEC--TAN`.
    pub fn latitude_ctype(&self) -> &str {
        self.wcs.ctype()[1 - self.longitude_axis]
    }

    /// Zero-based FITS axis indices for `[longitude, latitude]`, in that order.
    ///
    /// If `CTYPE1` is `DEC--TAN` and `CTYPE2` is `RA---TAN`, this returns
    /// `[1, 0]`.
    pub fn celestial_axis_indices(&self) -> [usize; 2] {
        [self.longitude_axis, 1 - self.longitude_axis]
    }

    /// The RADESYS reference system for equatorial or ecliptic axes, when applicable.
    pub fn radesys(&self) -> Option<&str> {
        Some(self.wcs.radesys()).filter(|radesys| !radesys.is_empty())
    }

    /// The general form of this WCS, with all keyword values.
    ///
    /// Its transforms and values are in the order of the FITS axes.
    pub fn as_wcs(&self) -> &Wcs {
        &self.wcs
    }

    /// Give up the restriction to sky images.
    pub fn into_wcs(self) -> Wcs {
        self.wcs
    }

    /// Transform `[axis_1, axis_2]` pixels to `[longitude_deg, latitude_deg]`.
    ///
    /// Wraps `wcsp2s`. World coordinates use the frame in the header. Each row has an
    /// independent result, in input order. Image dimensions do not clip the
    /// coordinates. The projection's domain still applies.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] if WCSLIB fails the whole batch. Invalid
    /// input or output coordinates are reported in [`Points::status`].
    #[doc(alias = "wcsp2s")]
    pub fn pixel_to_world(
        &self,
        pixels: &[[f64; 2]],
        origin: PixelOrigin,
    ) -> Result<Points, Error> {
        let mut output = Points::new(pixels.len());
        let (world, status) = output.slices();
        self.transform(pixels, origin, false, world, status)?;
        Ok(output)
    }

    /// Transform `[longitude_deg, latitude_deg]` to `[axis_1, axis_2]` pixels.
    ///
    /// Wraps `wcss2p`. Supply angles in the frame in the header. Each row has an independent
    /// result, in input order.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] if WCSLIB fails the whole batch. Invalid
    /// sky coordinates or transformed pixels are reported in [`Points::status`].
    #[doc(alias = "wcss2p")]
    pub fn world_to_pixel(&self, world: &[[f64; 2]], origin: PixelOrigin) -> Result<Points, Error> {
        let mut output = Points::new(world.len());
        let (pixels, status) = output.slices();
        self.transform(world, origin, true, pixels, status)?;
        Ok(output)
    }

    /// As [`Self::pixel_to_world`], writing into slices of the caller.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_world`], and [`Error::InvalidArgument`] unless
    /// all slices have the same length.
    #[doc(alias = "wcsp2s")]
    pub fn pixel_to_world_into(
        &self,
        pixels: &[[f64; 2]],
        origin: PixelOrigin,
        world: &mut [[f64; 2]],
        status: &mut [Status],
    ) -> Result<(), Error> {
        self.transform(pixels, origin, false, world, status)
    }

    /// As [`Self::world_to_pixel`], writing into slices of the caller.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_world_into`].
    #[doc(alias = "wcss2p")]
    pub fn world_to_pixel_into(
        &self,
        world: &[[f64; 2]],
        origin: PixelOrigin,
        pixels: &mut [[f64; 2]],
        status: &mut [Status],
    ) -> Result<(), Error> {
        self.transform(world, origin, true, pixels, status)
    }

    /// Transform one pixel to `[longitude_deg, latitude_deg]`. Wraps `wcsp2s`.
    ///
    /// The result is that of [`Self::pixel_to_world`] for a single row.
    /// Prefer that method for many pixels.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Coordinate`] if the pixel has no sky position, and
    /// [`Error::Library`] if WCSLIB fails otherwise.
    #[doc(alias = "wcsp2s")]
    pub fn pixel_to_world_one(
        &self,
        pixel: [f64; 2],
        origin: PixelOrigin,
    ) -> Result<[f64; 2], Error> {
        self.transform_one(pixel, origin, false)
    }

    /// Transform one `[longitude_deg, latitude_deg]` to a pixel. Wraps `wcss2p`.
    ///
    /// The result is that of [`Self::world_to_pixel`] for a single row.
    /// Prefer that method for many positions.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Coordinate`] if the position is invalid or has no
    /// pixel, and [`Error::Library`] if WCSLIB fails otherwise.
    #[doc(alias = "wcss2p")]
    pub fn world_to_pixel_one(
        &self,
        world: [f64; 2],
        origin: PixelOrigin,
    ) -> Result<[f64; 2], Error> {
        self.transform_one(world, origin, true)
    }

    fn transform_one(
        &self,
        row: [f64; 2],
        origin: PixelOrigin,
        inverse: bool,
    ) -> Result<[f64; 2], Error> {
        let (mut value, mut status) = ([[0.0; 2]], [Status::VALID]);
        self.transform(&[row], origin, inverse, &mut value, &mut status)?;
        match status[0].error() {
            None => Ok(value[0]),
            Some(error) => Err(error.into()),
        }
    }

    fn transform(
        &self,
        coords: &[[f64; 2]],
        origin: PixelOrigin,
        inverse: bool,
        values: &mut [[f64; 2]],
        status: &mut [Status],
    ) -> Result<(), Error> {
        if [values.len(), status.len()] != [coords.len(); 2] {
            return Err(Error::InvalidArgument(
                "an output slice does not match the length of the input",
            ));
        }
        let run = if coords.len() <= SMALL_BATCH {
            Self::transform_with_capacity::<SMALL_BATCH>
        } else if coords.len() <= MEDIUM_BATCH {
            Self::transform_with_capacity::<MEDIUM_BATCH>
        } else {
            Self::transform_with_capacity::<CHUNK>
        };
        run(self, coords, origin, inverse, values, status)
    }

    // Keep the large stack frame separate from calls using the small buffer.
    #[inline(never)]
    fn transform_with_capacity<const CAPACITY: usize>(
        &self,
        coords: &[[f64; 2]],
        origin: PixelOrigin,
        inverse: bool,
        values: &mut [[f64; 2]],
        status: &mut [Status],
    ) -> Result<(), Error> {
        let offset = origin.offset();
        let direction = if inverse {
            Direction::WorldToPixel
        } else {
            Direction::PixelToWorld
        };
        let swap = self.longitude_axis == 1;
        let mut input = [[0.0; 2]; CAPACITY];
        let mut output = [[0.0_f64; 2]; CAPACITY];
        let mut image = [[0.0_f64; 2]; CAPACITY];
        let mut phi = [0.0; CAPACITY];
        let mut theta = [0.0; CAPACITY];
        let mut row_status = [0_u32; CAPACITY];

        for ((chunk, values), status) in coords
            .chunks(CAPACITY)
            .zip(values.chunks_mut(CAPACITY))
            .zip(status.chunks_mut(CAPACITY))
        {
            let mut count = 0;
            for (&[a, b], status) in chunk.iter().zip(&mut *status) {
                *status = check_input([a, b], inverse);
                if status.is_valid() {
                    input[count] = match (inverse, swap) {
                        (true, true) => [b, a],
                        (true, false) => [a, b],
                        (false, _) => [a + offset, b + offset],
                    };
                    count += 1;
                }
            }
            if count > 0 {
                self.wcs.call(
                    direction,
                    input[..count].as_flattened(),
                    output[..count].as_flattened_mut(),
                    image[..count].as_flattened_mut(),
                    &mut phi[..count],
                    &mut theta[..count],
                    &mut row_status[..count],
                )?;
            }
            let mut transformed = output[..count].iter().zip(&row_status);
            for (value, status) in values.iter_mut().zip(status) {
                if status.is_valid()
                    && let Some((&[a, b], &bits)) = transformed.next()
                {
                    *status = Status::from_wcslib(bits);
                    if inverse && swap {
                        *status = status.swapped();
                    }
                    if status.is_valid() {
                        *status = Status::of_output(&[a, b]);
                    }
                    *value = match (inverse, swap) {
                        (true, _) => [a - offset, b - offset],
                        (false, true) => [b, a],
                        (false, false) => [a, b],
                    };
                    if !inverse && status.is_valid() {
                        *status = check_latitude(*value);
                    }
                }
                if !status.is_valid() {
                    *value = [f64::NAN; 2];
                }
            }
        }
        Ok(())
    }
}

/// Check a pixel, or a `[longitude, latitude]` for the inverse.
fn check_input(row: [f64; 2], inverse: bool) -> Status {
    let status = Status::of_input(&row);
    if inverse && status.is_valid() {
        check_latitude(row)
    } else {
        status
    }
}

fn check_latitude([_, latitude]: [f64; 2]) -> Status {
    if (-90.0..=90.0).contains(&latitude) {
        Status::VALID
    } else {
        Status::latitude_out_of_range()
    }
}

/// Whether two linear axes, such as `RA` and `DEC`, form one sky position.
fn is_pair(longitude: &str, latitude: &str) -> bool {
    let same_prefix = |lon, lat| {
        longitude
            .strip_suffix(lon)
            .is_some_and(|prefix| latitude.strip_suffix(lat) == Some(prefix))
    };
    (longitude, latitude) == ("RA", "DEC") || same_prefix("LON", "LAT") || same_prefix("LN", "LT")
}

impl fmt::Display for CelestialWcs {
    /// As for [`Wcs`].
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.wcs.fmt(f)
    }
}

impl From<CelestialWcs> for Wcs {
    fn from(sky: CelestialWcs) -> Self {
        sky.wcs
    }
}

impl TryFrom<Wcs> for CelestialWcs {
    type Error = Error;

    /// # Errors
    ///
    /// Returns [`Error::UnsupportedHeader`] unless the WCS has exactly two
    /// axes that are a longitude and latitude of the same system, both with a
    /// projection or both linear. Also refuses celestial axes with a `-TAB`
    /// lookup table, which can have other units than degrees.
    fn try_from(wcs: Wcs) -> Result<Self, Error> {
        check_axes(&wcs)?;
        // WCSLIB has checked the names of a projected pair.
        let is_sky = match wcs.axis_types() {
            [2200, 2201] | [2201, 2200] => true,
            [2000, 2001] | [2001, 2000] => wcs
                .longitude_type()
                .zip(wcs.latitude_type())
                .is_some_and(|(longitude, latitude)| is_pair(longitude, latitude)),
            _ => false,
        };
        match wcs.longitude_axis() {
            Some(longitude_axis) if is_sky => Ok(Self {
                wcs,
                longitude_axis,
            }),
            _ => Err(Error::UnsupportedHeader(
                "expected a celestial longitude and latitude of one system",
            )),
        }
    }
}

fn read(cards: &[[u8; 80]]) -> Result<CelestialWcs, Error> {
    let params = WcsParams::from_header_cards(cards)?;
    // Name the reason before the setup asks for tables.
    check_axes(&params)?;
    params.into_wcs()?.try_into()
}

fn check_axes(params: &WcsParams) -> Result<(), Error> {
    if params.naxis() != 2 {
        return Err(Error::UnsupportedHeader("expected two image axes"));
    }
    if params.table_count() > 0 {
        return Err(Error::UnsupportedHeader("tabular coordinates"));
    }
    Ok(())
}

//! Two-dimensional sky images. A typed layer over [`Wcs`].

use std::fmt;

use crate::coordinates::PixelOrigin;
use crate::error::{CoordinateError, Error};
use crate::header::parser::header_constructors;
use crate::params::WcsParams;
use crate::wcs::{Direction, Wcs};

const SMALL_BATCH: usize = 16;
const MEDIUM_BATCH: usize = 128;
const CHUNK: usize = 1024;

/// A transformed pair, or the failure of that row.
pub type CoordinateResult = Result<[f64; 2], CoordinateError>;

/// The WCS of a two-dimensional image of the sky.
///
/// A [`Wcs`] with two axes, one celestial longitude and one latitude. World
/// coordinates are `[longitude, latitude]` in degrees, whatever the order of
/// the FITS axes, and every row has its own `Result`.
///
/// Distortions that WCSLIB reads from the header, such as SIP, TPV, TNX, ZPX
/// and DSS, are part of the transformation.
///
/// Axes without a projection, such as `RA` and `DEC` or `GLON` and `GLAT`,
/// are accepted too. WCSLIB treats them as linear: the longitude is not wrapped
/// to 360 degrees, and a pixel beyond a pole is a
/// [`CoordinateError::LatitudeOutOfRange`].
///
/// Older SCAMP files describe a TPV distortion with `PVi_m` cards but call the
/// projection `TAN`. They are an [`Error::Library`] of `wcsset`, because TAN
/// has no such parameters. Read them with [`WcsParams`] and name the
/// distortion with [`set_ctype`](WcsParams::set_ctype)`(&["RA---TPV",
/// "DEC--TPV"])`, or drop the cards with [`set_pv`](WcsParams::set_pv)`(&[])`
/// if the header has SIP coefficients as well. Then call
/// [`set`](WcsParams::set) and convert the result.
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
/// let [ra, dec] = wcs.pixel_to_world_one([0.0, 0.0], PixelOrigin::FitsOneBased)?;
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
    /// `[1, 0]`. For a raw world-to-pixel axis mask, test
    /// `mask & (1 << index) != 0` using the index for the desired sky axis.
    /// Pixel-to-world masks already use the input pixel order.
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
    pub fn into_inner(self) -> Wcs {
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
    /// input or output coordinates are reported in the corresponding
    /// [`CoordinateResult`].
    #[doc(alias = "wcsp2s")]
    pub fn pixel_to_world(
        &self,
        pixels: &[[f64; 2]],
        origin: PixelOrigin,
    ) -> Result<Vec<CoordinateResult>, Error> {
        self.transform(pixels, origin, false)
    }

    /// Transform `[longitude_deg, latitude_deg]` to `[axis_1, axis_2]` pixels.
    ///
    /// Wraps `wcss2p`. Supply angles in the frame in the header. Each row has an independent
    /// result, in input order.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] if WCSLIB fails the whole batch. Invalid
    /// sky coordinates or transformed pixels are reported in the corresponding
    /// [`CoordinateResult`].
    #[doc(alias = "wcss2p")]
    pub fn world_to_pixel(
        &self,
        world: &[[f64; 2]],
        origin: PixelOrigin,
    ) -> Result<Vec<CoordinateResult>, Error> {
        self.transform(world, origin, true)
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
        check_input(pixel, false)?;
        let world = self.wcs.pixel_to_world_one(pixel, origin)?;
        let world = self.celestial_axis_indices().map(|axis| world[axis]);
        check_latitude(world)?;
        Ok(world)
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
        check_input(world, true)?;
        // Swapping two axes is its own inverse.
        let world = self.celestial_axis_indices().map(|axis| world[axis]);
        self.wcs.world_to_pixel_one(world, origin)
    }

    fn transform(
        &self,
        coords: &[[f64; 2]],
        origin: PixelOrigin,
        inverse: bool,
    ) -> Result<Vec<CoordinateResult>, Error> {
        if coords.is_empty() {
            Ok(Vec::new())
        } else if coords.len() <= SMALL_BATCH {
            self.transform_with_capacity::<SMALL_BATCH>(coords, origin, inverse)
        } else if coords.len() <= MEDIUM_BATCH {
            self.transform_with_capacity::<MEDIUM_BATCH>(coords, origin, inverse)
        } else {
            self.transform_with_capacity::<CHUNK>(coords, origin, inverse)
        }
    }

    // Keep the large stack frame separate from calls using the small buffer.
    #[inline(never)]
    fn transform_with_capacity<const CAPACITY: usize>(
        &self,
        coords: &[[f64; 2]],
        origin: PixelOrigin,
        inverse: bool,
    ) -> Result<Vec<CoordinateResult>, Error> {
        let offset = origin.offset();
        let direction = if inverse {
            Direction::WorldToPixel
        } else {
            Direction::PixelToWorld
        };
        let swap = self.longitude_axis == 1;
        let mut results = Vec::with_capacity(coords.len());
        let mut input = [[0.0; 2]; CAPACITY];
        let mut output = [[0.0_f64; 2]; CAPACITY];
        let mut image = [[0.0_f64; 2]; CAPACITY];
        let mut phi = [0.0; CAPACITY];
        let mut theta = [0.0; CAPACITY];
        let mut row_status = [0_u32; CAPACITY];
        let mut skipped = [None; CAPACITY];

        for chunk in coords.chunks(CAPACITY) {
            let mut count = 0;
            for (&[a, b], skip) in chunk.iter().zip(&mut skipped) {
                *skip = check_input([a, b], inverse).err();
                if skip.is_none() {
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
            for skip in &skipped[..chunk.len()] {
                if let Some(error) = skip {
                    results.push(Err(*error));
                    continue;
                }
                let (&[a, b], &status) = transformed.next().expect("one output per valid input");
                let result = if status != 0 {
                    Err(CoordinateError::InvalidCoordinate {
                        fits_axis_mask: status,
                    })
                } else if !a.is_finite() || !b.is_finite() {
                    Err(CoordinateError::NonFiniteOutput)
                } else if inverse {
                    Ok([a - offset, b - offset])
                } else {
                    let world = if swap { [b, a] } else { [a, b] };
                    check_latitude(world).map(|()| world)
                };
                results.push(result);
            }
        }
        Ok(results)
    }
}

/// Check a pixel, or a `[longitude, latitude]` for the inverse.
fn check_input([a, b]: [f64; 2], inverse: bool) -> Result<(), CoordinateError> {
    if !a.is_finite() || !b.is_finite() {
        Err(CoordinateError::NonFiniteInput)
    } else if inverse {
        check_latitude([a, b])
    } else {
        Ok(())
    }
}

fn check_latitude([_, latitude]: [f64; 2]) -> Result<(), CoordinateError> {
    if (-90.0..=90.0).contains(&latitude) {
        Ok(())
    } else {
        Err(CoordinateError::LatitudeOutOfRange)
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
    let params = WcsParams::from_fits_cards(cards)?;
    // Name the reason before the setup asks for tables.
    check_axes(&params)?;
    params.set()?.try_into()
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

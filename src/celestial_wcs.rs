//! Two-dimensional sky images. A typed layer over [`Wcs`].

use std::fmt;

use crate::coordinates::{PixelOrigin, Points, Status};
use crate::error::{Error, Unsupported};
use crate::header::Repairs;
use crate::header::lenient::{self, lenient_constructors};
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
/// to 360 degrees, and a pixel beyond a pole is, with both elements flagged, a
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
    lenient_constructors!("CelestialWcs", read_lenient);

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
    #[doc(alias = "all_pix2world")]
    #[doc(alias = "wcs_pix2world")]
    #[doc(alias = "pixel_to_world_values")]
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
    #[doc(alias = "all_world2pix")]
    #[doc(alias = "wcs_world2pix")]
    #[doc(alias = "world_to_pixel_values")]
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

    /// As [`Self::pixel_to_world_into`], with one slice per coordinate.
    ///
    /// For tables with a column for each coordinate, such as event lists.
    /// Nothing is allocated for the conversion. An invalid row is NaN in both
    /// columns.
    ///
    /// ```
    /// use wcslib_rust::{CelestialWcs, PixelOrigin, Status, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib_rust::Error> {
    /// let wcs = Wcs::builder(2).ctype(["RA---TAN", "DEC--TAN"]).crval([83.0, 22.0]);
    /// let wcs = CelestialWcs::try_from(wcs.build()?)?;
    /// let (x, y) = ([0.0, 1.0, 2.0], [0.0, 0.0, 5.0]);
    /// let (mut lon, mut lat) = ([0.0; 3], [0.0; 3]);
    /// let mut status = [Status::VALID; 3];
    /// wcs.pixel_to_world_columns(
    ///     &x, &y, PixelOrigin::OneBased, &mut lon, &mut lat, &mut status,
    /// )?;
    /// assert!(status.iter().all(|status| status.is_valid()));
    /// assert!((lon[0] - 83.0).abs() < 1e-12 && (lat[0] - 22.0).abs() < 1e-12);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_world_into`].
    #[doc(alias = "wcsp2s")]
    pub fn pixel_to_world_columns(
        &self,
        x: &[f64],
        y: &[f64],
        origin: PixelOrigin,
        lon: &mut [f64],
        lat: &mut [f64],
        status: &mut [Status],
    ) -> Result<(), Error> {
        self.transform_columns([x, y], origin, false, [lon, lat], status)
    }

    /// As [`Self::world_to_pixel_into`], with one slice per coordinate.
    ///
    /// For tables with a column for each coordinate, such as catalogues.
    /// Nothing is allocated for the conversion. An invalid row is NaN in both
    /// columns.
    ///
    /// ```
    /// use wcslib_rust::{CelestialWcs, PixelOrigin, Status, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib_rust::Error> {
    /// let wcs = Wcs::builder(2).ctype(["RA---TAN", "DEC--TAN"]).crval([83.0, 22.0]);
    /// let wcs = CelestialWcs::try_from(wcs.build()?)?;
    /// let (lon, lat) = ([83.0, 263.0], [22.0, -22.0]);
    /// let (mut x, mut y) = ([0.0; 2], [0.0; 2]);
    /// let mut status = [Status::VALID; 2];
    /// wcs.world_to_pixel_columns(
    ///     &lon, &lat, PixelOrigin::OneBased, &mut x, &mut y, &mut status,
    /// )?;
    /// assert!(x[0].abs() < 1e-12 && y[0].abs() < 1e-12);
    /// // The opposite side of the sky is not in a TAN image.
    /// assert!(!status[1].is_valid() && x[1].is_nan() && y[1].is_nan());
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_world_into`].
    #[doc(alias = "wcss2p")]
    pub fn world_to_pixel_columns(
        &self,
        lon: &[f64],
        lat: &[f64],
        origin: PixelOrigin,
        x: &mut [f64],
        y: &mut [f64],
        status: &mut [Status],
    ) -> Result<(), Error> {
        self.transform_columns([lon, lat], origin, true, [x, y], status)
    }

    fn transform_columns(
        &self,
        input: [&[f64]; 2],
        origin: PixelOrigin,
        inverse: bool,
        output: [&mut [f64]; 2],
        status: &mut [Status],
    ) -> Result<(), Error> {
        let rows = input[0].len();
        if input[1].len() != rows {
            return Err(Error::invalid("input", "needs two columns of one length"));
        }
        if [output[0].len(), output[1].len(), status.len()] != [rows; 3] {
            return Err(Error::invalid(
                "output",
                "does not match the length of the input",
            ));
        }
        let run = if rows <= SMALL_BATCH {
            Self::transform_column_chunks::<SMALL_BATCH>
        } else if rows <= MEDIUM_BATCH {
            Self::transform_column_chunks::<MEDIUM_BATCH>
        } else {
            Self::transform_column_chunks::<CHUNK>
        };
        run(self, input, origin, inverse, output, status)
    }

    // Keep the large stack frame separate from calls using the small buffer.
    #[inline(never)]
    fn transform_column_chunks<const CAPACITY: usize>(
        &self,
        [a, b]: [&[f64]; 2],
        origin: PixelOrigin,
        inverse: bool,
        [c, d]: [&mut [f64]; 2],
        status: &mut [Status],
    ) -> Result<(), Error> {
        let mut input = [[0.0; 2]; CAPACITY];
        let mut output = [[0.0; 2]; CAPACITY];
        let columns_in = a.chunks(CAPACITY).zip(b.chunks(CAPACITY));
        let columns_out = c.chunks_mut(CAPACITY).zip(d.chunks_mut(CAPACITY));
        for (((a, b), (c, d)), status) in
            columns_in.zip(columns_out).zip(status.chunks_mut(CAPACITY))
        {
            let (input, output) = (&mut input[..a.len()], &mut output[..a.len()]);
            for (row, (&a, &b)) in input.iter_mut().zip(a.iter().zip(b)) {
                *row = [a, b];
            }
            self.transform_with_capacity::<CAPACITY>(input, origin, inverse, output, status)?;
            for (&[first, second], (c, d)) in output.iter().zip(c.iter_mut().zip(d)) {
                (*c, *d) = (first, second);
            }
        }
        Ok(())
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
    #[doc(alias = "pixel_to_world_values")]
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
    #[doc(alias = "world_to_pixel_values")]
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
        let order = RowOrder::new(self.longitude_axis, origin, inverse);
        if let Some(error) = check_input(row, inverse).error() {
            return Err(error.into());
        }
        let mut output = [0.0; 2];
        let mut bits = [0];
        self.wcs.call(
            order.direction(),
            &order.input(row),
            &mut output,
            &mut [0.0; 2],
            &mut [0.0],
            &mut [0.0],
            &mut bits,
        )?;
        let (value, status) = order.result(output, bits[0]);
        match status.error() {
            None => Ok(value),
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
            return Err(Error::invalid(
                "output",
                "does not match the length of the input",
            ));
        }
        let run = if coords.len() == 1 {
            Self::transform_with_capacity::<1>
        } else if coords.len() <= SMALL_BATCH {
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
        let order = RowOrder::new(self.longitude_axis, origin, inverse);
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
            for (&row, status) in chunk.iter().zip(&mut *status) {
                *status = check_input(row, inverse);
                if status.is_valid() {
                    input[count] = order.input(row);
                    count += 1;
                }
            }
            if count > 0 {
                self.wcs.call(
                    order.direction(),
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
                    && let Some((&row, &bits)) = transformed.next()
                {
                    (*value, *status) = order.result(row, bits);
                }
                if !status.is_valid() {
                    *value = [f64::NAN; 2];
                }
            }
        }
        Ok(())
    }
}

/// How a row of this type and one of WCSLIB differ.
#[derive(Clone, Copy)]
struct RowOrder {
    /// The latitude is the first FITS axis.
    swap: bool,
    offset: f64,
    inverse: bool,
}

impl RowOrder {
    fn new(longitude_axis: usize, origin: PixelOrigin, inverse: bool) -> Self {
        Self {
            swap: longitude_axis == 1,
            offset: origin.offset(),
            inverse,
        }
    }

    fn direction(self) -> Direction {
        if self.inverse {
            Direction::WorldToPixel
        } else {
            Direction::PixelToWorld
        }
    }

    /// A valid input in the order of the FITS axes, with pixels from 1.
    #[inline]
    fn input(self, [a, b]: [f64; 2]) -> [f64; 2] {
        match (self.inverse, self.swap) {
            (true, true) => [b, a],
            (true, false) => [a, b],
            (false, _) => [a + self.offset, b + self.offset],
        }
    }

    /// The result for a row of WCSLIB and its status. The values of an invalid
    /// row are not NaN yet.
    #[inline]
    fn result(self, [a, b]: [f64; 2], bits: u32) -> ([f64; 2], Status) {
        let value = match (self.inverse, self.swap) {
            (true, _) => [a - self.offset, b - self.offset],
            (false, true) => [b, a],
            (false, false) => [a, b],
        };
        // WCSLIB rejects the two axes together.
        let mut status = Status::from_wcslib(if bits == 0 { 0 } else { 0b11 });
        if status.is_valid() {
            status = Status::of_output(&[a, b]);
        }
        if !self.inverse && status.is_valid() {
            status = check_latitude(value, Status::latitude_of_output());
        }
        (value, status)
    }
}

/// Check a pixel, or a `[longitude, latitude]` for the inverse.
fn check_input(row: [f64; 2], inverse: bool) -> Status {
    let status = Status::of_input(&row);
    if inverse && status.is_valid() {
        check_latitude(row, Status::latitude_of_input())
    } else {
        status
    }
}

fn check_latitude([_, latitude]: [f64; 2], invalid: Status) -> Status {
    if (-90.0..=90.0).contains(&latitude) {
        Status::VALID
    } else {
        invalid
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
    /// Returns [`Error::Unsupported`] unless the WCS has exactly two
    /// axes that are a longitude and latitude of the same system, both with a
    /// projection or both linear. Also refuses celestial axes with a `-TAB`
    /// lookup table, which can have other units than degrees.
    fn try_from(wcs: Wcs) -> Result<Self, Error> {
        check_axes(&wcs)?;
        // WCSLIB has checked the names of a projected pair.
        let is_sky = match wcs.axis_types() {
            [2200, 2201] | [2201, 2200] => true,
            [2000, 2001] | [2001, 2000] => wcs
                .longitude_name()
                .zip(wcs.latitude_name())
                .is_some_and(|(longitude, latitude)| is_pair(longitude, latitude)),
            _ => false,
        };
        match wcs.longitude_axis() {
            Some(longitude_axis) if is_sky => Ok(Self {
                wcs,
                longitude_axis,
            }),
            _ => Err(Error::Unsupported(Unsupported::NotOneSkyPosition)),
        }
    }
}

fn read(cards: &[[u8; 80]]) -> Result<CelestialWcs, Error> {
    let params = WcsParams::from_header_cards(cards)?;
    // Name the reason before the setup asks for tables.
    check_axes(&params)?;
    params.into_wcs()?.try_into()
}

fn read_lenient(cards: &[[u8; 80]]) -> Result<(CelestialWcs, Repairs), Error> {
    let (params, repairs) = lenient::read_params(cards)?;
    check_axes(&params)?;
    Ok((params.into_wcs()?.try_into()?, repairs))
}

fn check_axes(params: &WcsParams) -> Result<(), Error> {
    if params.naxis() != 2 {
        return Err(Error::Unsupported(Unsupported::NotTwoAxes));
    }
    if params.table_count() > 0 {
        return Err(Error::Unsupported(Unsupported::TabularAxes));
    }
    Ok(())
}

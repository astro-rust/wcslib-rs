//! Two-dimensional sky images. A typed layer over [`Wcs`] without distortions.

use std::ops::Deref;

use crate::error::{CoordinateError, Error};
use crate::header::{self, header_constructors, keyword, plain_value, starts_with_number};
use crate::params::WcsParams;
use crate::wcs::{Direction, PixelOrigin, Wcs};

const SMALL_BATCH: usize = 16;
const MEDIUM_BATCH: usize = 128;
const CHUNK: usize = 1024;

/// A transformed pair, or the failure of that row.
pub type CoordinateResult = Result<[f64; 2], CoordinateError>;

/// The WCS of a two-dimensional image of the sky.
///
/// A [`Wcs`] with exactly one celestial longitude and latitude axis, and
/// without distortions or `-TAB` lookup tables. World coordinates are
/// `[longitude, latitude]` in degrees, whatever the order of the FITS axes,
/// and every row has its own `Result`.
///
/// The header constructors read the primary representation. They also refuse
/// headers of tables and cubes, and headers with any card of a distortion
/// convention. Create one from a [`Wcs`] with [`TryFrom`] to check only the
/// WCS itself, for example for an alternate representation of a
/// [`WcsHeader`](crate::header_parse::WcsHeader).
#[derive(Debug, Clone)]
pub struct CelestialWcs {
    wcs: Wcs,
    longitude_axis: usize,
}

impl CelestialWcs {
    header_constructors!(read);

    /// Axis type of the longitude, for example `RA---TAN`.
    ///
    /// [`ctype`](WcsParams::ctype) and the other keyword values are in the
    /// order of the FITS axes.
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
                *skip = if !a.is_finite() || !b.is_finite() {
                    Some(CoordinateError::NonFiniteInput)
                } else if inverse && !(-90.0..=90.0).contains(&b) {
                    Some(CoordinateError::LatitudeOutOfRange)
                } else {
                    input[count] = match (inverse, swap) {
                        (true, true) => [b, a],
                        (true, false) => [a, b],
                        (false, _) => [a + offset, b + offset],
                    };
                    count += 1;
                    None
                };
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
                } else if swap {
                    Ok([b, a])
                } else {
                    Ok([a, b])
                };
                results.push(result);
            }
        }
        Ok(results)
    }
}

impl Deref for CelestialWcs {
    type Target = Wcs;

    fn deref(&self) -> &Wcs {
        &self.wcs
    }
}

impl TryFrom<Wcs> for CelestialWcs {
    type Error = Error;

    /// # Errors
    ///
    /// Returns [`Error::UnsupportedHeader`] if the WCS does not have exactly
    /// two axes that form a projected celestial pair, or has a distortion or
    /// lookup table.
    fn try_from(wcs: Wcs) -> Result<Self, Error> {
        check_features(&wcs)?;
        match (wcs.longitude_axis(), wcs.latitude_axis(), wcs.axis_types()) {
            (Some(longitude_axis @ 0), Some(1), [2200, 2201])
            | (Some(longitude_axis @ 1), Some(0), [2201, 2200]) => Ok(Self {
                wcs,
                longitude_axis,
            }),
            _ => Err(Error::UnsupportedHeader(
                "expected a projected celestial pair",
            )),
        }
    }
}

fn read(cards: &[[u8; 80]]) -> Result<CelestialWcs, Error> {
    check_header(header::check_cards(cards)?)?;
    let params = WcsParams::from_fits_cards(cards)?;
    check_features(&params)?;
    params.set()?.try_into()
}

/// Refuse a WCS outside the scope of [`CelestialWcs`].
///
/// Call this also before the setup, which translates some conventions.
fn check_features(params: &WcsParams) -> Result<(), Error> {
    if params.naxis() != 2 {
        return Err(Error::UnsupportedHeader("expected two image axes"));
    }
    if params.table_count() > 0 {
        return Err(Error::UnsupportedHeader("tabular coordinates"));
    }
    if params.has_distortion() {
        return Err(Error::UnsupportedHeader("image distortions"));
    }
    for ctype in params.ctype() {
        match ctype.get(4..) {
            Some("-TAB") => return Err(Error::UnsupportedHeader("tabular coordinates")),
            Some("-TPV" | "-TPU" | "-TNX" | "-ZPX") => {
                return Err(Error::UnsupportedHeader("image distortions"));
            }
            _ if ctype.len() > 8 => return Err(Error::UnsupportedHeader("image distortions")),
            _ => (),
        }
    }
    Ok(())
}

/// Refuse headers that do not describe an undistorted two-dimensional image.
fn check_header(cards: &[[u8; 80]]) -> Result<(), Error> {
    for card in cards {
        let key = keyword(card);
        let axes = || plain_value(card).and_then(|number| number.parse::<u16>().ok());
        let wcsaxes_key = key
            .strip_prefix("WCSAXES")
            .and_then(|suffix| match suffix.as_bytes() {
                [] => Some(' '),
                [letter @ b'A'..=b'Z'] => Some(char::from(*letter)),
                _ => None,
            });
        if key == "NAXIS" || wcsaxes_key == Some(' ') {
            if axes() != Some(2) {
                return Err(Error::UnsupportedHeader("expected two image axes"));
            }
        } else if wcsaxes_key.is_some() && !axes().is_some_and(|axes| (1..=31).contains(&axes)) {
            // wcspih allocates all representations before we can select one.
            return Err(Error::UnsupportedHeader("unselected WCS axis count"));
        }
        match key {
            "XTENSION" => {
                if plain_value(card)
                    .and_then(|value| value.strip_prefix('\''))
                    .and_then(|value| value.strip_suffix('\''))
                    .map(str::trim_end)
                    != Some("IMAGE")
                {
                    return Err(Error::UnsupportedHeader("expected a FITS image header"));
                }
            }
            // Lookup distortions known under FITS Paper IV and common
            // conventions may require external HDUs. Reject their locators
            // even if wcspih would treat them as unrelated FITS cards.
            "AXISCORR" | "A_ORDER" | "B_ORDER" | "AP_ORDER" | "BP_ORDER" => {
                return Err(Error::UnsupportedHeader("image distortions"));
            }
            _ if [
                "CPDIS", "CQDIS", "DP", "DQ", "D2IMDIS", "D2IM", "DET2IM", "A_", "B_", "AP_", "BP_",
            ]
            .iter()
            .any(|prefix| starts_with_number(key, prefix)) =>
            {
                return Err(Error::UnsupportedHeader("image distortions"));
            }
            _ => (),
        }
    }
    Ok(())
}

#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

// Keep the native provider's WCSLIB link in the final library.
extern crate wcslib_src as _;

mod error;
#[allow(dead_code, reason = "shared helpers that the modules start to use")]
mod ffi;

pub mod celestial;
pub mod distortion;
pub mod fix;
pub mod header_parse;
pub mod header_write;
pub mod linear;
pub mod logarithmic;
pub mod ops;
pub mod params_ext;
pub mod projection;
pub mod spectral;
pub mod sphere;
pub mod tabular;
pub mod units;

use std::ffi::{c_char, c_int};
use std::ptr::{self, NonNull};

pub use error::{CoordinateError, Error, ErrorKind, LibraryError};

const SMALL_BATCH: usize = 16;
const MEDIUM_BATCH: usize = 128;
const CHUNK: usize = 1024;

/// Coordinates of the center of the first image pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelOrigin {
    /// The first pixel center is `[0.0, 0.0]`.
    ZeroBased,
    /// The first pixel center is `[1.0, 1.0]`.
    FitsOneBased,
}

/// A transformed pair, or the failure of that row.
pub type CoordinateResult = Result<[f64; 2], CoordinateError>;

/// An initialized two-dimensional celestial FITS WCS.
///
/// Create a separate handle on each thread. WCSLIB's process-wide settings
/// must remain unchanged while any host code is using the library.
pub struct Wcs {
    native: NonNull<native::Handle>,
    longitude_axis: usize,
    ctype: [String; 2],
    radesys: String,
}

impl Wcs {
    /// Parse the primary WCS from contiguous 80-byte ASCII FITS header cards.
    ///
    /// Supply the header portion alone, with no trailing NUL. Standard
    /// space padding after an END card is accepted.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TruncatedCard`] for an incomplete final card, or the
    /// header or setup error from [`Self::from_fits_cards`].
    pub fn from_header_bytes(bytes: &[u8]) -> Result<Self, Error> {
        Self::from_header_bytes_with_key(bytes, ' ')
    }

    /// Parse one WCS from contiguous 80-byte ASCII FITS header cards.
    ///
    /// The byte format is the same as in [`Self::from_header_bytes`]. Select
    /// the primary with `' '` or an alternate with an uppercase key `'A'`
    /// through `'Z'`. The requested solution must be present.
    ///
    /// # Errors
    ///
    /// Returns [`Error::TruncatedCard`] for an incomplete final card, or an
    /// error from [`Self::from_fits_cards_with_key`].
    pub fn from_header_bytes_with_key(bytes: &[u8], key: char) -> Result<Self, Error> {
        let (cards, rest) = bytes.as_chunks::<80>();
        if !rest.is_empty() {
            return Err(Error::TruncatedCard(rest.len()));
        }
        Self::from_fits_cards_with_key(cards, key)
    }

    /// Parse the primary WCS from fixed-width, space-padded FITS header cards.
    ///
    /// The primary representation uses unsuffixed keywords. See
    /// [`Self::from_fits_cards_with_key`] for the header constraints.
    ///
    /// # Errors
    ///
    /// Returns an error for malformed cards, an absent or unsupported primary
    /// WCS, or a failure to allocate, parse or initialize the native handle.
    pub fn from_fits_cards(cards: &[[u8; 80]]) -> Result<Self, Error> {
        Self::from_fits_cards_with_key(cards, ' ')
    }

    /// Parse one WCS from fixed-width, space-padded, 80-byte ASCII FITS cards.
    ///
    /// Select the primary with `' '` or an alternate using an uppercase key
    /// `'A'` through `'Z'`. For example, key `'A'` selects `CTYPE1A` and the
    /// other WCS keywords with that suffix. The requested solution must be
    /// present.
    ///
    /// WCSLIB parses the whole header silently and strictly. A rejected WCS
    /// card fails construction even if it belongs to a different solution.
    /// The selected solution must be a two-axis celestial projection without
    /// distortions or `-TAB` lookup tables, for a two-dimensional image.
    /// The selected `WCSAXES` count must be 2 when present. Other solutions
    /// can declare 1 to 32 axes. Distortion locator cards are rejected across
    /// the whole header.
    /// Logical cards may omit `NAXIS` if WCSLIB can infer two axes from the WCS
    /// keywords. Accepts cards with no `END` or a valid `END` followed by spaces.
    ///
    /// # Errors
    ///
    /// Returns an error for an invalid key, malformed cards, an absent or
    /// unsupported solution, or a native allocation, parse or setup failure.
    pub fn from_fits_cards_with_key(cards: &[[u8; 80]], key: char) -> Result<Self, Error> {
        if !matches!(key, ' ' | 'A'..='Z') {
            return Err(Error::InvalidWcsKey(key));
        }
        let cards = validate_header(cards, key)?;
        ffi::init();
        let count = cards.len() as c_int;
        // wcspih accepts a writable pointer. Keep the caller's cards immutable.
        let mut cards = cards.to_vec();
        let mut handle = ptr::null_mut();
        let mut metadata = native::Metadata {
            ctype: [[0; 72]; 2],
            radesys: [0; 72],
            longitude_axis: 0,
        };
        let mut detail = 0;
        // SAFETY: count fits in c_int and describes the contiguous writable
        // cards. The validated ASCII key fits in c_char and all output
        // pointers refer to correctly sized local values.
        let status = unsafe {
            native::wcsr_open(
                cards.as_mut_ptr().cast::<c_char>(),
                count,
                key as c_char,
                &mut handle,
                &mut metadata,
                &mut detail,
            )
        };
        match status {
            0 => (),
            1 => return Err(Error::Allocation),
            2 => return Err(library_error("wcspih", true, detail)),
            3 => return Err(Error::RejectedWcsCards(detail as u32)),
            4 if key == ' ' => return Err(Error::NoPrimaryWcs),
            4 => return Err(Error::NoAlternateWcs(key)),
            5 => return Err(Error::UnsupportedHeader("expected two image axes")),
            6 => return Err(Error::UnsupportedHeader("image distortions")),
            7 => return Err(Error::UnsupportedHeader("tabular coordinates")),
            8 => return Err(library_error("wcsset", false, detail)),
            9 => {
                return Err(Error::UnsupportedHeader(
                    "expected a projected celestial pair",
                ));
            }
            10 => return Err(Error::InvalidMetadata),
            _ => unreachable!("unknown shim status {status}"),
        }
        Ok(Self {
            native: NonNull::new(handle).expect("successful shim call returns a handle"),
            longitude_axis: metadata.longitude_axis as usize,
            ctype: metadata.ctype.map(metadata_string),
            radesys: metadata_string(metadata.radesys),
        })
    }

    /// WCSLIB's CTYPEs in longitude, latitude order.
    pub fn ctype(&self) -> [&str; 2] {
        [&self.ctype[0], &self.ctype[1]]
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
        (!self.radesys.is_empty()).then_some(self.radesys.as_str())
    }

    /// Transform `[axis_1, axis_2]` pixels to `[longitude_deg, latitude_deg]`.
    ///
    /// World coordinates use the frame in the header. Each row has an
    /// independent result, in input order. Image dimensions do not clip the
    /// coordinates. The projection's domain still applies.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] if WCSLIB fails the whole batch. Invalid
    /// input or output coordinates are reported in the corresponding
    /// [`CoordinateResult`].
    pub fn pixel_to_world(
        &mut self,
        pixels: &[[f64; 2]],
        origin: PixelOrigin,
    ) -> Result<Vec<CoordinateResult>, Error> {
        self.transform(pixels, origin, false)
    }

    /// Transform `[longitude_deg, latitude_deg]` to `[axis_1, axis_2]` pixels.
    ///
    /// Supply angles in the frame in the header. Each row has an independent
    /// result, in input order.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] if WCSLIB fails the whole batch. Invalid
    /// sky coordinates or transformed pixels are reported in the corresponding
    /// [`CoordinateResult`].
    pub fn world_to_pixel(
        &mut self,
        world: &[[f64; 2]],
        origin: PixelOrigin,
    ) -> Result<Vec<CoordinateResult>, Error> {
        self.transform(world, origin, true)
    }

    fn transform(
        &mut self,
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
        &mut self,
        coords: &[[f64; 2]],
        origin: PixelOrigin,
        inverse: bool,
    ) -> Result<Vec<CoordinateResult>, Error> {
        let offset = match origin {
            PixelOrigin::ZeroBased => 1.0,
            PixelOrigin::FitsOneBased => 0.0,
        };
        let swap = self.longitude_axis == 1;
        let mut results = Vec::with_capacity(coords.len());
        let mut input = [[0.0; 2]; CAPACITY];
        let mut output = [[0.0_f64; 2]; CAPACITY];
        let mut image = [[0.0_f64; 2]; CAPACITY];
        let mut phi = [0.0; CAPACITY];
        let mut theta = [0.0; CAPACITY];
        let mut row_status = [0; CAPACITY];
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
                // SAFETY: native is owned by self and this call has exclusive
                // access. The six disjoint contiguous arrays have at least
                // count rows, with stride 2 for input, output and image.
                let status = unsafe {
                    native::wcsr_transform(
                        self.native.as_ptr(),
                        c_int::from(inverse),
                        count as c_int,
                        input.as_ptr().cast(),
                        output.as_mut_ptr().cast(),
                        image.as_mut_ptr().cast(),
                        phi.as_mut_ptr(),
                        theta.as_mut_ptr(),
                        row_status.as_mut_ptr(),
                    )
                };
                if status != 0 {
                    let operation = if inverse { "wcss2p" } else { "wcsp2s" };
                    return Err(library_error(operation, false, status));
                }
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
                        fits_axis_mask: status as u32,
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

impl Drop for Wcs {
    fn drop(&mut self) {
        // SAFETY: this is the only owner of the handle returned by wcsr_open.
        unsafe { native::wcsr_free(self.native.as_ptr()) }
    }
}

fn validate_header(cards: &[[u8; 80]], selected_key: char) -> Result<&[[u8; 80]], Error> {
    if cards.is_empty() {
        return Err(Error::EmptyHeader);
    }
    if cards.len() > (c_int::MAX as usize) / 80 {
        return Err(Error::HeaderTooLarge);
    }
    for (index, card) in cards.iter().enumerate() {
        if card.iter().any(|byte| !(b' '..=b'~').contains(byte)) {
            return Err(Error::InvalidCard(index));
        }
        let card = str::from_utf8(card).expect("checked printable ASCII above");
        let key = card[..8].trim_end();
        if is_end_keyword(key) {
            if !card.starts_with("END") || card.as_bytes()[3..].iter().any(|&b| b != b' ') {
                return Err(Error::InvalidCard(index));
            }
            if let Some(first) = cards[index + 1..]
                .iter()
                .position(|card| card.iter().any(|&b| b != b' '))
            {
                return Err(Error::InvalidCard(index + 1 + first));
            }
            return Ok(&cards[..=index]);
        }
        let value = card[8..]
            .strip_prefix("= ")
            .and_then(|field| field.split('/').next());
        let wcsaxes_key = key
            .strip_prefix("WCSAXES")
            .and_then(|suffix| match suffix.as_bytes() {
                [] => Some(' '),
                [letter @ b'A'..=b'Z'] => Some(char::from(*letter)),
                _ => None,
            });
        if key == "NAXIS" || wcsaxes_key == Some(selected_key) {
            if value.and_then(|number| number.trim().parse::<u16>().ok()) != Some(2) {
                return Err(Error::UnsupportedHeader("expected two image axes"));
            }
        } else if wcsaxes_key.is_some()
            && !value
                .and_then(|number| number.trim().parse::<u16>().ok())
                .is_some_and(|axes| (1..=32).contains(&axes))
        {
            // wcspih allocates all representations before we can select one.
            return Err(Error::UnsupportedHeader("unselected WCS axis count"));
        }
        match key {
            "XTENSION" => {
                if value
                    .and_then(|v| v.trim().strip_prefix('\''))
                    .and_then(|v| v.strip_suffix('\''))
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
            .any(|prefix| {
                key.strip_prefix(prefix)
                    .is_some_and(|suffix| suffix.starts_with(|c: char| c.is_ascii_digit()))
            }) =>
            {
                return Err(Error::UnsupportedHeader("image distortions"));
            }
            _ => (),
        }
    }
    Ok(cards)
}

fn is_end_keyword(key: &str) -> bool {
    let Some(suffix) = key.trim_start().strip_prefix("END") else {
        return false;
    };
    // Keep distinct keywords such as ENDTIME. Let the caller reject an END
    // with invalid placement or content, including an adjacent '='.
    !matches!(
        suffix.as_bytes().first().copied(),
        Some(b'A'..=b'Z' | b'0'..=b'9' | b'_' | b'-')
    )
}

fn metadata_string(field: [u8; 72]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    // FITS card validation establishes ASCII before parsing.
    String::from_utf8_lossy(&field[..end]).trim_end().to_owned()
}

fn library_error(function: &'static str, header_status: bool, status: c_int) -> Error {
    // SAFETY: the shim returns a static, NUL-terminated string.
    let text =
        unsafe { ffi::status_text(native::wcsr_message(c_int::from(header_status), status)) };
    let kind = if header_status {
        ErrorKind::from_wcshdr_status(status)
    } else {
        ErrorKind::from_wcs_status(status)
    };
    ffi::ShimError::new()
        .into_library_error(function, kind, status, &text)
        .into()
}

mod native {
    use std::ffi::{c_char, c_double, c_int};

    #[repr(C)]
    pub(super) struct Handle {
        _opaque: [u8; 0],
    }

    #[repr(C)]
    pub(super) struct Metadata {
        pub ctype: [[u8; 72]; 2],
        pub radesys: [u8; 72],
        pub longitude_axis: c_int,
    }

    unsafe extern "C" {
        pub fn wcsr_open(
            header: *mut c_char,
            count: c_int,
            key: c_char,
            output: *mut *mut Handle,
            metadata: *mut Metadata,
            detail: *mut c_int,
        ) -> c_int;

        pub fn wcsr_free(handle: *mut Handle);

        pub fn wcsr_message(header_status: c_int, status: c_int) -> *const c_char;

        pub fn wcsr_transform(
            handle: *mut Handle,
            inverse: c_int,
            count: c_int,
            input: *const c_double,
            output: *mut c_double,
            image: *mut c_double,
            phi: *mut c_double,
            theta: *mut c_double,
            row_status: *mut c_int,
        ) -> c_int;
    }
}

//! Writing a WCS as FITS header cards. Wraps `wcshdo`.

use std::ptr;

use crate::distortion::{DistortionKind, DistortionParams, Stage};
use crate::error::Error;
use crate::ffi::{ShimError, WCS};
use crate::flags::flags;
#[cfg(doc)]
use crate::params::WcsParams;
use crate::wcs::Wcs;

flags! {
    /// Which extensions of the FITS WCS standard to use for keywords. The
    /// `ctrl` argument of `wcshdo`.
    ///
    /// They concern only the headers of binary tables. Combine flags with `|`.
    pub struct WriteFlags;
    => wcsr_header_write_flags;

    /// Write `DOBSn`, the `DATE-OBS` of a column, instead of `DATE-OBS` for
    /// the whole table. Safe.
    #[doc(alias = "WCSHDO_DOBSn")]
    COLUMN_DATE_OBS = 0,
    /// For pixel lists, write `TPCn_ka` instead of `TPn_ka` if it fits. Safe.
    #[doc(alias = "WCSHDO_TPCn_ka")]
    LONG_MATRIX = 1,
    /// Write `iPVn_ma` and `TPVn_ma` instead of `iVn_ma` and `TVn_ma`, and the
    /// same for `PS`, if it fits. Safe.
    #[doc(alias = "WCSHDO_PVn_ma")]
    LONG_PARAMETERS = 2,
    /// Write `jCRPXna` and `TCRPXna` instead of `jCRPna` and `TCRPna` if it
    /// fits, and the same for `CDELT`, `CUNIT`, `CTYPE` and `CRVAL`. Safe.
    #[doc(alias = "WCSHDO_CRPXna")]
    LONG_KEYWORDS = 3,
    /// Write `iCNAMna` and `TCNAMna` instead of `iCNAna` and `TCNAna` if it
    /// fits, and the same for `CRDER`, `CSYER`, `CZPHS` and `CPERI`. Other
    /// software may not read them.
    #[doc(alias = "WCSHDO_CNAMna")]
    LONG_AXIS_NAMES = 4,
    /// For pixel lists, write `WCSNna` instead of `TWCSna`. Other software may
    /// not read it.
    #[doc(alias = "WCSHDO_WCSNna")]
    PIXEL_LIST_NAME = 5,
    ;
    /// Use standard keywords only.
    #[doc(alias = "WCSHDO_none")]
    NONE = 0,
    /// Use the extensions that WCSLIB recommends as safe.
    #[doc(alias = "WCSHDO_safe")]
    SAFE = 0b1111,
    /// Use all extensions.
    #[doc(alias = "WCSHDO_all")]
    ALL = 0b11_1111,
}

/// How to write a header.
///
/// By default, numbers have 17 significant digits, so that they are read back
/// unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WriteOptions {
    flags: WriteFlags,
    digits: Option<u8>,
    exponent: bool,
}

impl WriteOptions {
    /// Use standard keywords and numbers with 17 significant digits.
    #[must_use]
    pub fn new() -> Self {
        Self {
            flags: WriteFlags::NONE,
            digits: Some(17),
            exponent: false,
        }
    }

    /// Set the extensions of the standard to use. The default is
    /// [`WriteFlags::NONE`].
    #[must_use]
    pub fn flags(mut self, flags: WriteFlags) -> Self {
        self.flags = flags;
        self
    }

    /// Write numbers with 12 to 17 significant digits.
    ///
    /// Fewer than 17 digits can change a number slightly, but leave more room
    /// for comments. Other numbers of digits are an error of
    /// [`Wcs::to_header_with`].
    #[doc(alias = "WCSHDO_P12")]
    #[doc(alias = "WCSHDO_P13")]
    #[doc(alias = "WCSHDO_P14")]
    #[doc(alias = "WCSHDO_P15")]
    #[doc(alias = "WCSHDO_P16")]
    #[doc(alias = "WCSHDO_P17")]
    #[must_use]
    pub fn significant_digits(mut self, digits: u8) -> Self {
        self.digits = Some(digits);
        self
    }

    /// Write numbers as short as possible, with aligned decimal points.
    ///
    /// This is WCSLIB's default. It keeps at most 15 significant digits of the
    /// largest value of a group such as the `PCi_ja`, fewer of the smaller
    /// ones, and 12 digits of most other numbers.
    #[must_use]
    pub fn readable(mut self) -> Self {
        self.digits = None;
        self
    }

    /// Write all numbers with an exponent. Has no effect after
    /// [`Self::readable`].
    #[doc(alias = "WCSHDO_EFMT")]
    #[must_use]
    pub fn exponent(mut self) -> Self {
        self.exponent = true;
        self
    }
}

impl Default for WriteOptions {
    fn default() -> Self {
        Self::new()
    }
}

impl Wcs {
    /// Write the WCS as FITS header cards. Wraps `wcshdo`.
    ///
    /// Uses standard keywords and numbers with 17 significant digits. Parsing
    /// the cards gives a WCS that transforms coordinates identically. See
    /// [`Self::to_header_with`] for other forms. The cards describe an
    /// image, an image array in a table column or a pixel list, as the header
    /// did that the WCS was read from. To change that, set the column numbers
    /// with [`WcsParams::set_image_array_column`] or
    /// [`WcsParams::set_pixel_list_columns`].
    ///
    /// For an image array or pixel list, WCSLIB can write a distortion as
    /// native TPV column parameters. It reads SIP and distortion records
    /// such as TPD only from image headers. Requesting those forms for
    /// a table returns an error.
    ///
    /// The cards contain only WCS keywords and a comment, without `NAXIS` and
    /// `END`. They differ from the original ones:
    ///
    /// - Values are the normalized ones of [`Wcs`]. Celestial axes use degrees
    ///   and spectral axes use SI, except for `-TAB`. Table values and other
    ///   axes keep their units.
    /// - Old and non-standard keywords become standard ones: `CDi_ja` and
    ///   `CROTAi` become `PCi_ja`, which are left out where they are those of
    ///   the unit matrix.
    /// - Defaults such as `LONPOLEa` are written.
    /// - Of the reference time, only `MJDREF` or its two parts are written,
    ///   not `JDREF`. `OBSGEO-L`, `-B` and `-H` are left out if the Cartesian
    ///   position is known. `OBSGEO-X`, `-Y` and `-Z` are written only if all
    ///   three are given.
    /// - Distortions other than SIP and TPV are written in the form of a
    ///   general polynomial (`TPD`).
    /// - Lookup tables of `-TAB` axes are not part of the header.
    ///
    /// For mixed distortions, such as TPV on one axis and TPD on another,
    /// writing returns [`Error::InvalidArgument`] if it would omit a distortion.
    /// For an image, call [`Self::write_distortion_as_tpd`] first to request
    /// TPD records for both axes.
    ///
    /// ```
    /// use wcslib::header::WriteOptions;
    /// use wcslib::{Wcs, WcsParams};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let mut params = WcsParams::new(2)?;
    /// params.set_ctype(&["RA---TAN", "DEC--TAN"])?;
    /// params.set_crpix(&[128.5, 128.5])?;
    /// params.set_crval(&[83.633, 22.014])?;
    /// params.set_cdelt(&[-0.02, 0.02])?;
    /// let wcs = params.into_wcs()?;
    ///
    /// let cards = wcs.to_header()?;
    /// let copy = Wcs::from_header_cards(&cards)?;
    /// assert_eq!(copy.crval(), wcs.crval());
    ///
    /// let text = wcs.to_header_string_with(&WriteOptions::new().readable())?;
    /// assert!(text.contains("CRVAL1  =               83.633 / [deg] Coordinate value"));
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for text that does not fit on a card
    /// because it contains quotes, for infinite or NaN values, for a pixel list
    /// with missing column numbers or for a table that would lose a distortion.
    /// Returns [`Error::Library`] for a failure in WCSLIB.
    #[doc(alias = "wcshdo")]
    pub fn to_header(&self) -> Result<Vec<[u8; 80]>, Error> {
        self.to_header_with(&WriteOptions::new())
    }

    /// As [`Self::to_header`], in the form that `options` ask for.
    ///
    /// # Errors
    ///
    /// As for [`Self::to_header`], and [`Error::InvalidArgument`] for an
    /// unsupported number of digits.
    #[doc(alias = "wcshdo")]
    pub fn to_header_with(&self, options: &WriteOptions) -> Result<Vec<[u8; 80]>, Error> {
        self.write_header(options, |bytes| bytes.as_chunks::<80>().0.to_vec())
    }

    /// Write the WCS as one string of 80 characters per card, without line
    /// breaks. See [`Self::to_header`].
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Self::to_header`].
    #[doc(alias = "wcshdo")]
    pub fn to_header_string(&self) -> Result<String, Error> {
        self.to_header_string_with(&WriteOptions::new())
    }

    /// As [`Self::to_header_string`], in the form that `options` ask for.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Self::to_header_with`].
    #[doc(alias = "wcshdo")]
    pub fn to_header_string_with(&self, options: &WriteOptions) -> Result<String, Error> {
        self.write_header(options, |bytes| String::from_utf8_lossy(bytes).into_owned())
    }

    /// Only SIP before the matrix and TPV after it have native forms.
    /// Every other distorted axis needs its own record, even in a mixed pair.
    fn omits_distortion_axis(&self, cards: &[[u8; 80]]) -> bool {
        let alternate = char::from(self.alternate());
        let missing = |params: DistortionParams| {
            let (prefix, native) = match params.stage {
                Stage::Prior => ("CPDIS", DistortionKind::Sip),
                Stage::Sequent => ("CQDIS", DistortionKind::Tpv),
            };
            params.axes.iter().enumerate().any(|(i, axis)| {
                if axis.as_ref().is_none_or(|axis| axis.kind == native) {
                    return false;
                }
                let keyword = format!("{prefix}{}{alternate}", i + 1);
                !cards
                    .iter()
                    .any(|card| card.starts_with(keyword.as_bytes()))
            })
        };
        self.prior_distortion().is_some_and(missing)
            || self.sequent_distortion().is_some_and(missing)
    }

    fn write_header<T>(
        &self,
        options: &WriteOptions,
        convert: impl FnOnce(&[u8]) -> T,
    ) -> Result<T, Error> {
        let format =
            options.digits.map_or(Ok(0), |digits| {
                match native::wcsr_header_write_format(digits.into(), options.exponent.into()) {
                    0 => Err(Error::invalid(
                        "significant_digits",
                        "needs to be between 12 and 17",
                    )),
                    format => Ok(format),
                }
            })?;
        let columns = self.pixel_list_columns();
        let image_array = self.image_array_column().is_some();
        let pixel_list = columns.iter().any(Option::is_some);
        if !image_array && pixel_list && columns.iter().any(Option::is_none) {
            return Err(Error::invalid(
                "pixel_list_columns",
                "are given for some axes only",
            ));
        }

        let mut count = 0;
        let mut cards = ptr::null_mut();
        let mut error = ShimError::new();
        // SAFETY: self is set up, so that WCSLIB only reads the values. The
        // other pointers refer to local values.
        let status = unsafe {
            native::wcsr_header_write(
                self.as_call_ptr(),
                options.flags.native() | format,
                &mut count,
                &mut cards,
                &mut error,
            )
        };
        let result = match (status, usize::try_from(count)) {
            (0, Ok(count)) if !cards.is_null() => {
                // SAFETY: WCSLIB allocated count cards.
                let bytes = unsafe { std::slice::from_raw_parts(cards.cast::<u8>(), count * 80) };
                let records = bytes.as_chunks::<80>().0;
                if (image_array || pixel_list) && records.iter().any(has_image_distortion) {
                    Err(Error::invalid(
                        "distortion",
                        "needs image keywords that cannot be read back from a table",
                    ))
                } else if records.iter().any(has_non_finite_value) {
                    Err(Error::invalid(
                        "keywords",
                        "have an infinite or NaN value, which a FITS header cannot express",
                    ))
                } else if self.has_distortion()
                    && self.omits_distortion_axis(bytes.as_chunks::<80>().0)
                {
                    Err(Error::invalid(
                        "distortion",
                        "would lose an axis when written. For images, try write_distortion_as_tpd",
                    ))
                } else {
                    Ok(convert(bytes))
                }
            }
            (0, _) => Err(Error::Allocation),
            (native::LONG_TEXT, _) => Err(Error::invalid(
                "keywords",
                "have a text with quotes that is too long for a card",
            )),
            _ => Err(WCS.error("wcshdo", status, &error).into()),
        };
        // SAFETY: cards is null or was allocated by WCSLIB.
        unsafe { native::wcsr_header_free(cards) };
        result
    }
}

/// Check what `wcshdo` actually wrote. Even TPV can be written as TPD.
/// The table parser reads column parameters but ignores these image keywords.
fn has_image_distortion(card: &[u8; 80]) -> bool {
    matches!(&card[..8], b"A_ORDER " | b"B_ORDER ")
        || card.starts_with(b"CPDIS")
        || card.starts_with(b"CQDIS")
}

/// Whether a card has infinity or NaN as its number, also in a record such as
/// `DP1 = 'TERM.1.COEFF: INF'`.
///
/// This covers every number that WCSLIB writes, including those of distortions.
fn has_non_finite_value(card: &[u8; 80]) -> bool {
    let Some(value) = str::from_utf8(&card[8..])
        .ok()
        .and_then(|field| field.strip_prefix("= "))
    else {
        return false;
    };
    let value = value.trim_start();
    let number = match value.strip_prefix('\'') {
        None => value,
        Some(record) if card.starts_with(b"DP") || card.starts_with(b"DQ") => {
            record.split_once(": ").map_or("", |(_, number)| number)
        }
        Some(_) => return false,
    };
    let number = number
        .trim_start()
        .trim_start_matches(['+', '-'])
        .to_ascii_uppercase();
    number.starts_with("INF") || number.starts_with("NAN")
}

mod native {
    use std::ffi::{c_char, c_int, c_void};

    use crate::ffi::ShimError;

    /// Status of the shim for text that does not fit on a card.
    pub const LONG_TEXT: c_int = -2;

    unsafe extern "C" {
        pub safe fn wcsr_header_write_format(digits: c_int, exponent: c_int) -> c_int;
        pub fn wcsr_header_write(
            wcs: *mut c_void,
            ctrl: c_int,
            count: *mut c_int,
            cards: *mut *mut c_char,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_header_free(cards: *mut c_char);
    }
}

#[cfg(test)]
mod tests {
    use crate::error::ErrorKind;
    use crate::{Error, Wcs, WcsParams};

    #[test]
    fn failure_of_wcshdo_is_an_error() {
        // WCSLIB sets up this invalid WCS again, which no public function allows.
        let mut params = WcsParams::new(2).unwrap();
        params.set_ctype(&["RA---TAN", "DEC--SIN"]).unwrap();
        let error = Wcs::from_set_params(params).to_header();
        assert!(matches!(
            error,
            Err(Error::Library(error))
                if error.function == "wcshdo" && error.kind == ErrorKind::InconsistentAxisTypes
        ));
    }

    #[test]
    fn finds_numbers_that_are_not_finite() {
        let card =
            |text: &str| -> [u8; 80] { format!("{text:80}").into_bytes().try_into().unwrap() };
        for (text, expected) in [
            ("CRPIX1  =                INF.0 / comment", true),
            ("CRPIX1  =                -NAN.0", true),
            ("DQ1     = 'TPD.FWD.1:                  INF'", true),
            ("CRPIX1  =                  1.0 / INF", false),
            ("WCSNAME = 'INF'", false),
            ("WCSNAME = 'Limit: INF'", false),
            ("COMMENT INF", false),
        ] {
            assert_eq!(super::has_non_finite_value(&card(text)), expected, "{text}");
        }
    }
}

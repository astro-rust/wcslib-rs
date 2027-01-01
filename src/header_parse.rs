//! All coordinate representations of a FITS header. Wraps the parsers of `wcshdr.h`.
//!
//! A header can describe the same pixels in up to 27 ways: the primary
//! representation and alternates with the letters `A` to `Z`. [`WcsHeader`]
//! parses the header once and hands out the representations. It also reports
//! the cards that WCSLIB rejected, and why, and the cards that have nothing to
//! do with coordinates.
//!
//! ```
//! use wcslib_rust::header_parse::{ParseFlags, ParseOptions, WcsHeader};
//! use wcslib_rust::PixelOrigin;
//!
//! # fn main() -> Result<(), wcslib_rust::Error> {
//! let text = [
//!     "NAXIS   =                    1",
//!     "CTYPE1  = 'FREQ    '",
//!     "CUNIT1  = 'Hz      '",
//!     "CRVAL1  =       1420405752.0",
//!     "CDELT1  =             1000.0",
//!     "CTYPE1V = 'VRAD    '",
//!     "CUNIT1V = 'm/s     '",
//!     "CDELT1V =           -211.061",
//!     "CRPIX01 =                1.0",
//! ];
//! let bytes: String = text.iter().map(|card| format!("{card:80}")).collect();
//!
//! let header = WcsHeader::parse_bytes(bytes.as_bytes(), &ParseOptions::default())?;
//! let keys: Vec<char> = header.alternates().map(char::from).collect();
//! assert_eq!(keys, [' ', 'V']);
//!
//! let velocity = header.wcs('V')?;
//! let world = velocity.pixel_to_world(&[2.0], PixelOrigin::FitsOneBased)?;
//! assert_eq!(world.coords, [-422.122]);
//!
//! // The standard does not allow leading zeros in keywords.
//! let rejected = &header.rejected()[0];
//! assert!(rejected.card.starts_with("CRPIX01"));
//! assert!(rejected.reason.contains("leading zero"));
//! # Ok(())
//! # }
//! ```
//!
//! # Headers that depart from the standard
//!
//! There are three levels, and [`ParseFlags`] for choices in between. Accepted
//! cards are used, ignored ones have no effect, and rejected ones have no
//! effect but are reported by [`WcsHeader::rejected`].
//!
//! | Cards | [`strict`](ParseOptions::strict) | [`standard`](ParseOptions::standard) | [`relaxed`](ParseOptions::relaxed) |
//! | --- | --- | --- | --- |
//! | `CROTAn`, `EPOCH`, `VELREF`, `RESTFREQ` (deprecated) | rejected | accepted | accepted |
//! | `CROTAna`, `EPOCHa`, `VELREFa` with a letter | rejected | ignored | accepted |
//! | `RADECSYS`, `PROJPn`, `PC00i00j`, `CD00i00j`, `PC0i_0j`, `MJD-REF` | rejected | ignored | accepted |
//! | `CRPIX01`, `LONPOLE2` and others that only resemble a WCS keyword | rejected | ignored | ignored |
//! | Standard keyword with an invalid value | rejected | rejected | rejected |
//! | `CDi_j` together with `PCi_j` (not allowed by the standard) | accepted | accepted | accepted |
//!
//! With [`ParseOptions::report_ignored`], the cards marked as ignored are
//! rejected instead. The short forms [`Wcs::from_fits_cards`] and
//! [`Wcs::from_header_bytes`] use the standard level in this way, and return
//! an error if any card is rejected. For a header with both `CDi_j` and
//! `PCi_j`, see [`MatrixForm`](crate::MatrixForm).

mod records;

use std::convert::Infallible;
use std::ffi::c_int;
use std::fmt;

use crate::error::Error;
use crate::header::{self, ParsedHeader};
use crate::params::WcsParams;
use crate::wcs::Wcs;

pub use records::{FitsRecord, FitsValue, RecordDefect, fits_records};

/// The key of a coordinate representation: primary, or an alternate `A` to `Z`.
///
/// In a FITS header the letter follows the keyword, as in `CRVAL1A`. Functions
/// that take a key accept a `char` as well, with a space for the primary.
///
/// ```
/// use wcslib_rust::header_parse::Alternate;
///
/// assert_eq!(Alternate::try_from(' '), Ok(Alternate::PRIMARY));
/// assert_eq!(char::from(Alternate::try_from('B')?), 'B');
/// assert!(Alternate::try_from('b').is_err());
/// # Ok::<(), wcslib_rust::Error>(())
/// ```
#[doc(alias = "alt")]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Alternate(u8);

impl Alternate {
    /// The primary representation, whose keywords have no letter.
    pub const PRIMARY: Self = Self(b' ');
}

impl Default for Alternate {
    fn default() -> Self {
        Self::PRIMARY
    }
}

impl TryFrom<char> for Alternate {
    type Error = Error;

    /// # Errors
    ///
    /// Returns [`Error::InvalidWcsKey`] unless `key` is a space or an
    /// uppercase ASCII letter.
    fn try_from(key: char) -> Result<Self, Error> {
        match key {
            ' ' | 'A'..='Z' => Ok(Self(key as u8)),
            _ => Err(Error::InvalidWcsKey(key)),
        }
    }
}

impl From<Alternate> for char {
    fn from(alternate: Alternate) -> Self {
        Self::from(alternate.0)
    }
}

impl fmt::Debug for Alternate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Alternate({:?})", char::from(*self))
    }
}

/// Writes the letter, and nothing for the primary representation.
impl fmt::Display for Alternate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::PRIMARY => Ok(()),
            _ => write!(f, "{}", char::from(*self)),
        }
    }
}

/// For arguments of type `impl TryInto<Alternate>`.
impl From<Infallible> for Error {
    fn from(error: Infallible) -> Self {
        match error {}
    }
}

/// Define a set of flags. Constants are numbered in the order of the matching
/// array in `shim/header.c`, combined ones follow in a separate block.
macro_rules! flags {
    (
        $(#[$meta:meta])*
        pub struct $name:ident;
        $native:ident;
        $($(#[$doc:meta])* $flag:ident = $bit:literal,)*
        ;
        $($(#[$set_doc:meta])* $set:ident = $value:expr,)*
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash)]
        pub struct $name(u32);

        impl $name {
            $($(#[$doc])* pub const $flag: Self = Self(1 << $bit);)*
            $($(#[$set_doc])* pub const $set: Self = Self($value);)*

            /// Whether all flags of `other` are set.
            pub const fn contains(self, other: Self) -> bool {
                self.0 & other.0 == other.0
            }

            /// These flags without those of `other`.
            #[must_use]
            pub const fn without(self, other: Self) -> Self {
                Self(self.0 & !other.0)
            }

            /// The bits of the linked WCSLIB.
            pub(crate) fn native(self) -> std::ffi::c_int {
                unsafe extern "C" {
                    fn $native(bits: std::ffi::c_uint) -> std::ffi::c_int;
                }
                // SAFETY: the shim accepts any integer.
                unsafe { $native(self.0) }
            }
        }

        impl std::ops::BitOr for $name {
            type Output = Self;

            fn bitor(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }
        }

        impl std::ops::BitOrAssign for $name {
            fn bitor_assign(&mut self, other: Self) {
                self.0 |= other.0;
            }
        }

        /// Lists the names of the flags.
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($name), "("))?;
                let mut separator = "";
                $(if self.contains(Self::$flag) {
                    write!(f, "{separator}{}", stringify!($flag))?;
                    separator = " | ";
                })*
                let _ = separator;
                f.write_str(")")
            }
        }
    };
}
pub(crate) use flags;

flags! {
    /// How far a header may depart from the FITS WCS standard. The `relax`
    /// argument of `wcspih` and `wcsbth`.
    ///
    /// Combine flags with `|`. The [module documentation](self) compares the
    /// common combinations. `REJECT` and `STRICT` can be combined with the
    /// extensions to accept: `ParseFlags::ALL | ParseFlags::REJECT` accepts
    /// what WCSLIB knows and reports the rest. Distortions are read with any
    /// flags.
    #[doc(alias = "relax")]
    pub struct ParseFlags;
    wcsr_header_parse_flags;

    /// Accept `CROTAia`, `iCROTna` and `TCROTna`, the AIPS rotation in an
    /// alternate representation.
    #[doc(alias = "WCSHDR_CROTAia")]
    ALTERNATE_CROTA = 0,
    /// Accept `VELREFa`, the AIPS velocity reference in an alternate
    /// representation.
    #[doc(alias = "WCSHDR_VELREFa")]
    ALTERNATE_VELREF = 1,
    /// Accept `CD00i00j`, an early form of `CDi_j`.
    #[doc(alias = "WCSHDR_CD00i00j")]
    PADDED_CD = 2,
    /// Accept `PC00i00j`, an early form of `PCi_j`.
    #[doc(alias = "WCSHDR_PC00i00j")]
    PADDED_PC = 3,
    /// Accept `PROJPn`, an early form of `PVi_m` for the latitude axis.
    #[doc(alias = "WCSHDR_PROJPn")]
    PROJP = 4,
    /// Accept leading zeros in `CDi_ja`, as in `CD01_01`.
    #[doc(alias = "WCSHDR_CD0i_0ja")]
    LEADING_ZERO_CD = 5,
    /// Accept leading zeros in `PCi_ja`, as in `PC01_01`.
    #[doc(alias = "WCSHDR_PC0i_0ja")]
    LEADING_ZERO_PC = 6,
    /// Accept leading zeros in `PVi_ma`, as in `PV02_01`.
    #[doc(alias = "WCSHDR_PV0i_0ma")]
    LEADING_ZERO_PV = 7,
    /// Accept leading zeros in `PSi_ma`, as in `PS01_00`.
    #[doc(alias = "WCSHDR_PS0i_0ma")]
    LEADING_ZERO_PS = 8,
    /// In tables, accept `DOBSn`, the `DATE-OBS` of a column.
    #[doc(alias = "WCSHDR_DOBSn")]
    COLUMN_DATE_OBS = 9,
    /// In tables, accept `OBSGLn`, `OBSGBn` and `OBSGHn`, the `OBSGEO-L`,
    /// `-B` and `-H` of a column.
    #[doc(alias = "WCSHDR_OBSGLBHn")]
    COLUMN_OBSGEO = 10,
    /// Accept `RADECSYS`, an early form of `RADESYSa`.
    #[doc(alias = "WCSHDR_RADECSYS")]
    RADECSYS = 11,
    /// Accept `EPOCHa`, the old form of `EQUINOXa`, in an alternate
    /// representation.
    #[doc(alias = "WCSHDR_EPOCHa")]
    ALTERNATE_EPOCH = 12,
    /// Accept `VSOURCEa` and `VSOUna`, early forms of `ZSOURCEa` and `ZSOUna`.
    #[doc(alias = "WCSHDR_VSOURCE")]
    VSOURCE = 13,
    /// Accept `DATE-REF`, `MJD-REF`, `JD-REF` and the like for `DATEREF`,
    /// `MJDREF` and `JDREF`.
    #[doc(alias = "WCSHDR_DATEREF")]
    DATE_REF = 14,
    /// In tables, accept the long forms of alternate keywords, such as
    /// `TCTYPna` for `TCTYna` and `TPCn_ka` for `TPn_ka`.
    #[doc(alias = "WCSHDR_LONGKEY")]
    LONG_KEYWORDS = 15,
    /// In tables, accept `iCNAMn`, `iCRDEn`, `iCSYEn`, `iCZPHn`, `iCPERn` and
    /// their pixel list forms in the primary representation.
    #[doc(alias = "WCSHDR_CNAMn")]
    COLUMN_AXIS_NAMES = 16,
    /// In tables, use auxiliary keywords of image headers, such as `LONPOLEa`
    /// and `EQUINOXa`, as defaults for all columns.
    #[doc(alias = "WCSHDR_AUXIMG")]
    INHERIT_AUXILIARY = 17,
    /// In tables, use all keywords of image headers as defaults for image
    /// arrays. Needed also to read an image header with
    /// [`WcsHeader::parse_table`].
    #[doc(alias = "WCSHDR_ALLIMG")]
    INHERIT_ALL = 18,
    /// Reject cards that are not standard instead of ignoring them.
    #[doc(alias = "WCSHDR_reject")]
    REJECT = 19,
    /// As [`REJECT`](Self::REJECT), and reject also the deprecated keywords
    /// `CROTAn`, `EPOCH`, `VELREF` and `RESTFREQ`.
    #[doc(alias = "WCSHDR_strict")]
    STRICT = 20,
    ;
    /// Accept no extension and ignore cards that are not standard.
    #[doc(alias = "WCSHDR_none")]
    NONE = 0,
    /// Accept all extensions. Ignore other cards that are not standard.
    #[doc(alias = "WCSHDR_all")]
    ALL = (1 << 19) - 1,
}

flags! {
    /// Types of keywords in the header of a binary table. The `keysel`
    /// argument of `wcsbth`.
    #[doc(alias = "keysel")]
    pub struct KeywordTypes;
    wcsr_header_keyword_types;

    /// Keywords of image headers, such as `CTYPEia`.
    #[doc(alias = "WCSHDR_IMGHEAD")]
    IMAGE_HEADER = 0,
    /// Keywords of columns that hold image arrays, such as `iCTYna`.
    ///
    /// Keywords such as `EQUIna` belong to image arrays and to pixel lists.
    #[doc(alias = "WCSHDR_BIMGARR")]
    IMAGE_ARRAY = 1,
    /// Keywords of pixel lists, such as `TCTYna`.
    #[doc(alias = "WCSHDR_PIXLIST")]
    PIXEL_LIST = 2,
    ;
    /// Keywords of all types.
    ALL = 0b111,
}

/// Columns of a binary table, counted from 1. The `colsel` argument of `wcsbth`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[doc(alias = "colsel")]
pub enum Columns {
    /// All columns.
    #[default]
    All,
    /// Only these columns.
    Only(Vec<usize>),
    /// All columns except these.
    Except(Vec<usize>),
}

impl Columns {
    /// The columns for WCSLIB, after their number, which is negative to
    /// exclude them.
    fn native(&self) -> Result<Option<Vec<c_int>>, Error> {
        let (columns, sign) = match self {
            Self::All => return Ok(None),
            // A zero count would select all columns.
            Self::Only(columns) if columns.is_empty() => {
                return Err(Error::InvalidArgument("no table column is selected"));
            }
            Self::Only(columns) => (columns, 1),
            Self::Except(columns) => (columns, -1),
        };
        if columns.len() > 999 || columns.iter().any(|column| !(1..=999).contains(column)) {
            return Err(Error::InvalidArgument(
                "table columns are outside the range 1 to 999",
            ));
        }
        let count = sign * columns.len() as c_int;
        Ok(Some(
            std::iter::once(count)
                .chain(columns.iter().map(|&column| column as c_int))
                .collect(),
        ))
    }
}

/// How to parse a header.
///
/// ```
/// use wcslib_rust::header_parse::{Columns, KeywordTypes, ParseFlags, ParseOptions};
///
/// // Accept all extensions of the standard and report what is still ignored.
/// let relaxed = ParseOptions::relaxed().report_ignored();
///
/// // Accept one extension.
/// let old = ParseOptions::standard().flags(ParseFlags::RADECSYS);
///
/// // Read the image that columns 3 and 4 of an event list form.
/// let events = ParseOptions::standard()
///     .keyword_types(KeywordTypes::PIXEL_LIST)
///     .columns(Columns::Only(vec![3, 4]));
/// # let _ = (relaxed, old, events);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseOptions {
    flags: ParseFlags,
    keyword_types: KeywordTypes,
    columns: Columns,
}

impl ParseOptions {
    fn new(flags: ParseFlags) -> Self {
        Self {
            flags,
            keyword_types: KeywordTypes::ALL,
            columns: Columns::All,
        }
    }

    /// Accept the published standard without its deprecated keywords, and
    /// reject everything else ([`ParseFlags::STRICT`]).
    ///
    /// Good to check whether a header conforms to the standard. Many real
    /// images have `CROTAn` or `EPOCH` and do not.
    pub fn strict() -> Self {
        Self::new(ParseFlags::STRICT)
    }

    /// Accept the published standard with its deprecated keywords, and ignore
    /// everything else ([`ParseFlags::NONE`]).
    pub fn standard() -> Self {
        Self::new(ParseFlags::NONE)
    }

    /// Accept all extensions of the standard that WCSLIB knows, and ignore
    /// everything else ([`ParseFlags::ALL`]).
    ///
    /// Astropy does this by default.
    pub fn relaxed() -> Self {
        Self::new(ParseFlags::ALL)
    }

    /// Reject the cards that would be ignored because they are not standard,
    /// so that [`WcsHeader::rejected`] lists them.
    #[must_use]
    pub fn report_ignored(mut self) -> Self {
        self.flags |= ParseFlags::REJECT;
        self
    }

    /// Set exactly what to accept, instead of one of the levels.
    #[must_use]
    pub fn flags(mut self, flags: ParseFlags) -> Self {
        self.flags = flags;
        self
    }

    /// Restrict the types of keywords that [`WcsHeader::parse_table`] reads.
    #[must_use]
    pub fn keyword_types(mut self, types: KeywordTypes) -> Self {
        self.keyword_types = types;
        self
    }

    /// Restrict the table columns that [`WcsHeader::parse_table`] reads.
    #[must_use]
    pub fn columns(mut self, columns: Columns) -> Self {
        self.columns = columns;
        self
    }
}

/// The standard level with [`ParseOptions::report_ignored`].
impl Default for ParseOptions {
    fn default() -> Self {
        Self::standard().report_ignored()
    }
}

/// The pixels that a representation belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Location {
    /// The image of an image header, or no particular column of a table.
    Image,
    /// The image arrays in one column of a binary table.
    #[doc(alias = "colnum")]
    ImageArray {
        /// Column number, counted from 1.
        column: usize,
    },
    /// The image formed by columns with pixel coordinates, one row per event.
    #[doc(alias = "colax")]
    PixelList {
        /// Column number for each axis, counted from 1.
        columns: Vec<usize>,
    },
}

/// Key and location of one coordinate representation in a header.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Representation {
    /// Key of the representation.
    pub alternate: Alternate,
    /// The pixels that it belongs to.
    pub location: Location,
}

/// A card that WCSLIB did not accept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedCard {
    /// The card, without trailing spaces.
    pub card: String,
    /// WCSLIB's reason.
    pub reason: String,
}

impl fmt::Display for RejectedCard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.card, self.reason)
    }
}

/// The coordinate representations of a header.
///
/// See the [module documentation](self) for an example.
#[doc(alias = "wcspih")]
#[doc(alias = "wcsbth")]
pub struct WcsHeader {
    parsed: ParsedHeader,
    representations: Vec<Representation>,
    rejected: Vec<RejectedCard>,
}

impl WcsHeader {
    /// Parse the cards of an image header. Wraps `wcspih`.
    ///
    /// The number of axes of each representation is the highest one of
    /// `NAXIS`, `WCSAXESa` and the axis numbers in its keywords. If a keyword
    /// occurs more than once, the last one counts.
    ///
    /// Rejected cards are no error here. Check [`Self::rejected`].
    ///
    /// # Errors
    ///
    /// Returns an error for malformed cards, features that this crate does
    /// not support, or a failure in WCSLIB. A header without a WCS is no
    /// error.
    #[doc(alias = "wcspih")]
    pub fn parse(cards: &[[u8; 80]], options: &ParseOptions) -> Result<Self, Error> {
        header::parse(cards, options.flags.native(), REPORT_AND_REMOVE).map(Self::new)
    }

    /// Parse contiguous 80-byte cards of an image header. See [`Self::parse`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::TruncatedCard`] for an incomplete final card, or an
    /// error of [`Self::parse`].
    #[doc(alias = "wcspih")]
    pub fn parse_bytes(bytes: &[u8], options: &ParseOptions) -> Result<Self, Error> {
        Self::parse(header::split_cards(bytes)?, options)
    }

    /// Parse the cards of a binary table header. Wraps `wcsbth`.
    ///
    /// Finds the coordinates of image arrays in table columns and of pixel
    /// lists, such as event lists. See [`Location`],
    /// [`ParseOptions::keyword_types`] and [`ParseOptions::columns`].
    ///
    /// Keywords of image headers are not standard in a table. With
    /// [`ParseFlags::INHERIT_ALL`], which is part of [`ParseFlags::ALL`], they
    /// are defaults for the image arrays, or form representations of their
    /// own if the table has no image array with this key. This function does
    /// not read distortions.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for an invalid column selection,
    /// [`Error::UnsupportedHeader`] if the linked WCSLIB does not support this
    /// function, or an error as described for [`Self::parse`]. It is a failure
    /// in WCSLIB if a matrix element such as `TPn_ka` connects a selected
    /// column with one that is not selected.
    #[doc(alias = "wcsbth")]
    pub fn parse_table(cards: &[[u8; 80]], options: &ParseOptions) -> Result<Self, Error> {
        if options.keyword_types.native() == 0 {
            return Err(Error::InvalidArgument("no keyword type is selected"));
        }
        header::parse_table(
            cards,
            options.flags.native(),
            REPORT_AND_REMOVE,
            options.keyword_types.native(),
            options.columns.native()?,
        )
        .map(Self::new)
    }

    /// Parse contiguous 80-byte cards of a binary table header. See
    /// [`Self::parse_table`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::TruncatedCard`] for an incomplete final card, or an
    /// error of [`Self::parse_table`].
    #[doc(alias = "wcsbth")]
    pub fn parse_table_bytes(bytes: &[u8], options: &ParseOptions) -> Result<Self, Error> {
        Self::parse_table(header::split_cards(bytes)?, options)
    }

    fn new(parsed: ParsedHeader) -> Self {
        let representations = (0..parsed.len())
            .map(|index| {
                let columns = parsed.pixel_list_columns(index);
                let location = match parsed.array_column(index) {
                    0 if columns.is_empty() => Location::Image,
                    0 => Location::PixelList { columns },
                    column => Location::ImageArray { column },
                };
                Representation {
                    alternate: parsed.alternate(index),
                    location,
                }
            })
            .collect();
        let rejected = rejected_cards(&parsed.messages);
        Self {
            parsed,
            representations,
            rejected,
        }
    }

    /// Key and location of all representations, in WCSLIB's order: images,
    /// image arrays by column, pixel lists, each sorted by key.
    pub fn representations(&self) -> &[Representation] {
        &self.representations
    }

    /// Keys of the representations of the image, sorted. Empty if the header
    /// has no WCS.
    ///
    /// Representations of image arrays and pixel lists in a table are not
    /// included. See [`Self::representations`].
    pub fn alternates(&self) -> impl Iterator<Item = Alternate> {
        self.representations
            .iter()
            .filter(|representation| representation.location == Location::Image)
            .map(|representation| representation.alternate)
    }

    /// The keyword values of one representation of the image. Replaces `wcsidx`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidWcsKey`] for an invalid key,
    /// [`Error::NoPrimaryWcs`] or [`Error::NoAlternateWcs`] if the header has
    /// no such representation, or an error if WCSLIB cannot allocate.
    #[doc(alias = "wcsidx")]
    pub fn params<A>(&self, alternate: A) -> Result<WcsParams, Error>
    where
        A: TryInto<Alternate, Error: Into<Error>>,
    {
        self.find(alternate, |location| *location == Location::Image)
    }

    /// One representation of the image, ready to transform coordinates.
    ///
    /// The same as [`Self::params`] followed by [`WcsParams::set`].
    ///
    /// # Errors
    ///
    /// Returns an error of these two functions.
    #[doc(alias = "wcsidx")]
    pub fn wcs<A>(&self, alternate: A) -> Result<Wcs, Error>
    where
        A: TryInto<Alternate, Error: Into<Error>>,
    {
        self.params(alternate)?.set()
    }

    /// The keyword values for the image arrays in a table column, counted from
    /// 1. Replaces `wcsbdx`.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Self::params`].
    #[doc(alias = "wcsbdx")]
    pub fn image_array_params<A>(&self, column: usize, alternate: A) -> Result<WcsParams, Error>
    where
        A: TryInto<Alternate, Error: Into<Error>>,
    {
        self.find(alternate, |location| {
            *location == Location::ImageArray { column }
        })
    }

    /// The keyword values for the pixel list with this key. Replaces `wcsbdx`.
    ///
    /// WCSLIB collects all columns with the same key in one representation. If
    /// a table has several pixel lists, select the columns of one of them with
    /// [`ParseOptions::columns`].
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Self::params`].
    #[doc(alias = "wcsbdx")]
    pub fn pixel_list_params<A>(&self, alternate: A) -> Result<WcsParams, Error>
    where
        A: TryInto<Alternate, Error: Into<Error>>,
    {
        self.find(alternate, |location| {
            matches!(location, Location::PixelList { .. })
        })
    }

    fn find<A>(&self, alternate: A, at: impl Fn(&Location) -> bool) -> Result<WcsParams, Error>
    where
        A: TryInto<Alternate, Error: Into<Error>>,
    {
        let alternate = alternate.try_into().map_err(Into::into)?;
        let index = self
            .representations
            .iter()
            .position(|found| found.alternate == alternate && at(&found.location))
            .ok_or(match alternate {
                Alternate::PRIMARY => Error::NoPrimaryWcs,
                _ => Error::NoAlternateWcs(alternate.into()),
            })?;
        self.parsed.params(index)
    }

    /// All representations with their keyword values, in the order of
    /// [`Self::representations`].
    ///
    /// The result is an error if WCSLIB cannot allocate.
    pub fn iter(&self) -> impl Iterator<Item = (&Representation, Result<WcsParams, Error>)> {
        self.representations
            .iter()
            .enumerate()
            .map(|(index, representation)| (representation, self.parsed.params(index)))
    }

    /// The cards that WCSLIB rejected, in header order.
    ///
    /// Which cards these are depends on the [`ParseFlags`].
    pub fn rejected(&self) -> &[RejectedCard] {
        &self.rejected
    }

    /// The cards that WCSLIB does not use for coordinates, such as `SIMPLE`,
    /// `NAXIS` and `COMMENT`.
    ///
    /// Rejected cards are not among them. Combine these cards with those of
    /// [`Wcs::to_header`] to replace the WCS of a header.
    pub fn other_cards(&self) -> &[[u8; 80]] {
        &self.parsed.remaining
    }
}

impl fmt::Debug for WcsHeader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WcsHeader")
            .field("representations", &self.representations)
            .field("rejected", &self.rejected)
            .finish_non_exhaustive()
    }
}

/// The `ctrl` argument of the parsers to report each rejected card, and to
/// remove accepted and rejected ones.
const REPORT_AND_REMOVE: c_int = -2;

/// Split WCSLIB's report, which has the card and then the reason on a line of
/// its own: `  Rejected (1), axis number must exceed 0.`
fn rejected_cards(messages: &str) -> Vec<RejectedCard> {
    let lines: Vec<&str> = messages.lines().collect();
    lines
        .windows(2)
        .filter_map(|pair| {
            let (_, reason) = pair[1].strip_prefix("  Rejected (")?.split_once("), ")?;
            Some(RejectedCard {
                card: pair[0].trim_end().to_owned(),
                reason: reason.strip_suffix('.').unwrap_or(reason).to_owned(),
            })
        })
        .collect()
}

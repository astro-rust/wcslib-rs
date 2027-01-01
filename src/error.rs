//! Errors of this crate.
//!
//! # A part that a WCS does not have
//!
//! An operation that needs a part, such as a spectral axis, returns an error
//! without it: [`Wcs::celestial`](crate::Wcs::celestial),
//! [`Wcs::spectral`](crate::Wcs::spectral),
//! [`Wcs::translate_spectral`](crate::Wcs::translate_spectral) or
//! [`Wcs::solve_mixed`](crate::Wcs::solve_mixed).
//!
//! A view of a part returns `None` without it, or an empty list:
//! [`Wcs::spectral_axis`](crate::Wcs::spectral_axis),
//! [`Wcs::prior_distortion`](crate::Wcs::prior_distortion),
//! [`Wcs::to_celestial`](crate::Wcs::to_celestial),
//! [`Wcs::to_projection`](crate::Wcs::to_projection),
//! [`Wcs::spectral_type`](crate::Wcs::spectral_type) or
//! [`Wcs::to_tables`](crate::Wcs::to_tables). If it copies the part, this is inside
//! a `Result`, whose error is about the copy. In the same way, the getter of a
//! keyword that is not given returns `None` or an empty text.

use std::fmt;

use crate::alternate::Alternate;
use crate::coordinates::Status;
use crate::header::RejectedCard;
use crate::tabular::TableRequest;

/// A failure of a whole call.
///
/// Transforms of many coordinates report the failure of a single one in its
/// row instead, see [`CoordinateError`]. It converts to [`Error::Coordinate`],
/// so that `?` works on a row.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// No FITS cards were supplied.
    EmptyHeader,
    /// The header exceeds the byte count supported by WCSLIB.
    OversizedHeader,
    /// Byte count of the partial final card in a contiguous header. For text with
    /// line breaks, make the cards with [`header::cards`](crate::header::cards).
    TruncatedCard(usize),
    /// Zero-based index of a malformed input card.
    InvalidCard(usize),
    /// WCSLIB rejected WCS cards of the header. Use
    /// [`WcsHeader`](crate::header::WcsHeader) to see all of them, or to
    /// read the header regardless.
    RejectedWcsCards {
        /// Number of rejected cards.
        count: u32,
        /// The first rejected card with WCSLIB's reason.
        first: RejectedCard,
    },
    /// The header contains no WCS without an alternate-letter suffix.
    NoPrimaryWcs,
    /// The key of a representation is neither a space nor an uppercase ASCII
    /// letter.
    InvalidAlternate(char),
    /// The header contains no WCS for the requested alternate key.
    NoAlternateWcs(Alternate),
    /// The WCS has a feature that the function, this crate or WCSLIB does not
    /// support.
    Unsupported(Unsupported),
    /// Arrays of the `-TAB` lookup tables are missing. Load them with
    /// [`WcsParams::load_tables`](crate::WcsParams::load_tables).
    MissingTables {
        /// The missing arrays. Empty if a `-TAB` axis was set by hand and
        /// belongs to no table yet, see
        /// [`WcsParams::find_tables`](crate::WcsParams::find_tables).
        requests: Vec<TableRequest>,
    },
    /// The caller could not load an array of a lookup table, see
    /// [`WcsParams::load_tables`](crate::WcsParams::load_tables).
    TableNotLoaded {
        /// The array, as [`TableRequest`] prints it.
        table: String,
        /// The text of the error.
        reason: String,
    },
    /// The loaded WCSLIB is older than 8.10.
    UnsupportedLibraryVersion {
        /// Major version number.
        major: i32,
        /// Minor version number.
        minor: i32,
        /// Patch number.
        patch: i32,
    },
    /// There is no memory for a struct or a text of WCSLIB.
    Allocation,
    /// An argument cannot be passed to WCSLIB.
    InvalidArgument {
        /// Name of the argument, of the setter or of the keyword.
        what: &'static str,
        /// What is wrong with it, to follow the name.
        reason: &'static str,
    },
    /// A single coordinate cannot be transformed.
    Coordinate(CoordinateError),
    /// A WCSLIB function failed.
    Library(LibraryError),
}

/// The way out of missing tables.
const LOAD_TABLES: &str = "Use WcsParams::load_tables, into_wcs_with_tables or supply_table";

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyHeader => f.write_str("FITS header has no cards"),
            Self::OversizedHeader => f.write_str("FITS header exceeds the WCSLIB size limit"),
            Self::TruncatedCard(bytes) => {
                write!(
                    f,
                    "FITS header ends with {bytes} bytes of an 80-byte card. \
                     Use header::cards for text with line breaks"
                )
            }
            Self::InvalidCard(index) => write!(f, "malformed FITS card at index {index}"),
            Self::RejectedWcsCards { count: 1, first } => {
                write!(f, "WCSLIB rejected a FITS WCS card: {first}")
            }
            Self::RejectedWcsCards { count, first } => {
                write!(f, "WCSLIB rejected {count} FITS WCS cards, first {first}")
            }
            Self::NoPrimaryWcs => f.write_str("FITS header has no primary WCS"),
            Self::InvalidAlternate(key) => {
                write!(f, "invalid FITS WCS key {key:?}. Use a space or A–Z")
            }
            Self::NoAlternateWcs(key) => write!(f, "FITS header has no WCS for key '{key}'"),
            Self::Unsupported(feature) => write!(f, "unsupported FITS WCS: {feature}"),
            Self::MissingTables { requests } if requests.is_empty() => {
                write!(f, "a -TAB axis has no lookup table. {LOAD_TABLES}")
            }
            Self::MissingTables { requests } => {
                f.write_str("lookup tables are not supplied: ")?;
                for (index, request) in requests.iter().enumerate() {
                    let separator = if index == 0 { "" } else { ", " };
                    write!(f, "{separator}{request}")?;
                }
                write!(f, ". {LOAD_TABLES}")
            }
            Self::TableNotLoaded { table, reason } => {
                write!(f, "could not load {table}: {reason}")
            }
            Self::UnsupportedLibraryVersion {
                major,
                minor,
                patch,
            } => write!(
                f,
                "WCSLIB {major}.{minor}.{patch} is loaded, 8.10 or later is required"
            ),
            Self::Allocation => f.write_str("could not allocate memory for WCSLIB"),
            Self::InvalidArgument { what, reason } => {
                write!(f, "invalid argument: `{what}` {reason}")
            }
            Self::Coordinate(error) => error.fmt(f),
            Self::Library(error) => error.fmt(f),
        }
    }
}

impl Error {
    /// The output slices of a transform do not fit its input.
    pub(crate) const OUTPUT_LENGTH: Self =
        Self::invalid("output", "does not match the length of the input");

    /// The input of a transform ends within a row.
    pub(crate) const INCOMPLETE_ROW: Self = Self::invalid("input", "is not a whole number of rows");

    pub(crate) const fn invalid(what: &'static str, reason: &'static str) -> Self {
        Self::InvalidArgument { what, reason }
    }
}

impl std::error::Error for Error {}

/// A feature of a WCS that is not supported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Unsupported {
    /// A distortion in a lookup table (`CPDISja = 'Lookup'` or `D2IMDISj`),
    /// which WCSLIB does not evaluate.
    LookupDistortion,
    /// More axes than WCSLIB can have.
    TooManyAxes,
    /// A `VELREF` that is not a code of the AIPS convention.
    Velref,
    /// More than ten lookup tables.
    TooManyTables,
    /// A lookup table with more than [`MAX_TABLE_AXES`](crate::tabular::MAX_TABLE_AXES) axes.
    TooManyTableAxes,
    /// Pixels of another size with a distortion before the matrix, such as SIP.
    ResampledDistortion,
    /// A [`CelestialWcs`](crate::CelestialWcs) needs two axes.
    NotTwoAxes,
    /// A [`CelestialWcs`](crate::CelestialWcs) has no `-TAB` axes.
    TabularAxes,
    /// A [`CelestialWcs`](crate::CelestialWcs) needs a longitude and a latitude
    /// of one celestial system.
    NotOneSkyPosition,
    /// The WCS has no celestial axes.
    NoCelestialAxes,
    /// The WCS has no spectral axis.
    NoSpectralAxis,
    /// The WCS has no celestial axes with a map projection.
    NoProjection,
}

impl fmt::Display for Unsupported {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::LookupDistortion => "lookup-table distortions",
            Self::TooManyAxes => "more axes than WCSLIB supports",
            Self::Velref => "VELREF outside the AIPS convention",
            Self::TooManyTables => "more than 10 lookup tables",
            Self::TooManyTableAxes => "lookup tables with more than 8 axes",
            Self::ResampledDistortion => {
                "another pixel size with a distortion of pixel coordinates"
            }
            Self::NotTwoAxes => "expected two image axes",
            Self::TabularAxes => "tabular coordinates",
            Self::NotOneSkyPosition => "expected a celestial longitude and latitude of one system",
            Self::NoCelestialAxes => "no celestial axes",
            Self::NoSpectralAxis => "no spectral axis",
            Self::NoProjection => "expected a projected celestial pair",
        })
    }
}

impl From<LibraryError> for Error {
    fn from(error: LibraryError) -> Self {
        Self::Library(error)
    }
}

impl From<CoordinateError> for Error {
    fn from(error: CoordinateError) -> Self {
        Self::Coordinate(error)
    }
}

/// A failure reported by a WCSLIB function.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct LibraryError {
    /// The WCSLIB function that failed.
    pub function: &'static str,
    /// The kind of failure, independent of the function's own status codes.
    pub kind: ErrorKind,
    /// The status code returned by that function.
    pub status: i32,
    /// WCSLIB's message for this failure, or its general text for the status.
    pub message: String,
}

impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "WCSLIB {} failed ({}): {}",
            self.function, self.status, self.message
        )
    }
}

impl std::error::Error for LibraryError {}

/// What went wrong in a WCSLIB function.
///
/// Each WCSLIB header numbers its status codes separately. This enum gives
/// them common names. [`LibraryError::status`] holds the original number. The
/// codes of `wcsfix.h`, `FIXERR_*`, belong to the kinds of the `WCSERR_*` codes
/// with the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
    /// Memory allocation failed in WCSLIB (`WCSERR_MEMORY` and `*_MEMORY` of other
    /// headers). See also [`Error::Allocation`].
    Memory,
    /// Invalid parameter value (`WCSERR_BAD_PARAM`, `PRJERR_BAD_PARAM`,
    /// `CELERR_BAD_PARAM`, `SPCERR_BAD_SPEC_PARAMS`, `LINERR_BAD_PARAM`,
    /// `DISERR_BAD_PARAM`, `LOGERR_BAD_LOG_REF_VAL`, `WCSHDRERR_BAD_COLUMN`).
    InvalidParameter,
    /// Singular linear transformation matrix (`WCSERR_SINGULAR_MTX`,
    /// `LINERR_SINGULAR_MTX`).
    SingularMatrix,
    /// Inconsistent or unrecognized coordinate axis types (`WCSERR_BAD_CTYPE`).
    InconsistentAxisTypes,
    /// Unrecognized coordinate transformation parameter
    /// (`WCSERR_BAD_COORD_TRANS`, `CELERR_BAD_COORD_TRANS`).
    InvalidTransformation,
    /// Ill-conditioned coordinate transformation parameter
    /// (`WCSERR_ILL_COORD_TRANS`, `CELERR_ILL_COORD_TRANS`).
    IllConditionedTransformation,
    /// Invalid pixel or projection plane coordinates (`WCSERR_BAD_PIX`,
    /// `PRJERR_BAD_PIX`, `CELERR_BAD_PIX`, `SPCERR_BAD_X`, `TABERR_BAD_X`,
    /// `LOGERR_BAD_X`, `FIXERR_BAD_CORNER_PIX`, `FIXERR_NO_REF_PIX_COORD`).
    InvalidPixel,
    /// Invalid world coordinates (`WCSERR_BAD_WORLD`, `WCSERR_BAD_WORLD_COORD`,
    /// `PRJERR_BAD_WORLD`, `CELERR_BAD_WORLD`, `SPCERR_BAD_SPEC`,
    /// `SPXERR_BAD_INSPEC_COORD`, `TABERR_BAD_WORLD`, `LOGERR_BAD_WORLD`,
    /// `FIXERR_NO_REF_PIX_VAL`).
    InvalidWorld,
    /// No solution in the given interval (`WCSERR_NO_SOLUTION`).
    NoSolution,
    /// Invalid sub-image specification (`WCSERR_BAD_SUBIMAGE`).
    InvalidSubimage,
    /// Sub-image coordinates that are not separable (`WCSERR_NON_SEPARABLE`).
    NonSeparableSubimage,
    /// Invalid unit or unit conversion (the `UNITSERR_*` codes).
    InvalidUnit,
    /// Invalid spectral parameters or variable types (`SPXERR_BAD_SPEC_PARAMS`,
    /// `SPXERR_BAD_SPEC_VAR`).
    InvalidSpectral,
    /// Invalid lookup table (`TABERR_BAD_PARAMS`, `WCSHDRERR_BAD_TABULAR_PARAMS`).
    InvalidTable,
    /// A distortion function failed (`LINERR_DISTORT_INIT`, `LINERR_DISTORT`,
    /// `LINERR_DEDISTORT`, `DISERR_DISTORT`, `DISERR_DEDISTORT`).
    Distortion,
    /// Fatal error of a Flex header scanner (`WCSHDRERR_PARSER`,
    /// `FITSHDRERR_FLEX_PARSER`).
    Parser,
    /// Any other status.
    Other,
}

impl ErrorKind {
    /// Convert an `enum wcsr_kind` of the C shim.
    ///
    /// The shim maps the status names of each WCSLIB header, because their
    /// numbers can change between releases.
    pub(crate) fn from_shim(kind: i32) -> Self {
        match kind {
            1 => Self::Memory,
            2 => Self::InvalidParameter,
            3 => Self::SingularMatrix,
            4 => Self::InconsistentAxisTypes,
            5 => Self::InvalidTransformation,
            6 => Self::IllConditionedTransformation,
            7 => Self::InvalidPixel,
            8 => Self::InvalidWorld,
            9 => Self::NoSolution,
            10 => Self::InvalidSubimage,
            11 => Self::NonSeparableSubimage,
            13 => Self::InvalidUnit,
            14 => Self::InvalidSpectral,
            15 => Self::InvalidTable,
            16 => Self::Distortion,
            17 => Self::Parser,
            _ => Self::Other,
        }
    }
}

/// Failure of a single input coordinate in an otherwise usable batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CoordinateError {
    /// At least one input element is NaN or infinite.
    NonFiniteInput,
    /// A world latitude is outside the inclusive range −90° to 90°. It is the
    /// input, or the result for a pixel beyond a pole of linear axes.
    LatitudeOutOfRange,
    /// WCSLIB rejected one or more elements of this coordinate.
    InvalidCoordinate {
        /// The rejected elements of the input row. A celestial projection
        /// flags both of its axes.
        status: Status,
    },
    /// WCSLIB returned NaN or infinity without flagging the row.
    NonFiniteOutput,
}

impl fmt::Display for CoordinateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput => f.write_str("input coordinate is non-finite"),
            Self::LatitudeOutOfRange => f.write_str("latitude is outside [-90, 90] degrees"),
            Self::InvalidCoordinate { status } => {
                let axes: Vec<String> = status.axes().map(|axis| axis.to_string()).collect();
                let elements = axes.join(", ");
                write!(
                    f,
                    "coordinate is invalid (elements {elements}, counted from 0)"
                )
            }
            Self::NonFiniteOutput => f.write_str("transformed coordinate is non-finite"),
        }
    }
}

impl std::error::Error for CoordinateError {}

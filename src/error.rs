//! Errors of this crate.

use std::fmt;

use crate::header_parse::RejectedCard;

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
    HeaderTooLarge,
    /// Byte count of the partial final card in a contiguous header.
    TruncatedCard(usize),
    /// Zero-based index of a malformed input card.
    InvalidCard(usize),
    /// WCSLIB rejected WCS cards of the header. Use
    /// [`WcsHeader`](crate::header_parse::WcsHeader) to see all of them, or to
    /// read the header regardless.
    RejectedWcsCards {
        /// Number of rejected cards.
        count: u32,
        /// The first rejected card with WCSLIB's reason.
        first: RejectedCard,
    },
    /// The header contains no WCS without an alternate-letter suffix.
    NoPrimaryWcs,
    /// The key is neither a space nor an uppercase ASCII letter.
    InvalidWcsKey(char),
    /// The header contains no WCS for the requested alternate key.
    NoAlternateWcs(char),
    /// The header uses an unsupported feature, with a description of the feature.
    UnsupportedHeader(&'static str),
    /// The loaded WCSLIB is older than 8.10.
    UnsupportedLibraryVersion {
        /// Major version number.
        major: i32,
        /// Minor version number.
        minor: i32,
        /// Patch number.
        patch: i32,
    },
    /// Allocation of the native WCS handle failed.
    Allocation,
    /// An argument cannot be passed to WCSLIB, with the reason.
    InvalidArgument(&'static str),
    /// A single coordinate cannot be transformed.
    Coordinate(CoordinateError),
    /// A WCSLIB function failed.
    Library(LibraryError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyHeader => f.write_str("FITS header has no cards"),
            Self::HeaderTooLarge => f.write_str("FITS header exceeds the WCSLIB size limit"),
            Self::TruncatedCard(bytes) => {
                write!(f, "FITS header ends with {bytes} bytes of an 80-byte card")
            }
            Self::InvalidCard(index) => write!(f, "malformed FITS card at index {index}"),
            Self::RejectedWcsCards { count: 1, first } => {
                write!(f, "WCSLIB rejected a FITS WCS card: {first}")
            }
            Self::RejectedWcsCards { count, first } => {
                write!(f, "WCSLIB rejected {count} FITS WCS cards, first {first}")
            }
            Self::NoPrimaryWcs => f.write_str("FITS header has no primary WCS"),
            Self::InvalidWcsKey(key) => {
                write!(f, "invalid FITS WCS key {key:?}. Use a space or A–Z")
            }
            Self::NoAlternateWcs(key) => write!(f, "FITS header has no WCS for key {key:?}"),
            Self::UnsupportedHeader(reason) => write!(f, "unsupported FITS WCS: {reason}"),
            Self::UnsupportedLibraryVersion {
                major,
                minor,
                patch,
            } => write!(
                f,
                "WCSLIB {major}.{minor}.{patch} is loaded, 8.10 or later is required"
            ),
            Self::Allocation => f.write_str("could not allocate WCS handle"),
            Self::InvalidArgument(reason) => write!(f, "invalid argument: {reason}"),
            Self::Coordinate(error) => error.fmt(f),
            Self::Library(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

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
/// them common names. [`LibraryError::status`] holds the original number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
    /// Memory allocation failed (`WCSERR_MEMORY` and `*_MEMORY` of other headers).
    Memory,
    /// Invalid parameter value (`WCSERR_BAD_PARAM`, `PRJERR_BAD_PARAM`,
    /// `CELERR_BAD_PARAM`, `SPCERR_BAD_SPEC_PARAMS`, `DISERR_BAD_PARAM`,
    /// `WCSHDRERR_BAD_COLUMN`).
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
    /// `PRJERR_BAD_PIX`, `CELERR_BAD_PIX`, `SPCERR_BAD_X`, `TABERR_BAD_X`).
    InvalidPixel,
    /// Invalid world coordinates (`WCSERR_BAD_WORLD`, `WCSERR_BAD_WORLD_COORD`,
    /// `PRJERR_BAD_WORLD`, `CELERR_BAD_WORLD`, `SPCERR_BAD_SPEC`,
    /// `TABERR_BAD_WORLD`).
    InvalidWorld,
    /// No solution in the given interval (`WCSERR_NO_SOLUTION`).
    NoSolution,
    /// Invalid sub-image specification (`WCSERR_BAD_SUBIMAGE`).
    InvalidSubimage,
    /// Sub-image coordinates that are not separable (`WCSERR_NON_SEPARABLE`).
    NonSeparableSubimage,
    /// The WCS is not set up (`WCSERR_UNSET`).
    Unset,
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
    /// A null pointer was passed (the `*_NULL_POINTER` codes).
    NullPointer,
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
            12 => Self::Unset,
            13 => Self::InvalidUnit,
            14 => Self::InvalidSpectral,
            15 => Self::InvalidTable,
            16 => Self::Distortion,
            17 => Self::Parser,
            18 => Self::NullPointer,
            _ => Self::Other,
        }
    }

    /// Kind of a `WCSERR_*` status of `wcs.h`.
    pub(crate) fn from_wcs_status(status: i32) -> Self {
        Self::from_shim(crate::ffi::wcs_kind(status))
    }

    /// Kind of a `WCSHDRERR_*` status of `wcshdr.h`.
    pub(crate) fn from_wcshdr_status(status: i32) -> Self {
        Self::from_shim(crate::ffi::wcshdr_kind(status))
    }
}

/// Failure of a single input coordinate in an otherwise usable batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordinateError {
    /// At least one input element is NaN or infinite.
    NonFiniteInput,
    /// A world latitude is outside the inclusive range −90° to 90°. It is the
    /// input, or the result for a pixel beyond a pole of linear axes.
    LatitudeOutOfRange,
    /// WCSLIB rejected one or more elements of this coordinate.
    InvalidCoordinate {
        /// Raw WCSLIB row status. Bit 0 reports FITS axis 1, bit 1 FITS
        /// axis 2 and so on. In pixel-to-world they flag pixel coordinate
        /// elements. In world-to-pixel they flag world coordinate elements in
        /// the original FITS order. A coupled celestial projection flags both
        /// of its axes.
        fits_axis_mask: u32,
    },
    /// WCSLIB returned NaN or infinity without flagging the row.
    NonFiniteOutput,
}

impl fmt::Display for CoordinateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteInput => f.write_str("input coordinate is non-finite"),
            Self::LatitudeOutOfRange => f.write_str("latitude is outside [-90, 90] degrees"),
            Self::InvalidCoordinate { fits_axis_mask } => {
                write!(
                    f,
                    "coordinate is invalid (FITS axis mask {fits_axis_mask:#b})"
                )
            }
            Self::NonFiniteOutput => f.write_str("transformed coordinate is non-finite"),
        }
    }
}

impl std::error::Error for CoordinateError {}

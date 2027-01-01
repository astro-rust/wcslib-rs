//! The key of a coordinate representation.

use std::convert::Infallible;
use std::fmt;

use crate::error::Error;

/// The key of a coordinate representation: primary, or an alternate `A` to `Z`.
///
/// In a FITS header the letter follows the keyword, as in `CRVAL1A`. Functions
/// that take a key accept a `char` as well, with a space for the primary.
///
/// ```
/// use wcslib_rust::Alternate;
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

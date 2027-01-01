//! Reading a header that departs from the standard in one call.

use std::fmt;

use crate::error::Error;
use crate::fix::{FixOptions, FixReport};
use crate::header::{ParseOptions, RejectedCard, WcsHeader};
use crate::params::WcsParams;
use crate::wcs::Wcs;

/// What [`Wcs::from_header_cards_lenient`] had to overlook or change.
///
/// [`Display`](fmt::Display) prints everything, one entry after the other.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
#[must_use]
pub struct Repairs {
    /// Cards in the form of an older convention, which were used. The reason
    /// names the standard form.
    pub accepted: Vec<RejectedCard>,
    /// Cards that had no effect, because they are invalid or only resemble a
    /// WCS keyword.
    pub rejected: Vec<RejectedCard>,
    /// What the fixers changed or could not repair in the values.
    pub fixes: FixReport,
}

impl Repairs {
    /// Whether the header was read as it is: all cards are standard, and no
    /// fixer changed a value or failed.
    ///
    /// Many standard headers are not: a fixer also derives `MJD-OBS` from
    /// `DATE-OBS`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.accepted.is_empty() && self.rejected.is_empty() && self.fixes_are_empty()
    }

    fn fixes_are_empty(&self) -> bool {
        !self.fixes.is_changed() && self.fixes.errors().next().is_none()
    }
}

impl fmt::Display for Repairs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let accepted = self.accepted.iter().map(|card| ("Accepted", card));
        let rejected = self.rejected.iter().map(|card| ("Rejected", card));
        let cards: Vec<String> = accepted
            .chain(rejected)
            .map(|(action, card)| format!("{action} {card}"))
            .collect();
        f.write_str(&cards.join("\n"))?;
        if cards.is_empty() {
            self.fixes.fmt(f)
        } else if self.fixes_are_empty() {
            Ok(())
        } else {
            write!(f, "\n{}", self.fixes)
        }
    }
}

macro_rules! lenient_constructors {
    ($type:literal, $read:path) => {
        /// Read the primary WCS from contiguous 80-byte FITS header cards,
        /// and repair what departs from the standard.
        ///
        /// See [`Self::from_header_cards_lenient`].
        ///
        /// ```
        #[doc = concat!("use wcslib_rust::", $type, ";")]
        ///
        /// # fn main() -> Result<(), wcslib_rust::Error> {
        /// let header: String = [
        ///     "CTYPE1  = 'RA---TAN'",
        ///     "CTYPE2  = 'DEC--TAN'",
        ///     "CUNIT1  = 'DEG     '",
        ///     "CUNIT2  = 'DEG     '",
        ///     "RADECSYS= 'FK5     '",
        /// ]
        /// .map(|card| format!("{card:80}"))
        /// .concat();
        #[doc = concat!(
            "let (wcs, repairs) = ", $type, "::from_header_bytes_lenient(header.as_bytes())?;"
        )]
        /// println!("{repairs}");
        /// // Accepted RADECSYS= 'FK5     ': the RADECSYS keyword is deprecated, use RADESYSa
        /// // unitfix: Changed units: ...
        /// assert_eq!(repairs.accepted.len(), 1);
        /// assert!(repairs.rejected.is_empty());
        /// assert!(repairs.fixes.is_changed());
        #[doc = concat!("assert!(", $type, "::from_header_bytes(header.as_bytes()).is_err());")]
        /// # let _ = wcs;
        /// # Ok(())
        /// # }
        /// ```
        ///
        /// # Errors
        ///
        /// Returns [`Error::TruncatedCard`] for an incomplete final card, or
        /// an error of [`Self::from_header_cards_lenient`].
        #[doc(alias = "wcspih")]
        #[doc(alias = "wcsfixi")]
        pub fn from_header_bytes_lenient(
            bytes: &[u8],
        ) -> Result<(Self, $crate::header::Repairs), Error> {
            Self::from_header_cards_lenient($crate::header::parser::split_cards(bytes)?)
        }

        /// Read the primary WCS from FITS header cards, and repair what
        /// departs from the standard. Wraps `wcspih` and `wcsfixi`.
        ///
        /// Accepts all keyword forms that WCSLIB knows
        /// ([`ParseOptions::relaxed`](crate::header::ParseOptions::relaxed)),
        /// ignores cards that it rejects, and runs all fixers with their
        /// default options ([`WcsParams::fix`](crate::WcsParams::fix)).
        /// Astropy does the same in `WCS(header)`, and also repairs `PVi_m`
        /// cards of older SCAMP files, for which
        /// [`CelestialWcs`](crate::CelestialWcs) has a recipe. Look at the
        /// [`Repairs`](crate::header::Repairs), because a repair is a guess
        /// and a rejected card can be a missing one.
        ///
        /// For an alternate representation or other options, do these steps
        /// with [`WcsHeader`](crate::header::WcsHeader).
        ///
        /// ```
        #[doc = concat!("use wcslib_rust::{", $type, ", header};")]
        ///
        /// # fn main() -> Result<(), wcslib_rust::Error> {
        /// let text = "CTYPE1  = 'RA---TAN'\nCTYPE2  = 'DEC--TAN'\nPC001001= -1.0";
        /// let cards = header::cards(text.lines())?;
        #[doc = concat!("let (_wcs, repairs) = ", $type, "::from_header_cards_lenient(&cards)?;")]
        /// assert_eq!(repairs.accepted[0].card, "PC001001= -1.0");
        /// # Ok(())
        /// # }
        /// ```
        ///
        /// # Errors
        ///
        /// Returns an error for malformed cards, a header without a primary
        /// WCS, features that this crate does not support, or values that
        /// are still invalid after the repairs.
        #[doc(alias = "wcspih")]
        #[doc(alias = "wcsfixi")]
        pub fn from_header_cards_lenient(
            cards: &[[u8; 80]],
        ) -> Result<(Self, $crate::header::Repairs), Error> {
            $read(cards)
        }
    };
}
pub(crate) use lenient_constructors;

impl Wcs {
    lenient_constructors!("Wcs", read_wcs);
}

fn read_wcs(cards: &[[u8; 80]]) -> Result<(Wcs, Repairs), Error> {
    let (params, repairs) = read_params(cards)?;
    Ok((params.into_wcs()?, repairs))
}

/// The repaired values of the primary WCS, before setup.
pub(crate) fn read_params(cards: &[[u8; 80]]) -> Result<(WcsParams, Repairs), Error> {
    let header = WcsHeader::parse_cards(cards, &ParseOptions::relaxed().report_ignored())?;
    let rejected = header.rejected().to_vec();
    // The standard rules name the cards that were used in spite of them.
    let accepted = WcsHeader::parse_cards(cards, &ParseOptions::default())?
        .rejected()
        .iter()
        .filter(|found| !rejected.iter().any(|card| card.card == found.card))
        .cloned()
        .collect();
    let mut params = header.params(crate::Alternate::PRIMARY)?;
    let fixes = params.fix(&FixOptions::new())?;
    let repairs = Repairs {
        accepted,
        rejected,
        fixes,
    };
    Ok((params, repairs))
}

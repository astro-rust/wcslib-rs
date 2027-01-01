//! Reading a WCS from FITS header cards. Wraps `wcspih` of `wcshdr.h`.

use std::ffi::{c_char, c_int, c_void};
use std::ptr::{self, NonNull};

use crate::error::Error;
use crate::ffi::{self, ShimError};
use crate::params::WcsParams;
use crate::wcs::Wcs;

/// Number of characters in a FITS header card.
const CARD: usize = 80;

macro_rules! header_constructors {
    ($select:path) => {
        /// Read the primary WCS from contiguous 80-byte FITS header cards.
        ///
        /// Supply the header alone, without a trailing NUL. Space padding
        /// after the `END` card is accepted.
        ///
        /// # Errors
        ///
        /// Returns [`Error::TruncatedCard`] for an incomplete final card, or
        /// an error of [`Self::from_fits_cards_with_key`].
        #[doc(alias = "wcspih")]
        pub fn from_header_bytes(bytes: &[u8]) -> Result<Self, Error> {
            Self::from_header_bytes_with_key(bytes, ' ')
        }

        /// Read one WCS from contiguous 80-byte FITS header cards.
        ///
        /// See [`Self::from_header_bytes`] for the bytes and
        /// [`Self::from_fits_cards_with_key`] for the key.
        ///
        /// # Errors
        ///
        /// Returns [`Error::TruncatedCard`] for an incomplete final card, or
        /// an error of [`Self::from_fits_cards_with_key`].
        #[doc(alias = "wcspih")]
        pub fn from_header_bytes_with_key(bytes: &[u8], key: char) -> Result<Self, Error> {
            Self::from_fits_cards_with_key($crate::header::split_cards(bytes)?, key)
        }

        /// Read the primary WCS from FITS header cards.
        ///
        /// # Errors
        ///
        /// See [`Self::from_fits_cards_with_key`].
        #[doc(alias = "wcspih")]
        pub fn from_fits_cards(cards: &[[u8; 80]]) -> Result<Self, Error> {
            Self::from_fits_cards_with_key(cards, ' ')
        }

        /// Read one WCS from FITS header cards.
        ///
        /// Cards are printable ASCII, padded with spaces. An `END` card is
        /// optional. The key is `' '` for the primary WCS or `'A'` to `'Z'`
        /// for an alternate one, whose keywords have this letter as suffix.
        ///
        /// WCSLIB reads all representations in the header strictly by the
        /// FITS standard. A card that it rejects is an error even if it
        /// belongs to another representation.
        ///
        /// # Errors
        ///
        /// Returns an error for an invalid key, malformed or rejected cards, a
        /// WCS that is not in the header, features that this crate does not
        /// support, or a failure in WCSLIB.
        #[doc(alias = "wcspih")]
        pub fn from_fits_cards_with_key(cards: &[[u8; 80]], key: char) -> Result<Self, Error> {
            $select(cards, key)
        }
    };
}
pub(crate) use header_constructors;

impl WcsParams {
    header_constructors!(read_params);
}

impl Wcs {
    header_constructors!(read_wcs);
}

fn read_params(cards: &[[u8; CARD]], key: char) -> Result<WcsParams, Error> {
    check_key(key)?;
    // SAFETY: the shim returns a constant.
    let strict = unsafe { native::wcsr_relax_strict() };
    let parsed = parse(cards, strict, 0)?;
    if parsed.rejected != 0 {
        return Err(Error::RejectedWcsCards(parsed.rejected));
    }
    parsed.select(key)
}

fn read_wcs(cards: &[[u8; CARD]], key: char) -> Result<Wcs, Error> {
    read_params(cards, key)?.set()
}

pub(crate) fn check_key(key: char) -> Result<(), Error> {
    if matches!(key, ' ' | 'A'..='Z') {
        Ok(())
    } else {
        Err(Error::InvalidWcsKey(key))
    }
}

pub(crate) fn split_cards(bytes: &[u8]) -> Result<&[[u8; CARD]], Error> {
    let (cards, rest) = bytes.as_chunks::<CARD>();
    if rest.is_empty() {
        Ok(cards)
    } else {
        Err(Error::TruncatedCard(rest.len()))
    }
}

/// All representations that WCSLIB found in a header.
pub(crate) struct ParsedHeader {
    list: NonNull<c_void>,
    /// Number of WCS cards that WCSLIB rejected.
    pub(crate) rejected: u32,
    /// What WCSLIB reported, for a nonzero `ctrl`.
    #[allow(dead_code, reason = "for parsing with diagnostics")]
    pub(crate) messages: String,
}

impl ParsedHeader {
    /// Number of representations.
    pub(crate) fn len(&self) -> usize {
        // SAFETY: self owns the list.
        let count = unsafe { native::wcsr_list_count(self.list.as_ptr()) };
        usize::try_from(count).unwrap_or(0)
    }

    /// The `struct wcsprm` of one representation, owned by this list.
    ///
    /// Lookup tables have to be filled here, because WCSLIB does not copy the
    /// table descriptors.
    pub(crate) fn as_mut_ptr(&mut self, index: usize) -> *mut c_void {
        assert!(index < self.len(), "index of a parsed WCS");
        // SAFETY: self owns the list and index is below its length.
        unsafe { native::wcsr_list_get(self.list.as_ptr(), index as c_int) }
    }

    /// Copy one representation out of the list.
    pub(crate) fn params(&mut self, index: usize) -> Result<WcsParams, Error> {
        // SAFETY: the element is initialized and lives in the list.
        unsafe { WcsParams::copy_from_ptr(self.as_mut_ptr(index)) }
    }

    /// Copy the representation with this key out of the list.
    fn select(mut self, key: char) -> Result<WcsParams, Error> {
        for index in 0..self.len() {
            // SAFETY: the element is initialized and lives in the list.
            let alternate = unsafe { native::wcsr_get_alt(self.as_mut_ptr(index)) };
            if alternate == key as c_int {
                return self.params(index);
            }
        }
        Err(match key {
            ' ' => Error::NoPrimaryWcs,
            _ => Error::NoAlternateWcs(key),
        })
    }
}

impl Drop for ParsedHeader {
    fn drop(&mut self) {
        // SAFETY: self is the only owner of the list.
        unsafe { native::wcsr_list_free(self.list.as_ptr()) }
    }
}

/// Parse an image header with WCSLIB. Every constructor uses this function.
///
/// `relax` and `ctrl` are the arguments of `wcspih`.
pub(crate) fn parse(
    cards: &[[u8; CARD]],
    relax: c_int,
    ctrl: c_int,
) -> Result<ParsedHeader, Error> {
    ffi::init()?;
    let cards = check_cards(cards)?;
    guard_cards(cards, relax)?;
    let count = cards.len() as c_int;
    // wcspih can edit the header and terminate it with a NUL. Keep the
    // caller's cards unchanged.
    let mut cards = [cards.as_flattened(), &[0]].concat();
    let mut rejected = 0;
    let mut list = ptr::null_mut();
    // SAFETY: count fits in c_int and describes the writable cards, which
    // have room for a terminator. The
    // outputs refer to local values.
    let mut call = || unsafe {
        native::wcsr_parse(
            cards.as_mut_ptr().cast::<c_char>(),
            count,
            relax,
            ctrl,
            &mut rejected,
            &mut list,
        )
    };
    let (status, messages) = if ctrl == 0 {
        (call(), String::new())
    } else {
        ffi::capture(call)?
    };
    match status {
        0 => Ok(ParsedHeader {
            list: NonNull::new(list).ok_or(Error::Allocation)?,
            rejected: rejected.unsigned_abs(),
            messages,
        }),
        native::NO_MEMORY => Err(Error::Allocation),
        _ => Err(ffi::wcshdr_error("wcspih", status, ShimError::new())),
    }
}

/// Check the FITS card format and return the cards up to and including `END`.
pub(crate) fn check_cards(cards: &[[u8; CARD]]) -> Result<&[[u8; CARD]], Error> {
    if cards.is_empty() {
        return Err(Error::EmptyHeader);
    }
    if cards.len() > (c_int::MAX as usize) / CARD {
        return Err(Error::HeaderTooLarge);
    }
    for (index, card) in cards.iter().enumerate() {
        if card.iter().any(|byte| !(b' '..=b'~').contains(byte)) {
            return Err(Error::InvalidCard(index));
        }
        if !is_end_keyword(keyword(card)) {
            continue;
        }
        if !card.starts_with(b"END") || card[3..].iter().any(|&byte| byte != b' ') {
            return Err(Error::InvalidCard(index));
        }
        let end = index + 1;
        return match cards[end..]
            .iter()
            .position(|card| card.iter().any(|&byte| byte != b' '))
        {
            Some(position) => Err(Error::InvalidCard(end + position)),
            None => Ok(&cards[..end]),
        };
    }
    Ok(cards)
}

/// The keyword of a card, without trailing spaces. Empty for non-ASCII.
pub(crate) fn keyword(card: &[u8; CARD]) -> &str {
    str::from_utf8(&card[..8]).unwrap_or_default().trim_end()
}

/// The value field of a card up to a comment, for values that are not text.
pub(crate) fn plain_value(card: &[u8; CARD]) -> Option<&str> {
    let field = str::from_utf8(&card[8..]).ok()?;
    field.strip_prefix("= ")?.split('/').next().map(str::trim)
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

/// Validate parameters that WCSLIB's parsers assume to be consistent.
///
/// No card reaches a WCSLIB parser without passing this function. `relax` is
/// the argument for the parser. Without `cfg(wcslib_fixes)` the rules are
/// conservative and refuse whole conventions.
pub(crate) fn guard_cards(cards: &[[u8; CARD]], relax: c_int) -> Result<(), Error> {
    cards.iter().try_for_each(guard_axis_count)?;
    cards.iter().try_for_each(guard_velref)?;
    cards.iter().try_for_each(guard_lookup_distortion)?;
    #[cfg(not(wcslib_fixes))]
    guard_conventions(cards, relax)?;
    #[cfg(wcslib_fixes)]
    let _ = relax;
    Ok(())
}

/// Validate table and distortion parameters before WCSLIB parses them.
#[cfg(not(wcslib_fixes))]
fn guard_conventions(cards: &[[u8; CARD]], relax: c_int) -> Result<(), Error> {
    // SAFETY: the shim accepts any integer.
    let accepts_projp = unsafe { native::wcsr_relax_accepts_projp(relax) } != 0;
    // An unterminated string continues on the next card for the parser.
    let mut open = false;
    for card in cards {
        let key = keyword(card);
        let continued = open;
        open = false;
        if !continued && matches!(key, "COMMENT" | "HISTORY") {
            continue;
        }
        open = card.iter().filter(|&&byte| byte == b'\'').count() % 2 == 1;
        if quoted_parts(card, continued).any(|text| text.contains("-TAB")) {
            return Err(Error::UnsupportedHeader("tabular coordinates"));
        }
        if accepts_projp && starts_with_number(key, "PROJP") {
            return Err(Error::UnsupportedHeader("PROJPn parameters"));
        }
        // CTYPEia, and TCTYPn or iCTYPn of a table.
        let names_distortion = (continued || key.contains("CTY"))
            && quoted_parts(card, continued).any(names_distortion);
        if names_distortion || is_distortion_keyword(key) {
            return Err(Error::UnsupportedHeader("image distortions"));
        }
    }
    Ok(())
}

/// The quoted parts of a card. In a card that continues a string, the whole
/// card counts as quoted.
#[cfg(not(wcslib_fixes))]
fn quoted_parts(card: &[u8; CARD], continued: bool) -> impl Iterator<Item = &str> {
    let text = str::from_utf8(card).unwrap_or_default();
    let step = if continued { 1 } else { 2 };
    text.split('\'').skip(step - 1).step_by(step)
}

/// Whether an axis type has the code of a distorted projection. Used for
/// `CTYPE` cards and for values set through [`WcsParams`].
#[cfg(not(wcslib_fixes))]
pub(crate) fn names_distortion(ctype: &str) -> bool {
    ["-TPV", "-TPU", "-TNX", "-ZPX"]
        .iter()
        .any(|code| ctype.contains(code))
}

/// Whether the keyword belongs to a distortion convention that WCSLIB reads:
/// FITS Paper IV, SIP, DSS plate solutions, or TNX and ZPX.
#[cfg(not(wcslib_fixes))]
fn is_distortion_keyword(key: &str) -> bool {
    const PREFIXES: [&str; 14] = [
        "CPDIS", "CQDIS", "CPERR", "CQERR", "DP", "DQ", "A_", "B_", "AP_", "BP_", "WAT1_", "WAT2_",
        "AMDX", "AMDY",
    ];
    const KEYWORDS: [&str; 19] = [
        "A_ORDER", "B_ORDER", "AP_ORDER", "BP_ORDER", "A_DMAX", "B_DMAX", "CNPIX1", "CNPIX2",
        "PPO3", "PPO6", "XPIXELSZ", "YPIXELSZ", "PLTRAH", "PLTRAM", "PLTRAS", "PLTDECSN",
        "PLTDECD", "PLTDECM", "PLTDECS",
    ];
    KEYWORDS.contains(&key)
        || PREFIXES
            .iter()
            .any(|prefix| starts_with_number(key, prefix))
        || key.starts_with("DVERR")
}

/// Refuse lookup-table distortions, which WCSLIB does not evaluate.
fn guard_lookup_distortion(card: &[u8; CARD]) -> Result<(), Error> {
    let key = keyword(card);
    let ignored = key == "AXISCORR"
        || key.starts_with("DET2IM")
        || key.starts_with("D2IMDIS")
        || key.starts_with("D2IMERR")
        || matches!(key, "D2IMARR" | "D2IMEXT")
        || starts_with_number(key, "D2IM");
    let names_lookup = ["CPDIS", "CQDIS"]
        .iter()
        .any(|prefix| starts_with_number(key, prefix))
        && card[8..]
            .windows(7)
            .any(|text| text.eq_ignore_ascii_case(b"'lookup"));
    if ignored || names_lookup {
        return Err(Error::UnsupportedHeader("lookup-table distortions"));
    }
    Ok(())
}

/// Refuse more axes than WCSLIB supports with a clear error.
fn guard_axis_count(card: &[u8; CARD]) -> Result<(), Error> {
    let key = keyword(card);
    // SAFETY: the shim returns a constant.
    let limit = unsafe { native::wcsr_max_axes() }.unsigned_abs();
    let counts_axes = key == "NAXIS"
        || key
            .strip_prefix("WCSAXES")
            .is_some_and(|suffix| suffix.len() <= 1);
    let too_many = counts_axes && integer_value(card).is_some_and(|count| count > limit.into())
        || axis_numbers(key)
            .into_iter()
            .flatten()
            .any(|axis| axis > limit);
    if too_many {
        return Err(Error::UnsupportedHeader("more axes than WCSLIB supports"));
    }
    Ok(())
}

/// Pixel and world axis numbers of up to two digits in an image WCS keyword.
fn axis_numbers(key: &str) -> [Option<u32>; 2] {
    const MATRICES: [&str; 2] = ["PC", "CD"];
    const OTHERS: [&str; 19] = [
        "CRPIX", "CDELT", "CRVAL", "CUNIT", "CTYPE", "CROTA", "CNAME", "CRDER", "CSYER", "CZPHS",
        "CPERI", "PV", "PS", "CPDIS", "CQDIS", "CPERR", "CQERR", "DP", "DQ",
    ];
    let number = |text: &str| {
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        text[..digits].parse().ok().filter(|_| digits <= 2)
    };
    let matrix = MATRICES.iter().find_map(|root| key.strip_prefix(root));
    if let Some((row, column)) = matrix.and_then(|suffix| suffix.split_once('_')) {
        return [number(row), number(column)];
    }
    let suffix = OTHERS.iter().find_map(|root| key.strip_prefix(root));
    [suffix.and_then(number), None]
}

/// The value of a card if it is an integer, saturated to the range of `i64`.
fn integer_value(card: &[u8; CARD]) -> Option<i64> {
    let value = plain_value(card)?;
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(value.parse().unwrap_or(if value.starts_with('-') {
        i64::MIN
    } else {
        i64::MAX
    }))
}

/// Refuse velocity codes outside the AIPS convention.
fn guard_velref(card: &[u8; CARD]) -> Result<(), Error> {
    let is_key = keyword(card)
        .strip_prefix("VELREF")
        .is_some_and(|suffix| suffix.len() <= 1);
    let valid = |value| i32::try_from(value).is_ok_and(is_velref);
    if is_key && integer_value(card).is_some_and(|value| !valid(value)) {
        return Err(Error::UnsupportedHeader(
            "VELREF outside the AIPS convention",
        ));
    }
    Ok(())
}

/// Whether `VELREF` is a reference frame of the AIPS convention, with or
/// without the 256 that marks a radio velocity.
pub(crate) fn is_velref(value: i32) -> bool {
    matches!(value, 0..=7 | 256..=263)
}

pub(crate) fn starts_with_number(key: &str, prefix: &str) -> bool {
    key.strip_prefix(prefix)
        .is_some_and(|suffix| suffix.starts_with(|c: char| c.is_ascii_digit()))
}

mod native {
    use std::ffi::{c_char, c_int, c_void};

    /// Status of the shim if it could not allocate.
    pub const NO_MEMORY: c_int = -1;

    unsafe extern "C" {
        pub fn wcsr_max_axes() -> c_int;
        pub fn wcsr_relax_strict() -> c_int;
        #[cfg(not(wcslib_fixes))]
        pub fn wcsr_relax_accepts_projp(relax: c_int) -> c_int;
        pub fn wcsr_parse(
            header: *mut c_char,
            count: c_int,
            relax: c_int,
            ctrl: c_int,
            rejected: *mut c_int,
            output: *mut *mut c_void,
        ) -> c_int;
        pub fn wcsr_get_alt(wcs: *const c_void) -> c_int;
        pub fn wcsr_list_count(list: *const c_void) -> c_int;
        pub fn wcsr_list_get(list: *mut c_void, index: c_int) -> *mut c_void;
        pub fn wcsr_list_free(list: *mut c_void);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(text: &str) -> [u8; CARD] {
        let mut card = [b' '; CARD];
        card[..text.len()].copy_from_slice(text.as_bytes());
        card
    }

    fn strict() -> c_int {
        // SAFETY: the shim returns a constant.
        unsafe { native::wcsr_relax_strict() }
    }

    #[test]
    fn relaxed_parsing_passes_the_same_validation() {
        // WCSHDR_all of wcshdr.h.
        const ALL: c_int = 0x000F_FFFF;
        let cards = [card("CTYPE1  = 'LINEAR'"), card("PROJP1  = 1.0")];
        let parsed = parse(&cards, ALL, 0);
        #[cfg(not(wcslib_fixes))]
        assert_eq!(
            parsed.err(),
            Some(Error::UnsupportedHeader("PROJPn parameters"))
        );
        #[cfg(wcslib_fixes)]
        assert_eq!(parsed.unwrap().len(), 1);
        assert_eq!(parse(&cards, strict(), 0).unwrap().rejected, 1);
    }

    #[test]
    fn parser_reports_rejected_cards_as_text() {
        let cards = [card("CTYPE1  = 'LINEAR'"), card("CRPIX1  = 'x'")];
        // A negative control value edits the copy of the header.
        for ctrl in [2, -2] {
            let parsed = parse(&cards, strict(), ctrl).unwrap();
            assert_eq!((parsed.len(), parsed.rejected), (1, 1));
            assert!(parsed.messages.contains("CRPIX1"), "{}", parsed.messages);
        }
    }
}

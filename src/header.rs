//! The calls of WCSLIB's header parsers. Wraps `wcspih` and `wcsbth` of `wcshdr.h`.

use std::ffi::{c_char, c_int, c_void};
use std::ptr::{self, NonNull};

use crate::error::Error;
use crate::ffi::{self, ShimError};
use crate::header_parse::{Alternate, ParseFlags, RejectedCard};
use crate::params::{WcsParams, slice};
use crate::wcs::Wcs;

/// Number of characters in a FITS header card.
const CARD: usize = 80;

macro_rules! header_constructors {
    ($read:path) => {
        /// Read the primary WCS from contiguous 80-byte FITS header cards.
        ///
        /// Supply the header alone, without a trailing NUL. Space padding
        /// after the `END` card is accepted.
        ///
        /// # Errors
        ///
        /// Returns [`Error::TruncatedCard`] for an incomplete final card, or
        /// an error of [`Self::from_fits_cards`].
        #[doc(alias = "wcspih")]
        pub fn from_header_bytes(bytes: &[u8]) -> Result<Self, Error> {
            Self::from_fits_cards($crate::header::split_cards(bytes)?)
        }

        /// Read the primary WCS from FITS header cards. Wraps `wcspih`.
        ///
        /// Cards are printable ASCII, padded with spaces. An `END` card is
        /// optional.
        ///
        /// WCSLIB reads all representations in the header by the FITS
        /// standard, including deprecated keywords such as `CROTAn` and
        /// `EPOCH`. A WCS card that is not standard or invalid is an error,
        /// even if it belongs to another representation. Use
        /// [`WcsHeader`](crate::header_parse::WcsHeader) for alternate
        /// representations, for stricter or more relaxed rules, and to see
        /// which cards are rejected.
        ///
        /// # Errors
        ///
        /// Returns an error for malformed or rejected cards, a header
        /// without a primary WCS, features that this crate does not support,
        /// or a failure in WCSLIB.
        #[doc(alias = "wcspih")]
        pub fn from_fits_cards(cards: &[[u8; 80]]) -> Result<Self, Error> {
            $read(cards)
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

/// The `ctrl` argument of the parsers to report each rejected card.
const REPORT: c_int = 2;

/// The `ctrl` argument of the parsers to report each rejected card, and to
/// remove accepted and rejected ones.
pub(crate) const REPORT_AND_REMOVE: c_int = -2;

/// Split WCSLIB's report, which has the card and then the reason on a line of
/// its own: `  Rejected (1), axis number must exceed 0.`
pub(crate) fn rejected_cards(messages: &str) -> Vec<RejectedCard> {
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

fn read_params(cards: &[[u8; CARD]]) -> Result<WcsParams, Error> {
    let flags = ParseFlags::REJECT.native();
    let parsed = parse(cards, flags, 0)?;
    if parsed.rejected != 0 {
        // Parse again for the reasons.
        let mut rejected = rejected_cards(&parse(cards, flags, REPORT)?.messages);
        if rejected.is_empty() {
            return Err(Error::Allocation);
        }
        return Err(Error::RejectedWcsCards {
            count: parsed.rejected,
            first: rejected.swap_remove(0),
        });
    }
    let primary = (0..parsed.len())
        .find(|&index| parsed.alternate(index) == Alternate::PRIMARY)
        .ok_or(Error::NoPrimaryWcs)?;
    parsed.params(primary)
}

fn read_wcs(cards: &[[u8; CARD]]) -> Result<Wcs, Error> {
    read_params(cards)?.set()
}

pub(crate) fn check_key(key: char) -> Result<(), Error> {
    Alternate::try_from(key).map(|_| ())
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
    count: usize,
    /// Number of WCS cards that WCSLIB rejected.
    pub(crate) rejected: u32,
    /// What WCSLIB reported, for a nonzero `ctrl`.
    pub(crate) messages: String,
    /// The cards that are left if WCSLIB removes the WCS cards, for a
    /// negative `ctrl`.
    pub(crate) remaining: Vec<[u8; CARD]>,
}

// SAFETY: the value owns its list, which has no tie to a thread.
unsafe impl Send for ParsedHeader {}

impl ParsedHeader {
    /// Number of representations.
    pub(crate) fn len(&self) -> usize {
        self.count
    }

    fn as_ptr(&self, index: usize) -> *const c_void {
        assert!(index < self.count, "index of a parsed WCS");
        // SAFETY: self owns the list and index is below its length.
        unsafe { native::wcsr_list_get(self.list.as_ptr(), index as c_int) }
    }

    /// The `struct wcsprm` of one representation, owned by this list.
    ///
    /// Lookup tables have to be filled here, because WCSLIB does not copy the
    /// table descriptors.
    #[allow(dead_code, reason = "for the module that reads lookup tables")]
    pub(crate) fn as_mut_ptr(&mut self, index: usize) -> *mut c_void {
        self.as_ptr(index).cast_mut()
    }

    /// Copy one representation out of the list.
    pub(crate) fn params(&self, index: usize) -> Result<WcsParams, Error> {
        // SAFETY: the element is initialized and lives in the list.
        unsafe { WcsParams::copy_from_ptr(self.as_ptr(index)) }
    }

    pub(crate) fn alternate(&self, index: usize) -> Alternate {
        // SAFETY: the element is initialized and lives in the list.
        let key = unsafe { native::wcsr_get_alt(self.as_ptr(index)) };
        u8::try_from(key)
            .ok()
            .and_then(|key| Alternate::try_from(char::from(key)).ok())
            .unwrap_or_default()
    }

    /// Column number of an image array in a table, otherwise 0.
    pub(crate) fn array_column(&self, index: usize) -> usize {
        // SAFETY: the element is initialized and lives in the list.
        let column = unsafe { native::wcsr_get_colnum(self.as_ptr(index)) };
        usize::try_from(column).unwrap_or(0)
    }

    /// Column numbers of the axes of a pixel list, otherwise empty.
    pub(crate) fn pixel_list_columns(&self, index: usize) -> Vec<usize> {
        let wcs = self.as_ptr(index);
        // SAFETY: the element is initialized and lives in the list, and the
        // member is null or holds one number per axis.
        let columns = unsafe {
            let naxis = usize::try_from(native::wcsr_get_naxis(wcs)).unwrap_or(0);
            slice(native::wcsr_get_colax(wcs), naxis)
        };
        columns
            .iter()
            .filter_map(|&column| usize::try_from(column).ok().filter(|&column| column > 0))
            .collect()
    }

    /// Whether the only representation is the linear one that `wcspih` makes
    /// up for a header with `NAXIS` and without WCS cards.
    ///
    /// WCSLIB marks it with a name. A header can have this name only through
    /// a `WCSNAME` card, but then the representation is not made up.
    fn is_made_up(&self, cards: &[[u8; CARD]]) -> bool {
        self.count == 1
            && !cards.iter().any(|card| keyword(card) == "WCSNAME")
            && self
                .params(0)
                .is_ok_and(|params| params.wcsname() == "DEFAULTS")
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
    let mut parsed = run(
        "wcspih",
        cards,
        relax,
        ctrl,
        |header, count, rejected, list| {
            // SAFETY: count describes the writable cards, which have room for a
            // terminator. The outputs refer to local values of the caller.
            unsafe { native::wcsr_parse(header, count, relax, ctrl, rejected, list) }
        },
    )?;
    if parsed.is_made_up(cards) {
        parsed.count = 0;
    }
    Ok(parsed)
}

/// Parse the header of a binary table with WCSLIB.
///
/// `relax`, `ctrl`, `types` and `columns` are the arguments of `wcsbth`,
/// where `columns` starts with the count.
pub(crate) fn parse_table(
    cards: &[[u8; CARD]],
    relax: c_int,
    ctrl: c_int,
    types: c_int,
    mut columns: Option<Vec<c_int>>,
) -> Result<ParsedHeader, Error> {
    ffi::init()?;
    if cfg!(not(wcslib_fixes)) {
        return Err(Error::UnsupportedHeader("binary table headers"));
    }
    let cards = check_cards(cards)?;
    let columns = columns.as_mut().map_or(ptr::null_mut(), |columns| {
        debug_assert_eq!(columns[0].unsigned_abs() as usize + 1, columns.len());
        columns.as_mut_ptr()
    });
    run(
        "wcsbth",
        cards,
        relax,
        ctrl,
        |header, count, rejected, list| {
            // SAFETY: as in parse, and columns is null or starts with its length.
            unsafe {
                native::wcsr_parse_table(header, count, relax, ctrl, types, columns, rejected, list)
            }
        },
    )
}

/// Guard the cards, call a parser with its header, card count and outputs, and
/// take over the results.
fn run(
    function: &'static str,
    cards: &[[u8; CARD]],
    relax: c_int,
    ctrl: c_int,
    parser: impl Fn(*mut c_char, c_int, &mut c_int, &mut *mut c_void) -> c_int,
) -> Result<ParsedHeader, Error> {
    guard_cards(cards, relax)?;
    let count = cards.len() as c_int;
    // The parsers can edit the header and append a NUL. Keep the caller's
    // cards unchanged.
    let mut header = Vec::with_capacity(cards.len() + 1);
    header.extend_from_slice(cards);
    header.push([0; CARD]);
    let mut rejected = 0;
    let mut list = ptr::null_mut();
    let mut call = || {
        parser(
            header.as_mut_ptr().cast::<c_char>(),
            count,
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
        0 => (),
        native::NO_MEMORY => return Err(Error::Allocation),
        _ => return Err(ffi::wcshdr_error(function, status, ShimError::new())),
    }
    let list = NonNull::new(list).ok_or(Error::Allocation)?;
    // SAFETY: the list was just returned by the shim.
    let count = unsafe { native::wcsr_list_count(list.as_ptr()) };
    if ctrl < 0 {
        let end = header.iter().position(|card| card[0] == 0);
        header.truncate(end.unwrap_or(header.len()));
    } else {
        header.clear();
    }
    Ok(ParsedHeader {
        list,
        count: usize::try_from(count).unwrap_or(0),
        rejected: rejected.unsigned_abs(),
        messages,
        remaining: header,
    })
}

/// Check the FITS card format and return the cards up to and including `END`.
pub(crate) fn check_cards(cards: &[[u8; CARD]]) -> Result<&[[u8; CARD]], Error> {
    check_characters(cards)?;
    for (index, card) in cards.iter().enumerate() {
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

/// Check the number of cards and that they are printable ASCII.
pub(crate) fn check_characters(cards: &[[u8; CARD]]) -> Result<(), Error> {
    if cards.is_empty() {
        return Err(Error::EmptyHeader);
    }
    if cards.len() > (c_int::MAX as usize) / CARD {
        return Err(Error::HeaderTooLarge);
    }
    match cards
        .iter()
        .position(|card| card.iter().any(|byte| !(b' '..=b'~').contains(byte)))
    {
        Some(index) => Err(Error::InvalidCard(index)),
        None => Ok(()),
    }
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
            .is_some_and(|suffix| suffix.len() <= 1)
        || starts_with_number(key, "WCAX");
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

/// Pixel and world axis numbers in an image WCS keyword. Keywords with two
/// numbers can have leading zeros, which [`ParseFlags`] accepts.
fn axis_numbers(key: &str) -> [Option<u32>; 2] {
    const MATRICES: [&str; 2] = ["PC", "CD"];
    const OTHERS: [&str; 19] = [
        "CRPIX", "CDELT", "CRVAL", "CUNIT", "CTYPE", "CROTA", "CNAME", "CRDER", "CSYER", "CZPHS",
        "CPERI", "PV", "PS", "CPDIS", "CQDIS", "CPERR", "CQERR", "DP", "DQ",
    ];
    let number = |text: &str| {
        let digits = text.bytes().take_while(u8::is_ascii_digit).count();
        text[..digits].parse().ok()
    };
    if let Some(suffix) = MATRICES.iter().find_map(|root| key.strip_prefix(root)) {
        return match suffix.split_once('_') {
            Some((row, column)) => [number(row), number(column)],
            // The early form with three digits for each, as in PC001002.
            None if suffix.len() == 6 => [number(&suffix[..3]), number(&suffix[3..])],
            None => [None, None],
        };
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
        pub fn wcsr_parse_table(
            header: *mut c_char,
            count: c_int,
            relax: c_int,
            ctrl: c_int,
            types: c_int,
            columns: *mut c_int,
            rejected: *mut c_int,
            output: *mut *mut c_void,
        ) -> c_int;
        pub fn wcsr_get_colnum(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_colax(wcs: *const c_void) -> *const c_int;
        pub fn wcsr_get_naxis(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_alt(wcs: *const c_void) -> c_int;
        pub fn wcsr_list_count(list: *const c_void) -> c_int;
        pub fn wcsr_list_get(list: *mut c_void, index: c_int) -> *mut c_void;
        pub fn wcsr_list_free(list: *mut c_void);
    }
}

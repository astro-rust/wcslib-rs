//! Keyword records of any FITS header. Wraps `fitshdr.h`.

use std::ffi::{c_char, c_int, c_longlong, c_uint, c_void};
use std::ptr::{self, NonNull};

use crate::error::Error;
use crate::ffi::{self, ShimError, str_from_field};

use super::parser::check_characters;

/// The value of a keyword.
#[derive(Debug, Clone, PartialEq)]
pub enum FitsValue {
    /// `T` or `F`.
    Logical(bool),
    /// An integer.
    Integer(i64),
    /// The sign and decimal digits of an integer outside the range of `i64`.
    LongInteger(String),
    /// A floating-point number.
    Float(f64),
    /// A complex number as real and imaginary part.
    Complex(f64, f64),
    /// A string without trailing spaces. One space if it has only spaces.
    Text(String),
}

/// What is wrong with the syntax of a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RecordDefect {
    /// Invalid characters in the keyword.
    #[doc(alias = "FITSHDR_KEYWORD")]
    Keyword,
    /// Invalid value.
    #[doc(alias = "FITSHDR_KEYVALUE")]
    Value,
    /// Invalid comment, or a value that is not what it seems.
    #[doc(alias = "FITSHDR_COMMENT")]
    Comment,
    /// Invalid card, such as `END` with other text.
    #[doc(alias = "FITSHDR_KEYREC")]
    Record,
    /// A card after the `END` card.
    #[doc(alias = "FITSHDR_TRAILER")]
    AfterEnd,
}

/// Keyword, value and comment of a FITS header card.
#[derive(Debug, Clone, PartialEq)]
#[doc(alias = "fitskey")]
#[non_exhaustive]
pub struct FitsRecord {
    /// The keyword without trailing spaces, at most 8 characters.
    pub keyword: String,
    /// The value, if the record has a valid one.
    pub value: Option<FitsValue>,
    /// The unit at the start of the comment, without its brackets.
    pub unit: Option<String>,
    /// The comment without the unit. The whole card if the value or the
    /// comment is invalid.
    pub comment: String,
    /// Errors in the syntax. Empty for a valid record.
    pub defects: Vec<RecordDefect>,
}

/// Parse all cards of a FITS header. Wraps `fitshdr`.
///
/// Useful for the keywords that are not about coordinates, for example those
/// of [`WcsHeader::other_cards`](super::WcsHeader::other_cards). A string that
/// continues on `CONTINUE` cards becomes one record. Otherwise there is one
/// record per card, including blank ones and `COMMENT`.
///
/// ```
/// use wcslib_rust::header::{FitsValue, fits_records};
///
/// # fn main() -> Result<(), wcslib_rust::Error> {
/// let bytes = format!("{:80}{:80}", "EXPTIME = 12.5 / [s] Exposure", "OBSERVER= 'O''Hara'");
/// let records = fits_records(bytes.as_bytes().as_chunks().0)?;
/// assert_eq!(records[0].keyword, "EXPTIME");
/// assert_eq!(records[0].value, Some(FitsValue::Float(12.5)));
/// assert_eq!(records[0].unit.as_deref(), Some("s"));
/// assert_eq!(records[0].comment, "Exposure");
/// assert_eq!(records[1].value, Some(FitsValue::Text("O'Hara".into())));
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns an error for cards that are not printable ASCII, or a failure in
/// WCSLIB. Syntax errors are reported
/// as [`FitsRecord::defects`].
#[doc(alias = "fitshdr")]
pub fn fits_records(cards: &[[u8; 80]]) -> Result<Vec<FitsRecord>, Error> {
    ffi::init()?;
    check_characters(cards)?;
    let count = cards.len() as c_int;
    let mut list = ptr::null_mut();
    // SAFETY: count fits in c_int and describes the cards, list is a local
    // value.
    let status = unsafe { native::wcsr_records_parse(cards.as_ptr().cast(), count, &mut list) };
    let keys = NonNull::new(list).map(Keys);
    if status != 0 {
        // SAFETY: the shim accepts any status and returns a static string.
        let (kind, text) = unsafe {
            (
                crate::error::ErrorKind::from_shim(native::wcsr_records_kind(status)),
                ffi::status_text(native::wcsr_records_text(status)),
            )
        };
        return Err(ShimError::new()
            .into_library_error("fitshdr", kind, status, &text)
            .into());
    }
    let keys = keys.ok_or(Error::Allocation)?;
    let mut records: Vec<FitsRecord> = Vec::with_capacity(cards.len());
    for index in 0..count {
        let mut native = NativeRecord::new();
        // SAFETY: fitshdr allocated count keys, native is a local value.
        if unsafe { native::wcsr_records_get(keys.0.as_ptr(), index, &mut native) } == 0 {
            break;
        }
        let record = native.record();
        if native.kind > CONTINUED
            && let Some(first) = records.last_mut()
        {
            first.extend(record);
        } else {
            records.push(record);
        }
    }
    Ok(records)
}

impl FitsRecord {
    /// Append a record that continues the string of this one.
    fn extend(&mut self, next: Self) {
        if let (Some(FitsValue::Text(text)), Some(FitsValue::Text(more))) =
            (&mut self.value, next.value)
        {
            text.push_str(&more);
        }
        if next.defects.is_empty() && !next.comment.is_empty() {
            if !self.comment.is_empty() {
                self.comment.push(' ');
            }
            self.comment.push_str(&next.comment);
        }
        for defect in next.defects {
            if !self.defects.contains(&defect) {
                self.defects.push(defect);
            }
        }
    }
}

/// Type number of the first card of a continued string. Those of the next
/// cards are larger.
const CONTINUED: c_int = 18;

/// The array of keys from `fitshdr`.
struct Keys(NonNull<c_void>);

impl Drop for Keys {
    fn drop(&mut self) {
        // SAFETY: fitshdr allocated the array, and self is its only owner.
        unsafe { native::wcsr_records_free(self.0.as_ptr()) }
    }
}

/// Mirrors `struct wcsr_record` in `shim/header.c`.
#[repr(C)]
struct NativeRecord {
    kind: c_int,
    defects: c_uint,
    unit_length: c_int,
    keyword: [c_char; 12],
    integer: c_longlong,
    number: [f64; 2],
    text: [c_char; 80],
    comment: [c_char; 88],
}

impl NativeRecord {
    fn new() -> Self {
        Self {
            kind: 0,
            defects: 0,
            unit_length: 0,
            keyword: [0; 12],
            integer: 0,
            number: [0.0; 2],
            text: [0; 80],
            comment: [0; 88],
        }
    }

    fn record(&self) -> FitsRecord {
        // A negative type marks a value that is part of something invalid.
        let invalid = self.defects & (1 << RecordDefect::Value as u32) != 0;
        let value = match self.kind {
            _ if invalid => None,
            1 => Some(FitsValue::Logical(self.integer != 0)),
            2 | 3 => Some(FitsValue::Integer(self.integer)),
            4 => Some(FitsValue::LongInteger(
                str_from_field(&self.text).to_owned(),
            )),
            5 => Some(FitsValue::Float(self.number[0])),
            6 | 7 => Some(FitsValue::Complex(self.number[0], self.number[1])),
            // Trailing spaces can matter in a string that continues.
            kind if kind > 0 && kind % 10 == 8 => {
                let text = self.text.iter().take_while(|&&byte| byte != 0);
                Some(FitsValue::Text(
                    text.map(|&byte| char::from(byte as u8)).collect(),
                ))
            }
            _ => None,
        };
        let comment = str_from_field(&self.comment);
        let unit_length = usize::try_from(self.unit_length).unwrap_or(0);
        let (unit, comment) = comment
            .split_at_checked(unit_length)
            .unwrap_or(("", comment));
        let unit = unit
            .strip_prefix('[')
            .and_then(|unit| unit.strip_suffix(']'));
        // In the order of the bits set by the shim.
        let defects = [
            RecordDefect::Keyword,
            RecordDefect::Value,
            RecordDefect::Comment,
            RecordDefect::Record,
            RecordDefect::AfterEnd,
        ];
        FitsRecord {
            keyword: str_from_field(&self.keyword).to_owned(),
            value,
            unit: unit.map(str::to_owned),
            comment: if unit.is_some() {
                comment.trim_start()
            } else {
                comment
            }
            .to_owned(),
            defects: defects
                .into_iter()
                .enumerate()
                .filter(|(bit, _)| self.defects & (1 << bit) != 0)
                .map(|(_, defect)| defect)
                .collect(),
        }
    }
}

mod native {
    use std::ffi::{c_char, c_int, c_void};

    use super::NativeRecord;

    unsafe extern "C" {
        pub fn wcsr_records_parse(
            header: *const c_char,
            count: c_int,
            keys: *mut *mut c_void,
        ) -> c_int;
        pub fn wcsr_records_get(
            keys: *const c_void,
            index: c_int,
            output: *mut NativeRecord,
        ) -> c_int;
        pub fn wcsr_records_free(keys: *mut c_void);
        pub fn wcsr_records_kind(status: c_int) -> c_int;
        pub fn wcsr_records_text(status: c_int) -> *const c_char;
    }
}

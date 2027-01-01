//! Helpers shared by the modules that call the C shim.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use crate::error::{Error, ErrorKind, LibraryError};

/// Size of the character arrays in WCSLIB's structs, terminator included.
pub(crate) const FIELD: usize = 72;

/// Longest keyvalue that fits on a FITS card, and in a [`FIELD`].
const MAX_TEXT: usize = 68;

/// Prepare WCSLIB. Every constructor calls this first.
///
/// Enables WCSLIB's error messages and checks the version of the library
/// that is loaded, which can differ from the one found at build time.
pub(crate) fn init() -> Result<(), Error> {
    static SUPPORTED: OnceLock<Result<(), Error>> = OnceLock::new();
    SUPPORTED
        .get_or_init(|| {
            let [major, minor, patch] = version();
            if (major, minor) < (8, 10) {
                return Err(Error::UnsupportedLibraryVersion {
                    major,
                    minor,
                    patch,
                });
            }
            // SAFETY: the call sets a flag inside WCSLIB, once and synchronized.
            unsafe { native::wcsr_init() };
            Ok(())
        })
        .clone()
}

/// Hold the lock for calls that write through `wcsprintf`.
///
/// A system library may be built without thread-local storage, so its print
/// buffer can be shared by all threads.
pub(crate) fn capture_lock() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Run `call` and return its result with all text it printed through
/// `wcsprintf`. Takes the capture lock, so calls must not be nested, and
/// `call` must not panic.
pub(crate) fn capture<R, F: FnOnce() -> R>(call: F) -> Result<(R, String), Error> {
    struct State<F, R> {
        call: Option<F>,
        result: Option<R>,
    }
    extern "C" fn run<R, F: FnOnce() -> R>(data: *mut c_void) {
        // SAFETY: data is the state below, borrowed for this call alone.
        let state = unsafe { &mut *data.cast::<State<F, R>>() };
        state.result = state.call.take().map(|call| call());
    }

    let mut state = State {
        call: Some(call),
        result: None,
    };
    let _lock = capture_lock();
    // SAFETY: the lock gives exclusive use of the print buffer, and run gets
    // the state type it expects.
    let text = unsafe { native::wcsr_capture(run::<R, F>, (&raw mut state).cast()) };
    if text.is_null() {
        return Err(Error::Allocation);
    }
    // SAFETY: the shim returned an owned, NUL-terminated copy.
    let output = unsafe {
        let output = CStr::from_ptr(text).to_string_lossy().into_owned();
        native::wcsr_free_text(text);
        output
    };
    let result = state.result.ok_or(Error::Allocation)?;
    Ok((result, output))
}

/// WCSLIB's printout of a struct by `print`, for the `describe` methods, and the
/// result of `print`. As [`capture`].
///
/// An error record in the struct names a C source file as the compiler saw it.
/// Keep the name without its directory, so that the text does not depend on the
/// machine that built the library.
pub(crate) fn describe<R>(print: impl FnOnce() -> R) -> Result<(R, String), Error> {
    const FILE: &str = " of file ";
    let (result, text) = capture(print)?;
    let lines = text.split('\n').map(|line| match line.rsplit_once(FILE) {
        Some((before, path)) => {
            let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
            format!("{before}{FILE}{name}")
        }
        None => line.to_owned(),
    });
    Ok((result, lines.collect::<Vec<_>>().join("\n")))
}

/// The linked WCSLIB version as major, minor and patch number.
pub(crate) fn version() -> [i32; 3] {
    let mut version = [0; 3];
    // SAFETY: the shim writes three integers.
    unsafe { native::wcsr_version(version.as_mut_ptr()) };
    version
}

/// The value of keywords that are not given.
pub(crate) fn undefined() -> f64 {
    // SAFETY: the shim returns a constant.
    unsafe { native::wcsr_undefined() }
}

/// `None` for WCSLIB's marker of a keyword that is not given.
pub(crate) fn defined(value: f64) -> Option<f64> {
    (value != undefined()).then_some(value)
}

/// Shim number of the kind of a `wcs.h` status.
pub(crate) fn wcs_kind(status: i32) -> i32 {
    // SAFETY: the shim accepts any integer.
    unsafe { native::wcsr_wcs_kind(status) }
}

/// Shim number of the kind of a `wcshdr.h` status.
pub(crate) fn wcshdr_kind(status: i32) -> i32 {
    // SAFETY: the shim accepts any integer.
    unsafe { native::wcsr_wcshdr_kind(status) }
}

/// Error of a function that returned a status of `wcs.h`.
pub(crate) fn wcs_error(function: &'static str, status: i32, error: ShimError) -> Error {
    // SAFETY: the shim returns a static string for any integer.
    let text = unsafe { status_text(native::wcsr_wcs_text(status)) };
    error
        .into_library_error(function, ErrorKind::from_wcs_status(status), status, &text)
        .into()
}

/// Error of a function that returned a status of `wcshdr.h`.
pub(crate) fn wcshdr_error(function: &'static str, status: i32, error: ShimError) -> Error {
    // SAFETY: the shim returns a static string for any integer.
    let text = unsafe { status_text(native::wcsr_wcshdr_text(status)) };
    let kind = ErrorKind::from_wcshdr_status(status);
    error
        .into_library_error(function, kind, status, &text)
        .into()
}

/// Our copy of a `struct wcserr`. Mirrors `struct wcsr_error` in `wcsr.h`.
#[repr(C)]
#[derive(Clone)]
pub(crate) struct ShimError {
    status: c_int,
    line_no: c_int,
    function: [c_char; FIELD],
    file: [c_char; FIELD],
    message: [c_char; 1024],
}

const _: () = assert!(size_of::<ShimError>() == 2 * size_of::<c_int>() + 72 + 72 + 1024);

impl ShimError {
    /// An empty record for the shim to fill.
    pub(crate) fn new() -> Self {
        Self {
            status: 0,
            line_no: 0,
            function: [0; FIELD],
            file: [0; FIELD],
            message: [0; 1024],
        }
    }

    /// Build the public error for `status` returned by `function`.
    ///
    /// The message is the one WCSLIB recorded with this status. `fallback`
    /// is the general status text, for failures without a record.
    pub(crate) fn into_library_error(
        self,
        function: &'static str,
        kind: ErrorKind,
        status: i32,
        fallback: &str,
    ) -> LibraryError {
        let recorded = string_from_field(&self.message);
        LibraryError {
            function,
            kind,
            status,
            message: if self.status == status && !recorded.is_empty() {
                recorded
            } else {
                fallback.to_owned()
            },
        }
    }
}

/// Text of a C character array up to its NUL or its end, without trailing spaces.
pub(crate) fn str_from_field(field: &[c_char]) -> &str {
    // SAFETY: c_char and u8 have the same size and alignment, and every
    // byte value is valid for both.
    let bytes = unsafe { std::slice::from_raw_parts(field.as_ptr().cast::<u8>(), field.len()) };
    let bytes = bytes.split(|&byte| byte == 0).next().unwrap_or_default();
    let text = match str::from_utf8(bytes) {
        Ok(text) => text,
        // WCSLIB writes ASCII. Keep the readable part of anything else.
        Err(error) => str::from_utf8(&bytes[..error.valid_up_to()]).unwrap_or_default(),
    };
    text.trim_end_matches(' ')
}

/// Owned copy of [`str_from_field`].
pub(crate) fn string_from_field(field: &[c_char]) -> String {
    str_from_field(field).to_owned()
}

/// NUL-padded copy of `text` for a C character array of `N` bytes. `what`
/// names the argument for the error.
///
/// # Errors
///
/// Returns [`Error::InvalidArgument`] unless `text` is printable ASCII with
/// room for the terminator and at most the 68 characters of a FITS card.
pub(crate) fn field_from_str<const N: usize>(
    what: &'static str,
    text: &str,
) -> Result<[c_char; N], Error> {
    if text.len() >= N || text.len() > MAX_TEXT {
        return Err(Error::invalid(what, "has too many characters"));
    }
    if text.bytes().any(|byte| !(b' '..=b'~').contains(&byte)) {
        return Err(Error::invalid(what, "needs printable ASCII characters"));
    }
    let mut field = [0; N];
    for (target, byte) in field.iter_mut().zip(text.bytes()) {
        *target = byte as c_char;
    }
    Ok(field)
}

/// Copy a static status text of WCSLIB.
///
/// # Safety
///
/// `text` must be null or point to a NUL-terminated string.
pub(crate) unsafe fn status_text(text: *const c_char) -> String {
    if text.is_null() {
        return "unknown WCSLIB status".to_owned();
    }
    // SAFETY: guaranteed by the caller.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

mod native {
    use std::ffi::{c_char, c_double, c_int, c_void};

    unsafe extern "C" {
        pub fn wcsr_init();
        pub fn wcsr_version(version: *mut c_int);
        pub fn wcsr_capture(call: extern "C" fn(*mut c_void), data: *mut c_void) -> *mut c_char;
        pub fn wcsr_free_text(text: *mut c_char);
        pub fn wcsr_undefined() -> c_double;
        pub fn wcsr_wcs_kind(status: c_int) -> c_int;
        pub fn wcsr_wcs_text(status: c_int) -> *const c_char;
        pub fn wcsr_wcshdr_kind(status: c_int) -> c_int;
        pub fn wcsr_wcshdr_text(status: c_int) -> *const c_char;
    }
}

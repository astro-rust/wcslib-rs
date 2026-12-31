//! Helpers shared by the modules that call the C shim.

use std::alloc::{Layout, handle_alloc_error};
use std::ffi::{CStr, c_char, c_int};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};

use crate::error::{Error, ErrorKind, LibraryError};

/// Size of the character arrays in WCSLIB's structs, terminator included.
pub(crate) const FIELD: usize = 72;

/// Enable WCSLIB's error messages. Every constructor calls this first.
pub(crate) fn init() {
    static INIT: Once = Once::new();
    // SAFETY: the call sets a flag inside WCSLIB, once and synchronized.
    INIT.call_once(|| unsafe { native::wcsr_init() });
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
/// `wcsprintf`. Takes the capture lock, so calls must not be nested.
pub(crate) fn capture<R>(call: impl FnOnce() -> R) -> (R, String) {
    let _lock = capture_lock();
    // SAFETY: the lock gives exclusive use of the print buffer.
    if unsafe { native::wcsr_capture_begin() } != 0 {
        handle_alloc_error(Layout::new::<[u8; 1024]>());
    }
    let result = call();
    // SAFETY: WCSLIB returns null or its NUL-terminated buffer, which stays
    // valid while the lock is held.
    let text = unsafe {
        let text = native::wcsr_capture_text();
        if text.is_null() {
            String::new()
        } else {
            CStr::from_ptr(text).to_string_lossy().into_owned()
        }
    };
    (result, text)
}

/// The linked WCSLIB version as major, minor and patch number.
pub(crate) fn version() -> [i32; 3] {
    let mut version = [0; 3];
    // SAFETY: the shim writes three integers.
    unsafe { native::wcsr_version(version.as_mut_ptr()) };
    version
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

/// Copy a C character array up to its NUL or its end, without trailing spaces.
pub(crate) fn string_from_field(field: &[c_char]) -> String {
    let bytes: Vec<u8> = field
        .iter()
        .take_while(|&&byte| byte != 0)
        .map(|&byte| byte as u8)
        .collect();
    String::from_utf8_lossy(&bytes).trim_end().to_owned()
}

/// NUL-padded copy of `text` for a C character array of `N` bytes.
///
/// # Errors
///
/// Returns [`Error::InvalidArgument`] unless `text` is printable ASCII with
/// room for the terminator.
pub(crate) fn field_from_str<const N: usize>(text: &str) -> Result<[c_char; N], Error> {
    if text.len() >= N {
        return Err(Error::InvalidArgument("text is too long for its keyword"));
    }
    if text.bytes().any(|byte| !(b' '..=b'~').contains(&byte)) {
        return Err(Error::InvalidArgument("text is not printable ASCII"));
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
    use std::ffi::{c_char, c_int};

    unsafe extern "C" {
        pub fn wcsr_init();
        pub fn wcsr_version(version: *mut c_int);
        pub fn wcsr_capture_begin() -> c_int;
        pub fn wcsr_capture_text() -> *const c_char;
    }
}

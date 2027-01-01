//! Logarithmic axes (`-LOG`). Wraps `log.h`.
//!
//! A logarithmic axis ([WCS Paper III](https://doi.org/10.1051/0004-6361:20053818),
//! section 3.2) has pixels of equal width in the logarithm of the coordinate:
//!
//! `world = crval * exp(x / crval)`
//!
//! Here `crval` is the `CRVAL` keyvalue, the coordinate at the reference
//! pixel, and `x = CDELT * (pixel - CRPIX)` is the intermediate world
//! coordinate. Both have the unit of the axis. `CDELT` is the pixel width at
//! the reference pixel.
//!
//! ```
//! use wcslib_rust::logarithmic;
//!
//! // An energy axis with 1 TeV at the reference pixel
//! let energy = logarithmic::intermediate_to_world(1.0, &[-1.0, 0.0, 1.0])?;
//! assert!(energy.all_valid());
//! assert_eq!(energy.values()[1], 1.0);
//! assert!((energy.values()[2] - 1f64.exp()).abs() < 1e-15);
//! # Ok::<(), wcslib_rust::Error>(())
//! ```
//!
//! Elements are invalid if the input or the result is not finite, or if WCSLIB
//! rejects them. Their value is NaN.

use std::ffi::c_int;

use crate::coordinates::{Coordinates, Status};
use crate::error::{Error, ErrorKind};
use crate::ffi::{self, ShimError};
use crate::spectral::{invalidate_on_error, transform};

/// Convert intermediate world coordinates to coordinates on a logarithmic axis.
///
/// Wraps `logx2s`.
///
/// # Errors
///
/// Returns [`Error::Library`] with [`ErrorKind::InvalidParameter`] unless
/// `crval` is positive, and [`Error::InvalidArgument`] if it is not finite.
#[doc(alias = "logx2s")]
pub fn intermediate_to_world(crval: f64, intermediate: &[f64]) -> Result<Coordinates, Error> {
    let mut output = Coordinates::new(intermediate.len(), 1);
    let (values, status) = output.slices();
    intermediate_to_world_into(crval, intermediate, values, status)?;
    Ok(output)
}

/// Like [`intermediate_to_world`], but write into the caller's slices.
///
/// # Errors
///
/// As [`intermediate_to_world`], and [`Error::InvalidArgument`] if the slices
/// differ in length. After an error the output holds NaN and every status is invalid.
pub fn intermediate_to_world_into(
    crval: f64,
    intermediate: &[f64],
    world: &mut [f64],
    status: &mut [Status],
) -> Result<(), Error> {
    run(
        "logx2s",
        native::wcsr_logx2s,
        crval,
        intermediate,
        world,
        status,
    )
}

/// Convert coordinates on a logarithmic axis to intermediate world coordinates.
///
/// Wraps `logs2x`. World coordinates that are not positive are invalid.
///
/// # Errors
///
/// As [`intermediate_to_world`].
#[doc(alias = "logs2x")]
pub fn world_to_intermediate(crval: f64, world: &[f64]) -> Result<Coordinates, Error> {
    let mut output = Coordinates::new(world.len(), 1);
    let (values, status) = output.slices();
    world_to_intermediate_into(crval, world, values, status)?;
    Ok(output)
}

/// Like [`world_to_intermediate`], but write into the caller's slices.
///
/// # Errors
///
/// As [`world_to_intermediate`], and [`Error::InvalidArgument`] if the slices
/// differ in length. After an error the output holds NaN and every status is invalid.
pub fn world_to_intermediate_into(
    crval: f64,
    world: &[f64],
    intermediate: &mut [f64],
    status: &mut [Status],
) -> Result<(), Error> {
    run(
        "logs2x",
        native::wcsr_logs2x,
        crval,
        world,
        intermediate,
        status,
    )
}

fn run(
    function: &'static str,
    function_ptr: native::Transform,
    crval: f64,
    input: &[f64],
    output: &mut [f64],
    status: &mut [Status],
) -> Result<(), Error> {
    let call = |input: &[f64], output: &mut [f64], stat: &mut [u32]| {
        // SAFETY: the three slices have the same length, which fits a c_int.
        let result = unsafe {
            function_ptr(
                crval,
                input.len() as c_int,
                input.as_ptr(),
                output.as_mut_ptr(),
                stat.as_mut_ptr().cast(),
            )
        };
        if result == 0 {
            return Ok(());
        }
        // SAFETY: the shim accepts any status and returns a static text.
        let (kind, text) = unsafe {
            (
                ErrorKind::from_shim(native::wcsr_log_kind(result)),
                ffi::status_text(native::wcsr_log_text(result)),
            )
        };
        Err(ShimError::new()
            .into_library_error(function, kind, result, &text)
            .into())
    };
    invalidate_on_error(output, status, |output, status| {
        ffi::init()?;
        if !crval.is_finite() {
            return Err(Error::InvalidArgument("the reference value is not finite"));
        }
        transform(input, output, status, call)
    })
}

mod native {
    use std::ffi::{c_char, c_double, c_int};

    pub type Transform = unsafe extern "C" fn(
        crval: c_double,
        count: c_int,
        input: *const c_double,
        output: *mut c_double,
        stat: *mut c_int,
    ) -> c_int;

    unsafe extern "C" {
        pub fn wcsr_log_text(status: c_int) -> *const c_char;
        pub fn wcsr_log_kind(status: c_int) -> c_int;
        pub fn wcsr_logx2s(
            crval: c_double,
            count: c_int,
            x: *const c_double,
            logc: *mut c_double,
            stat: *mut c_int,
        ) -> c_int;
        pub fn wcsr_logs2x(
            crval: c_double,
            count: c_int,
            logc: *const c_double,
            x: *mut c_double,
            stat: *mut c_int,
        ) -> c_int;
    }
}

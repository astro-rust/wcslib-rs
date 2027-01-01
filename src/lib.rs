// The README is the front page of the documentation. Its links lead to docs.rs.
// The first definition of a link counts, so that these replace them here.
//! [`CelestialWcs`]: CelestialWcs
//! [`Wcs`]: Wcs
//! [`Wcs::builder`]: Wcs::builder
//! [`WcsParams`]: WcsParams
//! [`into_wcs`]: WcsParams::into_wcs
//! [`WcsHeader`]: header::WcsHeader
//! [`PixelOrigin`]: PixelOrigin
//! [`Coordinates`]: Coordinates
//! [`Points`]: Points
//! [`Status`]: Status
//! [`AxisSelector`]: AxisSelector
//! [`Error`]: enum@Error
//! [`Distortion`]: distortion::Distortion
//! [`Linear`]: linear::Linear
//! [`Projection`]: projection::Projection
//! [`Celestial`]: celestial::Celestial
//! [`Spectral`]: spectral::Spectral
//! [`Tabular`]: tabular::Tabular
//! [`Wcs::pixel_to_world_steps`]: Wcs::pixel_to_world_steps
//! [`cunit`]: WcsParams::cunit
//! [`library()`]: library()
//! [`image`]: mod@image
//! [`logarithmic`]: mod@logarithmic
//! [guide]: mod@guide
//! [`from_header_bytes_lenient`]: CelestialWcs::from_header_bytes_lenient
//! [wrapped]: guide#what-is-wrapped
#![doc = include_str!("../README.md")]
#![warn(missing_docs, clippy::pedantic)]
#![warn(clippy::undocumented_unsafe_blocks, clippy::unnecessary_safety_comment)]
#![allow(
    clippy::borrow_as_ptr,
    reason = "a borrow that becomes a pointer argument lives until the end of the call"
)]
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "counts and indices are checked before they become a number of C"
)]
#![allow(
    clippy::similar_names,
    reason = "`axis` and `axes` are the right words"
)]
#![allow(
    clippy::float_cmp,
    reason = "exact values mark a keyword that is not given and a neutral element"
)]

// Keep the native provider's WCSLIB link in the final library.
extern crate wcslib_src as _;

mod alternate;
mod builder;
mod celestial_wcs;
mod ffi;
mod flags;
mod params;
mod wcs;

pub mod axis;
#[doc(alias = "cel")]
pub mod celestial;
#[doc(alias = "wcscompare")]
pub mod compare;
pub mod coordinates;
#[doc(alias = "dis")]
pub mod distortion;
#[doc(alias = "wcserr")]
pub mod error;
#[doc(alias = "wcsfix")]
pub mod fix;
pub mod guide;
#[doc(alias = "wcshdr")]
#[doc(alias = "fitshdr")]
pub mod header;
pub mod image;
pub mod keywords;
#[doc(alias = "lin")]
pub mod linear;
#[doc(alias = "log")]
pub mod logarithmic;
pub mod mixed;
#[doc(alias = "prj")]
pub mod projection;
#[doc(alias = "spc")]
#[doc(alias = "spx")]
pub mod spectral;
#[doc(alias = "sph")]
pub mod sphere;
#[doc(alias = "tab")]
pub mod tabular;
#[doc(alias = "wcsunits")]
pub mod units;

#[doc(inline)]
pub use alternate::Alternate;
#[doc(inline)]
pub use axis::{Axis, AxisSelector};
#[doc(inline)]
pub use builder::WcsBuilder;
#[doc(inline)]
pub use celestial_wcs::CelestialWcs;
#[doc(inline)]
pub use coordinates::{Coordinates, PixelOrigin, Points, Status};
#[doc(inline)]
pub use error::Error;
#[doc(inline)]
pub use params::WcsParams;
#[doc(inline)]
pub use wcs::Wcs;

/// The WCSLIB that this crate uses, see [`library`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Library {
    /// Major, minor and patch number.
    pub version: (u32, u32, u32),
    /// Whether it is the one built with this crate, with the fixes listed in
    /// its `FIXES.md`. Otherwise it was installed on the system.
    pub bundled: bool,
}

/// The version and origin of the linked WCSLIB. Wraps `wcslib_version`.
///
/// ```
/// let library = wcslib_rust::library();
/// assert!(library.version >= (8, 10, 0));
/// ```
#[doc(alias = "wcslib_version")]
pub fn library() -> Library {
    let [major, minor, patch] = ffi::version().map(i32::unsigned_abs);
    Library {
        version: (major, minor, patch),
        bundled: cfg!(wcslib_bundled),
    }
}

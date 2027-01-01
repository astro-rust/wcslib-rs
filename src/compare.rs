//! Comparison of two WCS. Wraps `wcscompare` of `wcs.h`.
//!
//! [`Wcs::compare`] does the work. This module holds its options.

use std::ffi::c_int;

use crate::error::Error;
use crate::ffi::WCS;
use crate::wcs::Wcs;

/// How [`Wcs::compare`] treats the reference pixel `CRPIXj`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CrpixComparison {
    /// The values must match.
    #[default]
    Match,
    /// The offset must be an exact integer number of pixels, even with a
    /// positive tolerance.
    #[doc(alias = "WCSCOMPARE_TILING")]
    Tiling,
    /// The values are ignored.
    #[doc(alias = "WCSCOMPARE_CRPIX")]
    Ignore,
}

/// Options for [`Wcs::compare`]. WCSLIB ignores distortions for every setting,
/// so a match can still give different coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CompareOptions {
    ignore_ancillary: bool,
    crpix: CrpixComparison,
}

impl CompareOptions {
    /// Use the default comparison, including the reference pixel and ancillary
    /// keywords.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Skip keywords that WCSLIB treats as ancillary, such as
    /// `DATE-OBS` or `EQUINOX`.
    #[doc(alias = "WCSCOMPARE_ANCILLARY")]
    #[must_use]
    pub fn ignore_ancillary(mut self) -> Self {
        self.ignore_ancillary = true;
        self
    }

    /// Set the treatment of the reference pixel.
    #[must_use]
    pub fn crpix(mut self, comparison: CrpixComparison) -> Self {
        self.crpix = comparison;
        self
    }
}

impl Wcs {
    /// Whether the values checked by WCSLIB match. Wraps `wcscompare`.
    ///
    /// The values are those after setup, so `CUNIT = 'arcsec'` can equal
    /// `CUNIT = 'deg'`. Two numbers match if they differ by at most half of
    /// `tolerance`, in the unit of the keyword. A tolerance of zero asks for
    /// equal numbers.
    ///
    /// WCSLIB ignores distortions. With zero tolerance a lookup table with
    /// NaN differs even from its copy. With positive tolerance the bundled
    /// WCSLIB can match NaN to a finite value. To compare missing entries,
    /// use [`Self::to_tables`] and
    /// [`Tabular::approx_eq`](crate::tabular::Tabular::approx_eq).
    ///
    /// Repeated `PVi_m` or `PSi_m` keywords with conflicting values can make a
    /// WCS differ from itself. The setters refuse such parameters.
    ///
    /// ```
    /// use wcslib::compare::{CompareOptions, CrpixComparison};
    /// use wcslib::WcsParams;
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let map = WcsParams::new(2)?;
    /// let mut tile = map.clone();
    /// tile.set_crpix(&[-512.0, 0.0])?;
    /// let (map, tile) = (map.into_wcs()?, tile.into_wcs()?);
    /// assert!(!map.compare(&tile, CompareOptions::new(), 0.0)?);
    /// let same_grid = CompareOptions::new().crpix(CrpixComparison::Tiling);
    /// assert!(map.compare(&tile, same_grid, 0.0)?);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if the tolerance is negative, NaN
    /// or infinite.
    #[doc(alias = "wcscompare")]
    pub fn compare(
        &self,
        other: &Self,
        options: CompareOptions,
        tolerance: f64,
    ) -> Result<bool, Error> {
        if !(tolerance.is_finite() && tolerance >= 0.0) {
            return Err(Error::invalid("tolerance", "is negative or not finite"));
        }
        let mut equal = 0;
        // SAFETY: both structs are set up and only read.
        WCS.call("wcscompare", |_| unsafe {
            native::wcsr_ops_compare(
                self.as_ptr(),
                other.as_ptr(),
                c_int::from(options.ignore_ancillary),
                c_int::from(options.crpix == CrpixComparison::Tiling),
                c_int::from(options.crpix == CrpixComparison::Ignore),
                tolerance,
                &mut equal,
            )
        })?;
        Ok(equal != 0)
    }
}

mod native {
    use std::ffi::{c_double, c_int, c_void};

    unsafe extern "C" {
        pub fn wcsr_ops_compare(
            a: *const c_void,
            b: *const c_void,
            ignore_ancillary: c_int,
            ignore_tiling: c_int,
            ignore_crpix: c_int,
            tolerance: c_double,
            equal: *mut c_int,
        ) -> c_int;
    }
}

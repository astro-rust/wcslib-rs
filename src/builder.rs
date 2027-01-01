//! Building a WCS from keyword values in one expression.

use crate::alternate::Alternate;
use crate::error::Error;
use crate::keywords::{PsCard, PvCard};
use crate::params::WcsParams;
use crate::wcs::Wcs;

/// The keyword values of a new WCS. Created by [`Wcs::builder`].
///
/// A method takes the values of all axes as an array, slice or `Vec`, in FITS
/// axis order. A later call for the same keyword replaces the values. Keywords
/// that are not given have the defaults of [`WcsParams::new`].
///
/// The methods do not fail. [`build`](Self::build) and
/// [`into_params`](Self::into_params) return the first error, which names the
/// keyword.
#[derive(Debug, Clone)]
#[must_use = "call `build` to get the WCS"]
pub struct WcsBuilder {
    params: Result<WcsParams, Error>,
}

impl Wcs {
    /// Describe a WCS with `naxis` axes by its keyword values.
    ///
    /// ```
    /// use wcslib_rust::{PixelOrigin, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib_rust::Error> {
    /// let wcs = Wcs::builder(2)
    ///     .ctype(["RA---TAN", "DEC--TAN"])
    ///     .crpix([512.5, 512.5])
    ///     .crval([83.63, 22.01])
    ///     .cdelt([-0.01, 0.01])
    ///     .build()?;
    /// let [ra, dec] = wcs.pixel_to_world_one([511.5, 511.5], PixelOrigin::ZeroBased)?;
    /// assert!((ra - 83.63).abs() < 1e-10 && (dec - 22.01).abs() < 1e-10);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// To change the values of an existing WCS or to set other keywords, use
    /// [`WcsParams`].
    #[doc(alias = "wcsinit")]
    pub fn builder(naxis: usize) -> WcsBuilder {
        WcsBuilder {
            params: WcsParams::new(naxis),
        }
    }
}

impl WcsBuilder {
    /// Change the values unless an earlier call failed.
    fn with(mut self, set: impl FnOnce(&mut WcsParams) -> Result<(), Error>) -> Self {
        if let Ok(params) = &mut self.params
            && let Err(error) = set(params)
        {
            self.params = Err(error);
        }
        self
    }

    /// Axis types `CTYPEi`, for example `RA---TAN`.
    #[doc(alias = "CTYPE")]
    pub fn ctype<T: AsRef<str>>(self, values: impl AsRef<[T]>) -> Self {
        self.with(|params| params.set_ctype(values.as_ref()))
    }

    /// Units `CUNITi` of `CRVALi`, `CDELTi` and `CDi_j`.
    ///
    /// The default is degrees for celestial and SI units for spectral axes.
    #[doc(alias = "CUNIT")]
    pub fn cunit<T: AsRef<str>>(self, values: impl AsRef<[T]>) -> Self {
        self.with(|params| params.set_cunit(values.as_ref()))
    }

    /// Pixel coordinates of the reference point, `CRPIXj`, counted from 1.
    #[doc(alias = "CRPIX")]
    pub fn crpix(self, values: impl AsRef<[f64]>) -> Self {
        self.with(|params| params.set_crpix(values.as_ref()))
    }

    /// World coordinates of the reference point, `CRVALi`.
    #[doc(alias = "CRVAL")]
    pub fn crval(self, values: impl AsRef<[f64]>) -> Self {
        self.with(|params| params.set_crval(values.as_ref()))
    }

    /// World coordinate increments `CDELTi`. They have no effect together with
    /// [`cd`](Self::cd), in either order of the calls.
    #[doc(alias = "CDELT")]
    pub fn cdelt(self, values: impl AsRef<[f64]>) -> Self {
        self.with(|params| params.set_cdelt(values.as_ref()))
    }

    /// The matrix `PCi_j` in row-major order, `naxis * naxis` values.
    ///
    /// The last call of `pc`, [`cd`](Self::cd) and [`crota`](Self::crota)
    /// selects the form of the linear transformation.
    #[doc(alias = "PC")]
    pub fn pc(self, matrix: impl AsRef<[f64]>) -> Self {
        self.with(|params| params.set_pc(matrix.as_ref()))
    }

    /// The matrix `CDi_j` in row-major order, `naxis * naxis` values.
    ///
    /// It includes the increments and replaces `CDELTi`. See also [`pc`](Self::pc).
    #[doc(alias = "CD")]
    pub fn cd(self, matrix: impl AsRef<[f64]>) -> Self {
        self.with(|params| params.set_cd(matrix.as_ref()))
    }

    /// The rotation angles `CROTAi` in degrees. See also [`pc`](Self::pc).
    ///
    /// WCSLIB uses only the angle of the latitude axis.
    #[doc(alias = "CROTA")]
    pub fn crota(self, angles: impl AsRef<[f64]>) -> Self {
        self.with(|params| params.set_crota(angles.as_ref()))
    }

    /// Native longitude of the celestial pole in degrees, `LONPOLE`.
    #[doc(alias = "LONPOLE")]
    pub fn lonpole(self, degrees: f64) -> Self {
        self.with(|params| params.set_lonpole(Some(degrees)))
    }

    /// Native latitude of the celestial pole in degrees, `LATPOLE`.
    #[doc(alias = "LATPOLE")]
    pub fn latpole(self, degrees: f64) -> Self {
        self.with(|params| params.set_latpole(degrees))
    }

    /// All numeric parameters `PVi_m`. Giving one twice is an error.
    #[doc(alias = "PV")]
    pub fn pv(self, cards: impl AsRef<[PvCard]>) -> Self {
        self.with(|params| params.set_pv(cards.as_ref()))
    }

    /// All text parameters `PSi_m`. Giving one twice is an error.
    #[doc(alias = "PS")]
    pub fn ps(self, cards: impl AsRef<[PsCard]>) -> Self {
        self.with(|params| params.set_ps(cards.as_ref()))
    }

    /// Celestial reference system `RADESYS`, for example `ICRS`.
    #[doc(alias = "RADESYS")]
    pub fn radesys(self, name: &str) -> Self {
        self.with(|params| params.set_radesys(name))
    }

    /// Equinox of the celestial reference system in years, `EQUINOX`.
    #[doc(alias = "EQUINOX")]
    pub fn equinox(self, years: f64) -> Self {
        self.with(|params| params.set_equinox(Some(years)))
    }

    /// Rest frequency in Hz, `RESTFRQ`.
    #[doc(alias = "RESTFRQ")]
    pub fn restfrq(self, hertz: f64) -> Self {
        self.with(|params| params.set_restfrq(hertz))
    }

    /// Rest wavelength in vacuum in m, `RESTWAV`.
    #[doc(alias = "RESTWAV")]
    pub fn restwav(self, meters: f64) -> Self {
        self.with(|params| params.set_restwav(meters))
    }

    /// Spectral reference frame `SPECSYS`, for example `BARYCENT`.
    #[doc(alias = "SPECSYS")]
    pub fn specsys(self, name: &str) -> Self {
        self.with(|params| params.set_specsys(name))
    }

    /// Key of an alternate representation, `'A'` to `'Z'`. The default is
    /// [`Alternate::PRIMARY`].
    #[doc(alias = "alt")]
    pub fn alternate<A>(self, key: A) -> Self
    where
        A: TryInto<Alternate, Error: Into<Error>>,
    {
        self.with(|params| {
            let key = key.try_into().map_err(Into::into)?;
            params.set_alternate_key(key.into())
        })
    }

    /// Name of this coordinate representation, `WCSNAME`.
    #[doc(alias = "WCSNAME")]
    pub fn name(self, name: &str) -> Self {
        self.with(|params| params.set_wcsname(name))
    }

    /// Set up the WCS, see [`WcsParams::set`].
    ///
    /// # Errors
    ///
    /// Returns the first error of an earlier call, which is
    /// [`Error::InvalidArgument`] for a wrong number of axes or values, for
    /// values that are not finite and for invalid text, or an error of [`WcsParams::set`].
    pub fn build(self) -> Result<Wcs, Error> {
        self.into_params()?.set()
    }

    /// The keyword values before the setup, to set further ones.
    ///
    /// # Errors
    ///
    /// Returns the first error of an earlier call, see [`Self::build`].
    pub fn into_params(self) -> Result<WcsParams, Error> {
        self.params
    }
}

//! Input and output of the transformations.

use crate::error::CoordinateError;

/// Coordinates of the center of the first image pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PixelOrigin {
    /// The first pixel center is `[0.0, 0.0]`.
    ZeroBased,
    /// The first pixel center is `[1.0, 1.0]`.
    FitsOneBased,
}

impl PixelOrigin {
    /// Value to add to a pixel coordinate to get the FITS pixel coordinate.
    pub(crate) fn offset(self) -> f64 {
        match self {
            Self::ZeroBased => 1.0,
            Self::FitsOneBased => 0.0,
        }
    }
}

/// Transformed coordinates with a status per row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Coordinates {
    /// `naxis` values per row, in row-major order. Invalid rows hold NaN.
    pub coords: Vec<f64>,
    /// Zero for a valid row. Otherwise a bit mask of the axes that WCSLIB
    /// rejected, bit `i` for FITS axis `i + 1` of the input.
    ///
    /// Zero does not guarantee finite values. [`Self::rows`] checks that too.
    pub status: Vec<u32>,
}

impl Coordinates {
    /// Iterate over the rows, with an error for each invalid one.
    pub fn rows(&self) -> impl Iterator<Item = Result<&[f64], CoordinateError>> {
        rows(&self.coords, &self.status)
    }
}

/// Transformed coordinates with WCSLIB's intermediate results.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CoordinateSteps {
    /// As [`Coordinates::coords`].
    pub coords: Vec<f64>,
    /// Intermediate world coordinates, `naxis` values per row. For celestial
    /// axes these are the projection plane coordinates in degrees.
    pub intermediate: Vec<f64>,
    /// Native longitude in degrees per row, NaN without celestial axes.
    pub phi: Vec<f64>,
    /// Native latitude in degrees per row, NaN without celestial axes.
    pub theta: Vec<f64>,
    /// As [`Coordinates::status`].
    pub status: Vec<u32>,
}

impl CoordinateSteps {
    /// Iterate over the rows of `coords`, with an error for each invalid one.
    pub fn rows(&self) -> impl Iterator<Item = Result<&[f64], CoordinateError>> {
        rows(&self.coords, &self.status)
    }
}

fn rows<'a>(
    coords: &'a [f64],
    status: &'a [u32],
) -> impl Iterator<Item = Result<&'a [f64], CoordinateError>> {
    let naxis = coords.len().checked_div(status.len()).unwrap_or(0).max(1);
    coords
        .chunks_exact(naxis)
        .zip(status)
        .map(|(row, &status)| check_row(row, status).map(|()| row))
}

pub(crate) fn check_row(row: &[f64], status: u32) -> Result<(), CoordinateError> {
    match status {
        0 if row.iter().all(|value| value.is_finite()) => Ok(()),
        0 => Err(CoordinateError::NonFiniteOutput),
        _ => Err(CoordinateError::InvalidCoordinate {
            fits_axis_mask: status,
        }),
    }
}

/// Caller-owned output of a transform with WCSLIB's intermediate results.
///
/// The fields have the meaning and length of those in [`CoordinateSteps`].
#[derive(Debug)]
#[allow(missing_docs)]
pub struct CoordinateStepsMut<'a> {
    pub coords: &'a mut [f64],
    pub intermediate: &'a mut [f64],
    pub phi: &'a mut [f64],
    pub theta: &'a mut [f64],
    pub status: &'a mut [u32],
}

/// Transformed points with a status for each.
#[derive(Debug, Clone, PartialEq)]
pub struct Points {
    /// Pairs in the order of the input. Invalid points hold NaN.
    pub coords: Vec<[f64; 2]>,
    /// 0 for a valid point, 1 for an invalid one.
    pub status: Vec<u32>,
}

impl Points {
    pub(crate) fn new(len: usize) -> Self {
        Self {
            coords: vec![[0.0; 2]; len],
            status: vec![0; len],
        }
    }
}

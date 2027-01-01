//! Input and output of the transformations.
//!
//! A batch of coordinates is a slice, a result owns its values and has one
//! [`Status`] per row. There are two forms:
//!
//! | Rows | Input | Result | With intermediate results |
//! | --- | --- | --- | --- |
//! | Any number of values, in row-major order | `&[f64]` | [`Coordinates`] | [`CoordinateSteps`] |
//! | Pairs on the sky or in a plane | `&[[f64; 2]]` | [`Points`] | [`PointSteps`] |
//!
//! An invalid row does not fail the call. Its values are NaN and its status
//! says why. The methods that end with `_into` write into slices of the caller.
//! This crate allocates nothing for them. WCSLIB does for each row with a
//! distortion.
//!
//! ```
//! use wcslib_rust::error::CoordinateError;
//! use wcslib_rust::{PixelOrigin, Wcs};
//!
//! # fn main() -> Result<(), wcslib_rust::Error> {
//! let wcs = Wcs::builder(2).cdelt([0.5, 2.0]).build()?;
//! let world = wcs.pixel_to_world(&[10.0, 20.0, f64::NAN, 20.0], PixelOrigin::OneBased)?;
//! assert!(!world.all_valid());
//! for (row, result) in world.rows().enumerate() {
//!     match result {
//!         Ok(values) => println!("{row}: {values:?}"),
//!         Err(error) => println!("{row}: {error}"),
//!     }
//! }
//! assert_eq!(world.get(0), Some(Ok(&[5.0, 40.0][..])));
//! assert_eq!(world.get(1), Some(Err(CoordinateError::NonFiniteInput)));
//! assert!(world.status()[1].axes().eq([0]));
//! # Ok(())
//! # }
//! ```

use std::fmt;

use crate::error::CoordinateError;

/// Coordinates of the center of the first image pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PixelOrigin {
    /// The first pixel center is `[0.0, 0.0]`.
    ZeroBased,
    /// The first pixel center is `[1.0, 1.0]`.
    OneBased,
}

impl PixelOrigin {
    /// Value to add to a pixel coordinate to get the FITS pixel coordinate.
    pub(crate) fn offset(self) -> f64 {
        match self {
            Self::ZeroBased => 1.0,
            Self::OneBased => 0.0,
        }
    }
}

/// Whether a row of coordinates is valid, and if not, which of its elements
/// are to blame.
///
/// The elements are those of the input row, whatever the order of the FITS axes.
/// A value that is NaN, infinite or a latitude out of range is flagged alone. All
/// elements are flagged if the row as a whole has no valid result, and WCSLIB
/// can say which axes it rejects. [`Status::error`] gives the reason.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
#[doc(alias = "stat")]
pub struct Status {
    bits: u32,
    cause: Cause,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
enum Cause {
    #[default]
    None,
    Input,
    Latitude,
    Rejected,
    Output,
}

impl Status {
    /// The status of a valid row, to initialize the slice for an `_into` method.
    pub const VALID: Self = Self {
        bits: 0,
        cause: Cause::None,
    };

    /// Whether the row is valid.
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.bits == 0
    }

    /// Zero-based indices of the rejected elements of the input row.
    pub fn axes(self) -> impl Iterator<Item = usize> {
        (0..32).filter(move |axis| self.bits & 1 << axis != 0)
    }

    /// The rejected elements as a bit mask, bit 0 for the first. Zero for a
    /// valid row.
    #[must_use]
    pub const fn bits(self) -> u32 {
        self.bits
    }

    /// Why the row is invalid, or `None` for a valid row.
    #[must_use]
    pub const fn error(self) -> Option<CoordinateError> {
        match self.cause {
            Cause::None => None,
            Cause::Input => Some(CoordinateError::NonFiniteInput),
            Cause::Latitude => Some(CoordinateError::LatitudeOutOfRange),
            Cause::Rejected => Some(CoordinateError::InvalidCoordinate { status: self }),
            Cause::Output => Some(CoordinateError::NonFiniteOutput),
        }
    }

    const fn new(bits: u32, cause: Cause) -> Self {
        if bits == 0 {
            Self::VALID
        } else {
            Self { bits, cause }
        }
    }

    /// The status mask of WCSLIB.
    pub(crate) const fn from_wcslib(bits: u32) -> Self {
        Self::new(bits, Cause::Rejected)
    }

    /// Flag elements of an input row that are NaN or infinite.
    pub(crate) const fn from_input_bits(bits: u32) -> Self {
        Self::new(bits, Cause::Input)
    }

    /// Flag all elements of an input row that are NaN or infinite.
    pub(crate) fn of_input(row: &[f64]) -> Self {
        Self::from_input_bits(non_finite(row))
    }

    /// Flag the row if an element of its result is NaN or infinite.
    pub(crate) fn of_output(row: &[f64]) -> Self {
        if non_finite(row) == 0 {
            Self::VALID
        } else {
            Self::new(u32::MAX >> (32 - row.len()), Cause::Output)
        }
    }

    /// Status of a result with the status mask of WCSLIB for its row.
    #[inline]
    pub(crate) fn of_result(bits: u32, output: &[f64]) -> Self {
        if bits == 0 {
            // For example a table element that is not a number.
            Self::of_output(output)
        } else {
            Self::from_wcslib(bits)
        }
    }

    /// Status of a row that was transformed although its input can be NaN or
    /// infinite. The cause is the first one of input, WCSLIB and output.
    #[inline]
    pub(crate) fn of_row(input: &[f64], bits: u32, output: &[f64]) -> Self {
        let status = Self::of_input(input);
        if status.is_valid() {
            Self::of_result(bits, output)
        } else {
            status
        }
    }

    /// The same error for all `naxis` elements of the row.
    pub(crate) const fn for_whole_row(self, naxis: usize) -> Self {
        if self.is_valid() {
            self
        } else {
            Self::new(u32::MAX >> (32 - naxis), self.cause)
        }
    }

    /// Flag the latitude of a `[longitude, latitude]` input.
    pub(crate) const fn latitude_of_input() -> Self {
        Self::new(0b10, Cause::Latitude)
    }

    /// Flag a pair whose result has a latitude out of range. Both elements
    /// can contribute to it.
    pub(crate) const fn latitude_of_output() -> Self {
        Self::new(0b11, Cause::Latitude)
    }
}

/// Mask of the elements that are not finite, of at most 32.
fn non_finite(row: &[f64]) -> u32 {
    row.iter().enumerate().fold(0, |mask, (axis, value)| {
        mask | u32::from(!value.is_finite()) << axis
    })
}

/// Names the cause and the rejected elements, as in `Rejected(elements [0, 1])`.
impl fmt::Debug for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_valid() {
            return f.write_str("Valid");
        }
        let elements: Vec<usize> = self.axes().collect();
        write!(f, "{:?}(elements {elements:?})", self.cause)
    }
}

/// The methods that all results share, for a field with the values.
macro_rules! result_methods {
    ($self:ident, $row:ty, $values:ty, $owned:ty, $rows:expr) => {
        /// The transformed values. Those of invalid rows are NaN.
        #[must_use]
        pub fn values(&self) -> &[$values] {
            &self.values
        }

        /// One status per row.
        #[must_use]
        pub fn status(&self) -> &[Status] {
            &self.status
        }

        /// Keep the values only.
        #[must_use]
        pub fn into_values(self) -> $owned {
            self.values
        }

        /// Number of rows.
        #[must_use]
        pub fn len(&self) -> usize {
            self.status.len()
        }

        /// Whether there are no rows.
        #[must_use]
        pub fn is_empty(&self) -> bool {
            self.status.is_empty()
        }

        /// Whether every row is valid.
        #[must_use]
        pub fn all_valid(&self) -> bool {
            self.status.iter().all(|status| status.is_valid())
        }

        /// The row with this index, or its error. `None` beyond the last row.
        #[must_use]
        pub fn get(&self, index: usize) -> Option<Result<$row, CoordinateError>> {
            self.rows().nth(index)
        }

        /// Iterate over the rows, with an error for each invalid one.
        pub fn rows(
            &$self,
        ) -> impl ExactSizeIterator<Item = Result<$row, CoordinateError>> + DoubleEndedIterator
        {
            $rows.zip(&$self.status).map(|(row, status)| match status.error() {
                None => Ok(row),
                Some(error) => Err(error),
            })
        }
    };
}

/// The same methods for a result with intermediate steps.
macro_rules! step_methods {
    ($field:ident, $row:ty, $values:ty) => {
        /// The transformed values. Those of invalid rows are NaN.
        #[must_use]
        pub fn values(&self) -> &[$values] {
            self.$field.values()
        }

        /// One status per row.
        #[must_use]
        pub fn status(&self) -> &[Status] {
            self.$field.status()
        }

        /// Number of rows.
        #[must_use]
        pub fn len(&self) -> usize {
            self.$field.len()
        }

        /// Whether there are no rows.
        #[must_use]
        pub fn is_empty(&self) -> bool {
            self.$field.is_empty()
        }

        /// Whether every row is valid.
        #[must_use]
        pub fn all_valid(&self) -> bool {
            self.$field.all_valid()
        }

        /// The transformed row with this index, or its error. `None` beyond
        /// the last row.
        #[must_use]
        pub fn get(&self, index: usize) -> Option<Result<$row, CoordinateError>> {
            self.$field.get(index)
        }

        /// Iterate over the transformed rows, with an error for each invalid one.
        pub fn rows(
            &self,
        ) -> impl ExactSizeIterator<Item = Result<$row, CoordinateError>> + DoubleEndedIterator {
            self.$field.rows()
        }
    };
}

/// Transformed coordinates with any number of values per row.
///
/// The values are in row-major order, as in the input: those of the first row,
/// then those of the second.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Coordinates {
    values: Vec<f64>,
    naxis: usize,
    status: Vec<Status>,
}

impl Coordinates {
    /// Output for an input with `len` values, `naxis` in each row.
    pub(crate) fn new(len: usize, naxis: usize) -> Self {
        Self {
            values: vec![0.0; len],
            naxis,
            status: vec![Status::VALID; len / naxis.max(1)],
        }
    }

    pub(crate) fn slices(&mut self) -> (&mut [f64], &mut [Status]) {
        (&mut self.values, &mut self.status)
    }

    /// Number of values per row.
    #[must_use]
    pub fn naxis(&self) -> usize {
        self.naxis
    }

    result_methods!(
        self,
        &[f64],
        f64,
        Vec<f64>,
        self.values.chunks_exact(self.naxis.max(1))
    );
}

/// Transformed pairs, such as `[longitude, latitude]`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Points {
    values: Vec<[f64; 2]>,
    status: Vec<Status>,
}

impl Points {
    pub(crate) fn new(len: usize) -> Self {
        Self {
            values: vec![[0.0; 2]; len],
            status: vec![Status::VALID; len],
        }
    }

    pub(crate) fn slices(&mut self) -> (&mut [[f64; 2]], &mut [Status]) {
        (&mut self.values, &mut self.status)
    }

    result_methods!(
        self,
        [f64; 2],
        [f64; 2],
        Vec<[f64; 2]>,
        self.values.iter().copied()
    );
}

/// [`Coordinates`] with the intermediate results of WCSLIB.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CoordinateSteps {
    coordinates: Coordinates,
    intermediate: Vec<f64>,
    native: Vec<[f64; 2]>,
}

impl CoordinateSteps {
    pub(crate) fn new(len: usize, naxis: usize) -> Self {
        let coordinates = Coordinates::new(len, naxis);
        Self {
            intermediate: vec![0.0; len],
            native: vec![[0.0; 2]; coordinates.len()],
            coordinates,
        }
    }

    pub(crate) fn slices(&mut self) -> CoordinateStepsMut<'_> {
        let (values, status) = self.coordinates.slices();
        CoordinateStepsMut {
            values,
            intermediate: &mut self.intermediate,
            native: &mut self.native,
            status,
        }
    }

    /// Intermediate world coordinates, as many values per row as in
    /// [`values`](Self::values). For celestial axes these are the coordinates
    /// in the plane of projection in degrees.
    #[must_use]
    pub fn intermediate(&self) -> &[f64] {
        &self.intermediate
    }

    /// Native `[longitude, latitude]` of each row in degrees, NaN without
    /// celestial axes.
    #[must_use]
    pub fn native(&self) -> &[[f64; 2]] {
        &self.native
    }

    /// Keep the transformed coordinates only.
    #[must_use]
    pub fn into_coordinates(self) -> Coordinates {
        self.coordinates
    }

    step_methods!(coordinates, &[f64], f64);
}

/// Output slices of the caller for a transformation with the intermediate
/// results of WCSLIB.
#[derive(Debug)]
pub struct CoordinateStepsMut<'a> {
    /// As [`CoordinateSteps::values`], with the length of the input.
    pub values: &'a mut [f64],
    /// As [`CoordinateSteps::intermediate`], with the length of the input.
    pub intermediate: &'a mut [f64],
    /// As [`CoordinateSteps::native`], one pair per row.
    pub native: &'a mut [[f64; 2]],
    /// As [`CoordinateSteps::status`], one per row.
    pub status: &'a mut [Status],
}

/// [`Points`] with the native coordinates of the projection.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PointSteps {
    points: Points,
    native: Vec<[f64; 2]>,
}

impl PointSteps {
    pub(crate) fn new(len: usize) -> Self {
        Self {
            points: Points::new(len),
            native: vec![[0.0; 2]; len],
        }
    }

    /// Values, native coordinates and status.
    pub(crate) fn slices(&mut self) -> (&mut [[f64; 2]], &mut [[f64; 2]], &mut [Status]) {
        let (values, status) = self.points.slices();
        (values, &mut self.native, status)
    }

    /// Native `[longitude, latitude]` of each point in degrees. Invalid points
    /// hold NaN.
    #[must_use]
    pub fn native(&self) -> &[[f64; 2]] {
        &self.native
    }

    /// Keep the transformed points only.
    #[must_use]
    pub fn into_points(self) -> Points {
        self.points
    }

    step_methods!(points, [f64; 2], [f64; 2]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_flags_the_elements_of_the_input() {
        let axes = |status: Status| status.axes().collect::<Vec<_>>();
        let first = Status::of_input(&[f64::NAN, 1.0]);
        assert_eq!(axes(first), [0]);
        assert_eq!(first.error(), Some(CoordinateError::NonFiniteInput));
        assert_eq!(format!("{first:?}"), "Input(elements [0])");
        // A result belongs to all elements of its row.
        let output = Status::of_output(&[0.0, f64::INFINITY, 0.0]);
        assert_eq!(axes(output), [0, 1, 2]);
        assert_eq!(output.error(), Some(CoordinateError::NonFiniteOutput));
        let mut widest = [0.0; 32];
        widest[31] = f64::NAN;
        assert_eq!(axes(Status::of_input(&widest)), [31]);
        assert_eq!(axes(Status::of_output(&widest)).len(), 32);
    }
}

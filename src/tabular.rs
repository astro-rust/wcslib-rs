//! Coordinates from lookup tables. Wraps `tab.h`.
//!
//! The FITS `-TAB` algorithm
//! ([WCS Paper III](https://doi.org/10.1051/0004-6361:20053818), section 6)
//! interpolates world coordinates in an array. A table with `M` axes maps `M`
//! intermediate world coordinates to `M` world coordinates. For each axis,
//!
//! 1. the input plus the reference value (`CRVAL`) is an index value,
//! 2. the optional index vector translates it to a position in the array,
//!    counted from 1. Without index vector it is that position,
//! 3. WCSLIB interpolates linearly between the array elements around this
//!    position, and extrapolates by up to half an element at the edges.
//!
//! [`Tabular`] is one such table on its own. World coordinates have the unit
//! of the array.
//!
//! ```
//! use wcslib_rust::tabular::{TableAxis, Tabular};
//!
//! // Four wavelengths in m at the positions 1 to 4.
//! let table = Tabular::new(&[TableAxis::new(4)], &[0.21, 2e-6, 5e-7, 1e-9])?;
//! let world = table.intermediate_to_world(&[1.0, 2.5])?;
//! assert_eq!(world.status, [0, 0]);
//! assert_eq!(world.coords[0], 0.21);
//! assert!((world.coords[1] - 1.25e-6).abs() < 1e-18);
//! # Ok::<(), wcslib_rust::Error>(())
//! ```

use std::ffi::{c_int, c_void};
use std::fmt;
use std::ptr::{self, NonNull};

use crate::error::{Error, ErrorKind};
use crate::ffi::{self, ShimError};

/// Largest number of axes of one table.
///
/// The cost of a transform grows with the fourth power of 2 per axis.
pub const MAX_TABLE_AXES: usize = 8;

/// Bound of the magnitude of table values. Differences stay finite.
const MAX_VALUE: f64 = 1e300;

/// Rows per call into WCSLIB.
const CHUNK: usize = 4096;

/// One axis of a lookup table.
#[derive(Debug, Clone, PartialEq)]
pub struct TableAxis {
    length: usize,
    index: Option<Vec<f64>>,
    element: Option<usize>,
    reference: f64,
}

impl TableAxis {
    /// An axis with `length` array elements and without index vector.
    #[must_use]
    pub fn new(length: usize) -> Self {
        Self {
            length,
            index: None,
            element: None,
            reference: 0.0,
        }
    }

    /// An axis with one array element per value of an index vector.
    ///
    /// The values must not decrease, or not increase, along the vector.
    #[must_use]
    pub fn with_index(index: impl Into<Vec<f64>>) -> Self {
        let index = index.into();
        Self {
            length: index.len(),
            index: Some(index),
            element: None,
            reference: 0.0,
        }
    }

    /// Set the zero-based element of the coordinate rows that belongs to this
    /// axis. The default is the position of the axis in the table.
    #[doc(alias = "map")]
    #[must_use]
    pub fn element(mut self, element: usize) -> Self {
        self.element = Some(element);
        self
    }

    /// Set the index value at the reference point, `CRVAL`. The default is 0.
    #[doc(alias = "crval")]
    #[must_use]
    pub fn reference(mut self, reference: f64) -> Self {
        self.reference = reference;
        self
    }
}

/// Transformed coordinates with a status per row.
#[derive(Debug, Clone, PartialEq)]
pub struct Coordinates {
    /// Values in the shape of the input. Invalid rows hold NaN.
    pub coords: Vec<f64>,
    /// Zero for a valid row. Otherwise a bit mask of the rejected elements.
    pub status: Vec<u32>,
}

/// A coordinate lookup table that is ready to use. Wraps `struct tabprm`.
///
/// See the [module documentation](self) for the conventions.
///
/// A value can move to another thread. Each thread needs its own, because
/// WCSLIB writes to the struct when it transforms. Use [`Clone`] to share.
#[doc(alias = "tabprm")]
pub struct Tabular {
    native: NonNull<c_void>,
    width: usize,
}

// SAFETY: the value owns its struct, which has no tie to a thread.
unsafe impl Send for Tabular {}

impl Tabular {
    /// Build a table. Wraps `tabini`, `tabmem` and `tabset`.
    ///
    /// `coords` is the coordinate array in FITS order: the `M` coordinates of
    /// a position are contiguous, then the first axis varies fastest. NaN
    /// marks positions without coordinates.
    ///
    /// ```
    /// use wcslib_rust::tabular::{TableAxis, Tabular};
    ///
    /// // Rows of 3 elements. The table converts the elements 0 and 2.
    /// let axes = [
    ///     TableAxis::new(2),
    ///     TableAxis::with_index([10.0, 20.0, 30.0]).element(2),
    /// ];
    /// let coords = [
    ///     0.0, 5.0, 1.0, 5.0, // third element 10
    ///     0.0, 6.0, 1.0, 6.0, // third element 20
    ///     0.0, 8.0, 1.0, 8.0, // third element 30
    /// ];
    /// let table = Tabular::new(&axes, &coords)?;
    /// let world = table.intermediate_to_world(&[1.5, 77.0, 25.0])?;
    /// assert_eq!(world.coords, [0.5, 77.0, 7.0]);
    /// # Ok::<(), wcslib_rust::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for no or more than
    /// [`MAX_TABLE_AXES`] axes, an axis without elements, two axes for the
    /// same row element, an index vector that is not monotonic, values that
    /// are not finite and an array whose length does not match the axes.
    #[doc(alias = "tabini")]
    #[doc(alias = "tabmem")]
    #[doc(alias = "tabset")]
    pub fn new(axes: &[TableAxis], coords: &[f64]) -> Result<Self, Error> {
        ffi::init();
        if axes.is_empty() || axes.len() > MAX_TABLE_AXES {
            return Err(Error::InvalidArgument("a table has 1 to 8 axes"));
        }
        let lengths: Vec<usize> = axes.iter().map(|axis| axis.length).collect();
        check_coordinates(axes.len(), &lengths, coords)?;
        let mut map = Vec::with_capacity(axes.len());
        for (position, axis) in axes.iter().enumerate() {
            let element = c_int::try_from(axis.element.unwrap_or(position))
                .ok()
                .filter(|&element| element < MAX_WIDTH)
                .ok_or(Error::InvalidArgument("row element above 31"))?;
            if map.contains(&element) {
                return Err(Error::InvalidArgument(
                    "two table axes for the same row element",
                ));
            }
            map.push(element);
            if !is_table_value(axis.reference) {
                return Err(Error::InvalidArgument("table reference is not finite"));
            }
            if let Some(index) = &axis.index {
                check_index(index)?;
            }
        }
        let width = map.iter().max().map_or(0, |&element| element as usize + 1);
        let lengths: Vec<c_int> = lengths.iter().map(|&length| length as c_int).collect();
        let crval: Vec<f64> = axes.iter().map(|axis| axis.reference).collect();
        let index: Vec<*const f64> = axes
            .iter()
            .map(|axis| {
                axis.index
                    .as_ref()
                    .map_or(ptr::null(), |index| index.as_ptr())
            })
            .collect();
        let mut output = ptr::null_mut();
        let mut error = ShimError::new();
        // SAFETY: the four vectors have one element per axis. Each index
        // vector and the array have the lengths checked above. The shim
        // copies all of them.
        let status = unsafe {
            native::wcsr_tab_new(
                axes.len() as c_int,
                lengths.as_ptr(),
                map.as_ptr(),
                crval.as_ptr(),
                index.as_ptr(),
                coords.as_ptr(),
                &mut output,
                &mut error,
            )
        };
        Self::adopt("tabset", status, output, error, width)
    }

    fn adopt(
        function: &'static str,
        status: c_int,
        output: *mut c_void,
        error: ShimError,
        width: usize,
    ) -> Result<Self, Error> {
        match status {
            0 => NonNull::new(output)
                .map(|native| Self { native, width })
                .ok_or(Error::Allocation),
            native::NO_MEMORY => Err(Error::Allocation),
            _ => Err(table_error(function, status, error)),
        }
    }

    /// Copy the table. Wraps `tabcpy`. [`Clone`] does the same and panics on
    /// failure.
    ///
    /// # Errors
    ///
    /// Returns an error if WCSLIB cannot allocate the copy.
    #[doc(alias = "tabcpy")]
    pub fn try_clone(&self) -> Result<Self, Error> {
        let mut output = ptr::null_mut();
        let mut error = ShimError::new();
        // SAFETY: self owns a struct that is set up.
        let status = unsafe { native::wcsr_tab_copy(self.as_ptr(), &mut output, &mut error) };
        Self::adopt("tabcpy", status, output, error, self.width)
    }

    fn as_ptr(&self) -> *const c_void {
        self.native.as_ptr()
    }

    /// Number of values per coordinate row: the largest element that an axis
    /// uses, plus one.
    #[must_use]
    pub fn row_width(&self) -> usize {
        self.width
    }

    /// The axes of the table.
    #[must_use]
    pub fn axes(&self) -> Vec<TableAxis> {
        // SAFETY: self owns a struct that is set up, so the three vectors
        // have one element per axis and each index vector is null or has the
        // length of its axis.
        unsafe {
            let axes = native::wcsr_tab_axes(self.as_ptr()) as usize;
            let lengths = std::slice::from_raw_parts(native::wcsr_tab_lengths(self.as_ptr()), axes);
            let map = std::slice::from_raw_parts(native::wcsr_tab_map(self.as_ptr()), axes);
            let crval = std::slice::from_raw_parts(native::wcsr_tab_crval(self.as_ptr()), axes);
            (0..axes)
                .map(|axis| {
                    let length = lengths[axis] as usize;
                    let index = native::wcsr_tab_index(self.as_ptr(), axis as c_int);
                    TableAxis {
                        length,
                        index: (!index.is_null())
                            .then(|| std::slice::from_raw_parts(index, length).to_vec()),
                        element: Some(map[axis] as usize),
                        reference: crval[axis],
                    }
                })
                .collect()
        }
    }

    /// The coordinate array in the order of [`Tabular::new`].
    #[must_use]
    pub fn coords(&self) -> &[f64] {
        // SAFETY: self owns a struct that is set up. The array has the
        // number of values that new() checked, unchanged while borrowed.
        unsafe {
            let axes = native::wcsr_tab_axes(self.as_ptr()) as usize;
            let lengths = std::slice::from_raw_parts(native::wcsr_tab_lengths(self.as_ptr()), axes);
            let count = lengths.iter().fold(axes, |n, &length| n * length as usize);
            std::slice::from_raw_parts(native::wcsr_tab_coord(self.as_ptr()), count)
        }
    }

    /// Transform intermediate world to world coordinates. Wraps `tabx2s`.
    ///
    /// `intermediate` holds [`row_width`](Self::row_width) values per row.
    /// Elements that belong to no axis are copied to the output. A row is
    /// invalid if it is more than half an element outside the table or if a
    /// table element is not finite.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for an incomplete row and
    /// [`Error::Library`] if WCSLIB fails the whole batch.
    #[doc(alias = "tabx2s")]
    pub fn intermediate_to_world(&self, intermediate: &[f64]) -> Result<Coordinates, Error> {
        self.allocate(intermediate, false)
    }

    /// Transform world to intermediate world coordinates. Wraps `tabs2x`.
    ///
    /// WCSLIB searches the table for the first solution. It extrapolates
    /// beyond the first and last element of tables with one axis only.
    ///
    /// # Errors
    ///
    /// As for [`Self::intermediate_to_world`]. With a system WCSLIB the
    /// inverse of a one-axis table with an index vector is refused until a
    /// WCSLIB release defines it for the whole table.
    #[doc(alias = "tabs2x")]
    pub fn world_to_intermediate(&self, world: &[f64]) -> Result<Coordinates, Error> {
        self.allocate(world, true)
    }

    /// As [`Self::intermediate_to_world`], writing into slices of the caller.
    ///
    /// `world` has the length of `intermediate`, `status` one element per row.
    ///
    /// # Errors
    ///
    /// As for [`Self::intermediate_to_world`], and
    /// [`Error::InvalidArgument`] if an output slice has the wrong length.
    #[doc(alias = "tabx2s")]
    pub fn intermediate_to_world_into(
        &self,
        intermediate: &[f64],
        world: &mut [f64],
        status: &mut [u32],
    ) -> Result<(), Error> {
        self.transform(intermediate, world, status, false)
    }

    /// As [`Self::world_to_intermediate`], writing into slices of the caller.
    ///
    /// # Errors
    ///
    /// As for [`Self::intermediate_to_world_into`].
    #[doc(alias = "tabs2x")]
    pub fn world_to_intermediate_into(
        &self,
        world: &[f64],
        intermediate: &mut [f64],
        status: &mut [u32],
    ) -> Result<(), Error> {
        self.transform(world, intermediate, status, true)
    }

    fn allocate(&self, input: &[f64], inverse: bool) -> Result<Coordinates, Error> {
        let mut output = Coordinates {
            coords: vec![0.0; input.len()],
            status: vec![0; input.len() / self.width],
        };
        self.transform(input, &mut output.coords, &mut output.status, inverse)?;
        Ok(output)
    }

    fn transform(
        &self,
        input: &[f64],
        output: &mut [f64],
        status: &mut [u32],
        inverse: bool,
    ) -> Result<(), Error> {
        let width = self.width;
        if !input.len().is_multiple_of(width) {
            return Err(Error::InvalidArgument(
                "the input is not a whole number of coordinate rows",
            ));
        }
        if output.len() != input.len() || status.len() != input.len() / width {
            return Err(Error::InvalidArgument(
                "an output slice does not match the length of the input",
            ));
        }
        #[cfg(not(wcslib_fixes))]
        if inverse && self.has_single_index() {
            return Err(Error::InvalidArgument(
                "this WCSLIB version cannot invert a one-axis table with an index vector",
            ));
        }
        // SAFETY: self owns a struct that is set up.
        let map: Vec<usize> = unsafe {
            let axes = native::wcsr_tab_axes(self.as_ptr()) as usize;
            std::slice::from_raw_parts(native::wcsr_tab_map(self.as_ptr()), axes)
                .iter()
                .map(|&element| element as usize)
                .collect()
        };
        let all = map.iter().fold(0, |mask, &element| mask | 1 << element);
        let mut finite = vec![0.0; input.len().min(CHUNK * width)];
        let mut row_status = vec![0; status.len().min(CHUNK)];
        for ((input, output), status) in input
            .chunks(CHUNK * width)
            .zip(output.chunks_mut(CHUNK * width))
            .zip(status.chunks_mut(CHUNK))
        {
            // Replace rows that WCSLIB must not see, and flag them below.
            let finite = &mut finite[..input.len()];
            finite.copy_from_slice(input);
            for (row, status) in finite.chunks_exact_mut(width).zip(status.iter_mut()) {
                *status = map
                    .iter()
                    .filter(|&&element| !row[element].is_finite())
                    .fold(0, |mask, &element| mask | 1 << element);
                if *status != 0 {
                    row.fill(0.0);
                }
            }
            // Elements that WCSLIB leaves alone: copies of the input, and NaN
            // for a solution that it does not store.
            output.copy_from_slice(input);
            for row in output.chunks_exact_mut(width) {
                map.iter().for_each(|&element| row[element] = f64::NAN);
            }
            let mut error = ShimError::new();
            // SAFETY: the struct is set up. WCSLIB writes scratch members
            // that no reference points to, and the type is not Sync. All arrays have the size of this chunk, whose number of rows is at
            // most CHUNK. WCSLIB reads and writes the mapped elements, which
            // are below width.
            let result = unsafe {
                native::wcsr_tab_transform(
                    self.native.as_ptr(),
                    c_int::from(inverse),
                    status.len() as c_int,
                    width as c_int,
                    finite.as_ptr(),
                    output.as_mut_ptr(),
                    row_status.as_mut_ptr(),
                    &mut error,
                )
            };
            if result != 0 {
                let function = if inverse { "tabs2x" } else { "tabx2s" };
                return Err(table_error(function, result, error));
            }
            for ((row, status), &invalid) in output
                .chunks_exact_mut(width)
                .zip(status.iter_mut())
                .zip(&row_status)
            {
                if *status == 0
                    && (invalid != 0 || map.iter().any(|&element| !row[element].is_finite()))
                {
                    *status = all;
                }
                if *status != 0 {
                    row.fill(f64::NAN);
                }
            }
        }
        Ok(())
    }

    #[cfg(not(wcslib_fixes))]
    fn has_single_index(&self) -> bool {
        // SAFETY: self owns a struct that is set up with at least one axis.
        unsafe {
            native::wcsr_tab_axes(self.as_ptr()) == 1
                && !native::wcsr_tab_index(self.as_ptr(), 0).is_null()
        }
    }

    /// Whether two tables have the same axes and values within `tolerance`.
    /// Wraps `tabcmp`.
    ///
    /// The tolerance is the largest allowed absolute difference of reference
    /// values, index vectors and coordinates. NaN equals NaN.
    #[doc(alias = "tabcmp")]
    #[must_use]
    pub fn approx_eq(&self, other: &Self, tolerance: f64) -> bool {
        let (first, second) = (self.coords(), other.coords());
        // tabcmp does not see a difference between NaN and other values.
        first.len() == second.len()
            && first
                .iter()
                .zip(second)
                .all(|(first, second)| first.is_nan() == second.is_nan())
            // SAFETY: both values own a struct that is set up. WCSLIB
            // compares with half of the argument. The smallest positive
            // number stands for zero, for which NaN would differ from NaN.
            && unsafe {
                native::wcsr_tab_equal(
                    self.as_ptr(),
                    other.as_ptr(),
                    (2.0 * tolerance).max(f64::MIN_POSITIVE),
                )
            } != 0
    }

    /// WCSLIB's print-out of the struct, for diagnostics. Wraps `tabprt`.
    #[doc(alias = "tabprt")]
    #[must_use]
    pub fn to_text(&self) -> String {
        // SAFETY: self owns a struct that is set up.
        ffi::capture(|| unsafe { native::wcsr_tab_print(self.as_ptr()) }).1
    }
}

/// Exclusive upper bound of the row elements.
const MAX_WIDTH: c_int = 32;

fn is_table_value(value: f64) -> bool {
    value.abs() <= MAX_VALUE
}

/// Check the shape and values of a coordinate array.
fn check_coordinates(axes: usize, lengths: &[usize], coords: &[f64]) -> Result<(), Error> {
    if lengths.contains(&0) {
        return Err(Error::InvalidArgument("a table axis has no elements"));
    }
    // WCSLIB counts array elements, and twice as many extrema, with an int.
    let count = lengths
        .iter()
        .try_fold(axes, |count, &length| count.checked_mul(length))
        .filter(|&count| count <= c_int::MAX as usize / 2)
        .ok_or(Error::InvalidArgument("the coordinate array is too large"))?;
    if coords.len() != count {
        return Err(Error::InvalidArgument(
            "the coordinate array does not match the table axes",
        ));
    }
    if coords
        .iter()
        .any(|&value| !value.is_nan() && !is_table_value(value))
    {
        return Err(Error::InvalidArgument(
            "the coordinate array has infinities",
        ));
    }
    Ok(())
}

/// Check that an index vector is monotonic and not constant.
fn check_index(index: &[f64]) -> Result<(), Error> {
    let [first, .., last] = index else {
        return match index {
            [value] if is_table_value(*value) => Ok(()),
            _ => Err(Error::InvalidArgument("an index vector is not finite")),
        };
    };
    if !index.iter().all(|&value| is_table_value(value)) {
        return Err(Error::InvalidArgument("an index vector is not finite"));
    }
    let monotonic = if first < last {
        index.is_sorted()
    } else {
        first > last && index.is_sorted_by(|a, b| a >= b)
    };
    if monotonic {
        Ok(())
    } else {
        Err(Error::InvalidArgument("an index vector is not monotonic"))
    }
}

fn table_error(function: &'static str, status: c_int, error: ShimError) -> Error {
    // SAFETY: the shim returns a static string or null for any integer.
    let text = unsafe { ffi::status_text(native::wcsr_tab_text(status)) };
    error
        .into_library_error(function, ErrorKind::InvalidTable, status, &text)
        .into()
}

impl PartialEq for Tabular {
    fn eq(&self, other: &Self) -> bool {
        self.approx_eq(other, 0.0)
    }
}

impl Clone for Tabular {
    /// Deep copy, see [`Tabular::try_clone`].
    ///
    /// # Panics
    ///
    /// Panics if WCSLIB cannot allocate the copy.
    fn clone(&self) -> Self {
        self.try_clone()
            .unwrap_or_else(|error| panic!("could not copy the table: {error}"))
    }
}

impl Drop for Tabular {
    #[doc(alias = "tabfree")]
    fn drop(&mut self) {
        // SAFETY: self is the only owner of the struct.
        unsafe { native::wcsr_tab_free(self.native.as_ptr()) }
    }
}

impl fmt::Debug for Tabular {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tabular")
            .field("axes", &self.axes())
            .field("coords", &self.coords())
            .finish()
    }
}

mod native {
    use std::ffi::{c_char, c_double, c_int, c_void};

    use crate::ffi::ShimError;

    /// Status of the shim if it could not allocate.
    pub const NO_MEMORY: c_int = -1;

    unsafe extern "C" {
        pub fn wcsr_tab_new(
            axes: c_int,
            lengths: *const c_int,
            map: *const c_int,
            crval: *const c_double,
            index: *const *const c_double,
            coord: *const c_double,
            output: *mut *mut c_void,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_tab_copy(
            source: *const c_void,
            output: *mut *mut c_void,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_tab_free(tab: *mut c_void);
        pub fn wcsr_tab_text(status: c_int) -> *const c_char;
        pub fn wcsr_tab_axes(tab: *const c_void) -> c_int;
        pub fn wcsr_tab_lengths(tab: *const c_void) -> *const c_int;
        pub fn wcsr_tab_map(tab: *const c_void) -> *const c_int;
        pub fn wcsr_tab_crval(tab: *const c_void) -> *const c_double;
        pub fn wcsr_tab_index(tab: *const c_void, axis: c_int) -> *const c_double;
        pub fn wcsr_tab_coord(tab: *const c_void) -> *const c_double;
        pub fn wcsr_tab_equal(
            first: *const c_void,
            second: *const c_void,
            tolerance: c_double,
        ) -> c_int;
        pub fn wcsr_tab_print(tab: *const c_void);
        pub fn wcsr_tab_transform(
            tab: *mut c_void,
            inverse: c_int,
            count: c_int,
            width: c_int,
            input: *const c_double,
            output: *mut c_double,
            row_status: *mut c_int,
            error: *mut ShimError,
        ) -> c_int;
    }
}

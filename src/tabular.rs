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
//! assert!(world.all_valid());
//! assert_eq!(world.values()[0], 0.21);
//! assert!((world.values()[1] - 1.25e-6).abs() < 1e-18);
//! # Ok::<(), wcslib_rust::Error>(())
//! ```
//!
//! # Tables of a FITS header
//!
//! A FITS header with `CTYPEi = 'xxxx-TAB'` names binary tables that hold the
//! arrays. [`WcsParams::table_requests`] lists them, any FITS reader loads
//! them, and [`WcsParams::load_tables`] connects the two:
//!
//! ```
//! use wcslib_rust::tabular::TableData;
//! use wcslib_rust::{Error, PixelOrigin, WcsParams, header};
//!
//! # fn main() -> Result<(), Error> {
//! let cards = header::cards([
//!     "CTYPE1  = 'WAVE-TAB'",
//!     "CRPIX1  = 1.0",
//!     "CRVAL1  = 1.0",
//!     "PS1_0   = 'WCS-TABLE'",
//!     "PS1_1   = 'WAVELENGTH'",
//! ])?;
//! let mut params = WcsParams::from_header_cards(&cards)?;
//! params.load_tables(|request| {
//!     assert_eq!((request.extname.as_str(), request.extver), ("WCS-TABLE", 1));
//!     assert_eq!(request.column, "WAVELENGTH");
//!     // Read this column with a FITS library.
//!     Ok(TableData::new([4.0e-7, 5.0e-7, 7.0e-7], [1, 3]))
//! })?;
//! let wcs = params.into_wcs()?;
//! let world = wcs.pixel_to_world(&[2.5], PixelOrigin::OneBased)?;
//! assert!((world.values()[0] - 6.0e-7).abs() < 1e-18);
//! # Ok(())
//! # }
//! ```
//!
//! # Not included
//!
//! `tabsize` and `tabenq` report internal state of the C struct. `tabperr` prints
//! what [`Error`] shows. `fits_read_wcstab` needs CFITSIO.
//! [`WcsParams::load_tables`] takes the arrays from any FITS reader.

use std::error::Error as StdError;
use std::ffi::{c_int, c_void};
use std::fmt;
use std::ptr::{self, NonNull};

use crate::coordinates::{Coordinates, Status};
use crate::error::{Error, ErrorKind, Unsupported};
use crate::ffi::{self, ShimError};
use crate::params::WcsParams;
use crate::wcs::Wcs;

/// Largest number of axes of one table.
///
/// The cost of a transform grows by up to a factor of 4 per axis.
pub const MAX_TABLE_AXES: usize = 8;

/// Largest number of lookup tables of a WCS. WCSLIB has one digit for the
/// number of the table in its code of an axis type.
const MAX_TABLES: usize = 10;

/// Bound of the magnitude of table values. Differences stay finite.
const MAX_VALUE: f64 = 1e300;

/// Values per call into WCSLIB, enough for 64 rows of the largest width.
const SCRATCH: usize = 2048;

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
    /// assert_eq!(world.values(), [0.5, 77.0, 7.0]);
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
        ffi::init()?;
        if axes.is_empty() || axes.len() > MAX_TABLE_AXES {
            return Err(Error::invalid("axes", "needs 1 to 8 table axes"));
        }
        let lengths: Vec<usize> = axes.iter().map(|axis| axis.length).collect();
        check_coordinates(axes.len(), &lengths, coords)?;
        let mut map = Vec::with_capacity(axes.len());
        for (position, axis) in axes.iter().enumerate() {
            let element = c_int::try_from(axis.element.unwrap_or(position))
                .ok()
                .filter(|&element| element < MAX_WIDTH)
                .ok_or(Error::invalid("axes", "has a row element above 31"))?;
            if map.contains(&element) {
                return Err(Error::invalid(
                    "axes",
                    "has two table axes for the same row element",
                ));
            }
            map.push(element);
            if !is_table_value(axis.reference) {
                return Err(Error::invalid(
                    "axes",
                    "has a reference value that is not finite",
                ));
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
        // SAFETY: self owns a struct that is set up.
        unsafe { Self::copy_from_ptr(self.as_ptr(), self.width) }
    }

    /// # Safety
    ///
    /// `source` must point to a `struct tabprm` that is set up and maps to
    /// row elements below `width`.
    unsafe fn copy_from_ptr(source: *const c_void, width: usize) -> Result<Self, Error> {
        let mut output = ptr::null_mut();
        let mut error = ShimError::new();
        // SAFETY: guaranteed by the caller.
        let status = unsafe { native::wcsr_tab_copy(source, &mut output, &mut error) };
        Self::adopt("tabcpy", status, output, error, width)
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
    pub fn coordinates(&self) -> &[f64] {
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
    /// invalid if an element is NaN or infinite, if it is more than half an element outside the table or if a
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
    /// WCSLIB searches the table for the first solution. It extrapolates only
    /// tables with one axis.
    ///
    /// The search can take very long in a table with several axes whose world
    /// coordinates nearly depend on each other. For a table in which two
    /// coordinates are equal everywhere, the time for a point that lies off
    /// this line by `d` grows as `1 / d`, to more than ten seconds for `1e-7`.
    ///
    /// # Errors
    ///
    /// As for [`Self::intermediate_to_world`].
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
        status: &mut [Status],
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
        status: &mut [Status],
    ) -> Result<(), Error> {
        self.transform(world, intermediate, status, true)
    }

    fn allocate(&self, input: &[f64], inverse: bool) -> Result<Coordinates, Error> {
        let mut output = Coordinates::new(input.len(), self.width);
        let (values, status) = output.slices();
        self.transform(input, values, status, inverse)?;
        Ok(output)
    }

    fn transform(
        &self,
        input: &[f64],
        output: &mut [f64],
        status: &mut [Status],
        inverse: bool,
    ) -> Result<(), Error> {
        let width = self.width;
        if !input.len().is_multiple_of(width) {
            return Err(Error::invalid("input", "is not a whole number of rows"));
        }
        if output.len() != input.len() || status.len() != input.len() / width {
            return Err(Error::invalid(
                "output",
                "does not match the length of the input",
            ));
        }
        // SAFETY: self owns a struct that is set up, with one element per axis
        // that nothing changes while self is borrowed.
        let map = unsafe {
            let axes = native::wcsr_tab_axes(self.as_ptr()) as usize;
            std::slice::from_raw_parts(native::wcsr_tab_map(self.as_ptr()), axes)
        };
        let all = map.iter().fold(0, |mask, &element| mask | 1 << element);
        let rows = SCRATCH / width;
        let mut finite = [0.0; SCRATCH];
        let mut row_status = [0; SCRATCH];
        for ((input, output), status) in input
            .chunks(rows * width)
            .zip(output.chunks_mut(rows * width))
            .zip(status.chunks_mut(rows))
        {
            // Replace rows that WCSLIB must not see, and flag them below.
            let finite = &mut finite[..input.len()];
            finite.copy_from_slice(input);
            for (row, status) in finite.chunks_exact_mut(width).zip(status.iter_mut()) {
                *status = Status::of_input(row);
                if !status.is_valid() {
                    row.fill(0.0);
                }
            }
            // Elements that WCSLIB leaves alone: copies of the input, and NaN
            // for a solution that it does not store.
            output.copy_from_slice(input);
            for row in output.chunks_exact_mut(width) {
                map.iter()
                    .for_each(|&element| row[element as usize] = f64::NAN);
            }
            let mut error = ShimError::new();
            // SAFETY: the struct is set up. WCSLIB writes scratch members that
            // no reference points to, and the type is not Sync. All arrays
            // have the size of this chunk, which has at most SCRATCH values.
            // WCSLIB reads and writes the mapped elements, which are below
            // width.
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
                if status.is_valid() && invalid != 0 {
                    *status = Status::from_wcslib(all);
                }
                if status.is_valid() {
                    *status = Status::of_output(row);
                }
                if !status.is_valid() {
                    row.fill(f64::NAN);
                }
            }
        }
        Ok(())
    }

    /// Whether two tables have the same axes and values within `tolerance`.
    /// Wraps `tabcmp`.
    ///
    /// The tolerance is the largest allowed absolute difference of reference
    /// values, index vectors and coordinates. NaN equals NaN.
    #[doc(alias = "tabcmp")]
    #[must_use]
    pub fn approx_eq(&self, other: &Self, tolerance: f64) -> bool {
        let (first, second) = (self.coordinates(), other.coordinates());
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

    /// WCSLIB's printout of all members, for diagnosis. Wraps `tabprt`.
    ///
    /// The text contains memory addresses and changes between versions.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Allocation`] without memory for the text.
    #[doc(alias = "tabprt")]
    pub fn describe(&self) -> Result<String, Error> {
        // SAFETY: self owns a struct that is set up.
        let ((), text) = ffi::describe(|| unsafe { native::wcsr_tab_print(self.as_ptr()) })?;
        Ok(text)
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
        return Err(Error::invalid("axes", "has a table axis without elements"));
    }
    // WCSLIB counts array elements, and twice as many extrema, with an int.
    let count = lengths
        .iter()
        .try_fold(axes, |count, &length| count.checked_mul(length))
        .filter(|&count| count <= c_int::MAX as usize / 2)
        .ok_or(Error::invalid("coordinates", "are too many"))?;
    if coords.len() != count {
        return Err(Error::invalid("coordinates", "do not match the table axes"));
    }
    if coords
        .iter()
        .any(|&value| !value.is_nan() && !is_table_value(value))
    {
        return Err(Error::invalid("coordinates", "must not be infinite"));
    }
    Ok(())
}

/// Check that an index vector is monotonic and not constant.
fn check_index(index: &[f64]) -> Result<(), Error> {
    let [first, .., last] = index else {
        return match index {
            [value] if is_table_value(*value) => Ok(()),
            _ => Err(Error::invalid("index", "must be finite")),
        };
    };
    if !index.iter().all(|&value| is_table_value(value)) {
        return Err(Error::invalid("index", "must be finite"));
    }
    let monotonic = if first < last {
        index.is_sorted()
    } else {
        first > last && index.is_sorted_by(|a, b| a >= b)
    };
    if monotonic {
        Ok(())
    } else {
        Err(Error::invalid("index", "must be monotonic"))
    }
}

fn table_error(function: &'static str, status: c_int, error: ShimError) -> Error {
    // SAFETY: the shim returns a static string or null for any integer.
    let text = unsafe { ffi::status_text(native::wcsr_tab_text(status)) };
    // SAFETY: the shim accepts any integer.
    let kind = ErrorKind::from_shim(unsafe { native::wcsr_tab_kind(status) });
    error
        .into_library_error(function, kind, status, &text)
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
            .field("coords", &self.coordinates())
            .finish()
    }
}

/// The kind of array that a [`TableRequest`] asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TableArray {
    /// The coordinate array of a table.
    Coordinates,
    /// The index vector of one table axis.
    Index,
}

/// An array in a FITS binary table that a WCS with `-TAB` axes needs. Wraps
/// `struct wtbarr`.
///
/// Read the cell of [`column`](Self::column) in [`row`](Self::row) of the
/// extension with this name, version and level, convert it to `f64`, and pass
/// it to [`WcsParams::supply_table`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[doc(alias = "wtbarr")]
#[non_exhaustive]
pub struct TableRequest {
    /// `EXTNAME` of the binary table extension, from `PSi_0`.
    pub extname: String,
    /// `EXTVER` of the extension, from `PVi_1`.
    pub extver: i32,
    /// `EXTLEVEL` of the extension, from `PVi_2`.
    pub extlevel: i32,
    /// `TTYPEn` of the column, from `PSi_1` or `PSi_2`.
    pub column: String,
    /// Row of the binary table, counted from 1. Always the first.
    pub row: usize,
    /// The kind of array.
    pub kind: TableArray,
    /// FITS axis number `i` of the WCS, counted from 1. For a coordinate
    /// array, the first axis that uses the table.
    pub fits_axis: usize,
    /// Zero-based index of the axis within the table, `PVi_3` minus one.
    pub table_axis: usize,
    /// Number of dimensions of the array: 1 for an index vector, and one more
    /// than the number of table axes for a coordinate array.
    pub dimensions: usize,
    /// Zero-based number of the lookup table in the WCS.
    pub table: usize,
}

impl fmt::Display for TableRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "column {} of {} (EXTVER {}, EXTLEVEL {}) for axis {}",
            self.column, self.extname, self.extver, self.extlevel, self.fits_axis
        )
    }
}

/// An array read from a FITS binary table.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TableData {
    /// The array elements in FITS order: the first dimension varies fastest.
    pub values: Vec<f64>,
    /// The lengths in the order of the FITS keyword `TDIMn`, first dimension
    /// first. This is the reverse of a NumPy shape.
    pub shape: Vec<usize>,
}

impl TableData {
    /// Array elements and lengths, both in FITS order.
    #[must_use]
    pub fn new(values: impl Into<Vec<f64>>, shape: impl Into<Vec<usize>>) -> Self {
        Self {
            values: values.into(),
            shape: shape.into(),
        }
    }
}

/// # Lookup tables
///
/// A header with `-TAB` axes names arrays in binary table extensions of the
/// same FITS file. This crate does not read FITS files. After parsing, load
/// the arrays that [`Self::table_requests`] lists and pass them to
/// [`Self::supply_table`], or do both with [`Self::load_tables`]. See the
/// [module documentation](crate::tabular#tables-of-a-fits-header).
impl WcsParams {
    /// The arrays that are still missing, in the order to supply them. Wraps
    /// the `wtb` member of `struct wcsprm`.
    #[doc(alias = "wtbarr")]
    #[doc(alias = "wtb")]
    #[must_use]
    pub fn table_requests(&self) -> Vec<TableRequest> {
        // A copied struct has no wtb, so use the parameters of the axes.
        let mut requests = Vec::new();
        for table in 0..self.table_count() {
            let view = self.table_view(table);
            let request = |axis: usize, table_axis: usize, kind, dimensions, column| TableRequest {
                extname: self.table_text(axis, 0),
                extver: self.table_number(axis, 1),
                extlevel: self.table_number(axis, 2),
                column,
                row: 1,
                kind,
                fits_axis: axis,
                table_axis,
                dimensions,
                table,
            };
            // Pairs of WCS axis, counted from 1, and zero-based table axis.
            let mut axes: Vec<(usize, usize)> =
                view.map.iter().map(|&axis| axis + 1).zip(0..).collect();
            axes.sort_unstable();
            if let Some(&(axis, table_axis)) = axes.first()
                && !view.has_coordinates
            {
                let dimensions = axes.len() + 1;
                let column = self.table_text(axis, 1);
                requests.push(request(
                    axis,
                    table_axis,
                    TableArray::Coordinates,
                    dimensions,
                    column,
                ));
            }
            for (axis, table_axis) in axes {
                let column = self.table_text(axis, 2);
                if !column.is_empty() && !view.has_index[table_axis] {
                    requests.push(request(axis, table_axis, TableArray::Index, 1, column));
                }
            }
        }
        requests
    }

    /// Supply one array of [`Self::table_requests`]. WCSLIB gets a copy.
    ///
    /// The shape of a coordinate array is `[M, K1, ..., KM]` for `M` table axes. `[K1]` is
    /// accepted for a table with one axis. The shape of an index vector is
    /// the length of its table axis.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if the request does not belong to
    /// this WCS or was supplied before, for an index vector before the
    /// coordinate array of its table, for a wrong shape, and for values that
    /// [`Tabular::new`] refuses. The WCS is unchanged then.
    pub fn supply_table(&mut self, request: &TableRequest, data: &TableData) -> Result<(), Error> {
        let TableData { values, shape } = data;
        if !self.table_requests().contains(request) {
            return Err(Error::invalid("request", "is not one of this WCS"));
        }
        let view = self.table_view(request.table);
        let mut error = ShimError::new();
        let status = match request.kind {
            TableArray::Coordinates => {
                let axes = view.map.len();
                let lengths = match &shape[..] {
                    [_] if axes == 1 => shape,
                    [first, lengths @ ..] if *first == axes && lengths.len() == axes => lengths,
                    _ => {
                        return Err(Error::invalid(
                            "data",
                            "has a shape that does not match the table axes",
                        ));
                    }
                };
                check_coordinates(axes, lengths, values)?;
                let lengths: Vec<c_int> = lengths.iter().map(|&length| length as c_int).collect();
                // SAFETY: the table exists and has no coordinate array yet.
                // There is one length per table axis, and values has the
                // number of elements they imply. The shim copies both.
                unsafe {
                    native::wcsr_wcs_supply_coord(
                        self.as_mut_ptr(),
                        request.table as c_int,
                        lengths.as_ptr(),
                        values.as_ptr(),
                        &mut error,
                    )
                }
            }
            TableArray::Index => {
                if !view.has_coordinates {
                    return Err(Error::invalid(
                        "request",
                        "needs the coordinate array of this table first",
                    ));
                }
                let axis = request.table_axis;
                if shape[..] != [view.lengths[axis]] || values.len() != view.lengths[axis] {
                    return Err(Error::invalid(
                        "data",
                        "has a length that does not match the coordinate array",
                    ));
                }
                check_index(values)?;
                // SAFETY: the table axis exists and has no index vector yet.
                // values has its length. The shim copies the values.
                unsafe {
                    native::wcsr_wcs_supply_index(
                        self.as_mut_ptr(),
                        request.table as c_int,
                        axis as c_int,
                        values.as_ptr(),
                        &mut error,
                    )
                }
            }
        };
        match status {
            0 => Ok(()),
            native::NO_MEMORY => Err(Error::Allocation),
            _ => Err(table_error("tabmem", status, error)),
        }
    }

    /// Load all missing arrays with `load`, to set up the WCS afterwards.
    ///
    /// This is the place to plug in a FITS reader. `load` can use `?` on any
    /// error. Without `-TAB` axes it is not called. If a `-TAB` axis belongs to
    /// no table yet, [`Self::find_tables`] runs first, and all arrays are loaded.
    ///
    /// Load the tables before [`Self::fix`], of which some fixers need them.
    ///
    /// ```
    /// use wcslib_rust::tabular::TableData;
    /// use wcslib_rust::{Error, WcsParams, header};
    ///
    /// # fn main() -> Result<(), Error> {
    /// let text = "CTYPE1  = 'WAVE-TAB'\nPS1_0   = 'T'\nPS1_1   = 'WAVELENGTH'";
    /// let mut params = WcsParams::from_header_cards(&header::cards(text.lines())?)?;
    /// let error = params.load_tables(|request| {
    ///     // Read the column with a FITS library. Here the file does not exist.
    ///     let values = std::fs::read(format!("no such file {}", request.column))?;
    ///     Ok(TableData::new(values.into_iter().map(f64::from).collect::<Vec<_>>(), [1, 3]))
    /// });
    /// assert!(matches!(error, Err(Error::TableNotLoaded { .. })));
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::TableNotLoaded`] with the text of the first error of
    /// `load`, or an error of this crate as it is. Also returns the errors of
    /// [`Self::find_tables`] and [`Self::supply_table`].
    #[doc(alias = "fits_read_wcstab")]
    pub fn load_tables(
        &mut self,
        mut load: impl FnMut(&TableRequest) -> Result<TableData, Box<dyn StdError + Send + Sync>>,
    ) -> Result<(), Error> {
        self.supply_tables(&mut |request| {
            load(request).map_err(|error| match error.downcast::<Error>() {
                Ok(error) => *error,
                Err(error) => Error::TableNotLoaded {
                    table: request.to_string(),
                    reason: error.to_string(),
                },
            })
        })
    }

    fn supply_tables<E: From<Error>>(
        &mut self,
        load: &mut impl FnMut(&TableRequest) -> Result<TableData, E>,
    ) -> Result<(), E> {
        if self.has_axis_without_table() {
            self.find_tables()?;
        }
        for request in self.table_requests() {
            let data = load(&request)?;
            self.supply_table(&request, &data)?;
        }
        Ok(())
    }

    /// Whether a `-TAB` axis belongs to no lookup table.
    fn has_axis_without_table(&self) -> bool {
        let mapped: Vec<usize> = (0..self.table_count())
            .flat_map(|table| self.table_view(table).map)
            .collect();
        self.ctype()
            .iter()
            .enumerate()
            .any(|(axis, ctype)| ctype.get(4..8) == Some("-TAB") && !mapped.contains(&axis))
    }

    /// Load all missing arrays with `load`, then set up the WCS.
    ///
    /// As [`Self::load_tables`] and [`Self::into_wcs`], for a caller with an error
    /// type of its own. Both `load` and this method return it, so the closure has
    /// to name it, as in `Ok::<_, MyError>(data)`.
    ///
    /// # Errors
    ///
    /// Returns the first error of `load`, or an error of
    /// [`Self::supply_table`] or [`Self::into_wcs`].
    #[doc(alias = "fits_read_wcstab")]
    pub fn into_wcs_with_tables<E: From<Error>>(
        mut self,
        mut load: impl FnMut(&TableRequest) -> Result<TableData, E>,
    ) -> Result<Wcs, E> {
        self.supply_tables(&mut load)?;
        Ok(self.into_wcs()?)
    }

    /// Derive the lookup tables again after a change of `CTYPE`, `CRVAL`,
    /// `PV` or `PS`. Wraps `wcstab`.
    ///
    /// Parsing a header does this already. Call it before
    /// [`Self::table_requests`] for a WCS with `-TAB` axes that is built from
    /// scratch, and after [`set_ps`](Self::set_ps) or [`set_pv`](Self::set_pv)
    /// named other arrays, which discards the tables. All arrays have to be
    /// supplied afterwards.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] if the parameters of the `-TAB` axes are
    /// incomplete or inconsistent.
    #[doc(alias = "wcstab")]
    pub fn find_tables(&mut self) -> Result<(), Error> {
        let mut error = ShimError::new();
        // SAFETY: self owns an initialized struct. The setters keep the axis
        // numbers of the parameters in range.
        match unsafe { native::wcsr_wcs_find_tables(self.as_mut_ptr(), &mut error) } {
            0 => Ok(()),
            status => Err(ffi::wcshdr_error("wcstab", status, error)),
        }
    }

    /// Zero-based WCS axes of each lookup table.
    pub(crate) fn table_axes(&self) -> Vec<Vec<usize>> {
        (0..self.table_count())
            .map(|table| self.table_view(table).map)
            .collect()
    }

    /// The last parameter `PSi_m` of an axis, counted from 1, or empty text.
    fn table_text(&self, axis: usize, index: usize) -> String {
        self.ps()
            .into_iter()
            .rfind(|card| (card.fits_axis, card.index) == (axis, index))
            .map_or(String::new(), |card| card.value)
    }

    /// The last parameter `PVi_m` of an axis as a number. The default is 1.
    fn table_number(&self, axis: usize, index: usize) -> i32 {
        self.pv()
            .into_iter()
            .rfind(|card| (card.fits_axis, card.index) == (axis, index))
            .map_or(1, |card| (card.value + 0.5) as i32)
    }

    /// Change the parameters with `set`. Discard the lookup tables if they
    /// belong to other parameters.
    pub(crate) fn keep_tables_in_step(
        &mut self,
        set: impl FnOnce(&mut Self) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if self.table_count() == 0 {
            return set(self);
        }
        let axes: Vec<usize> = (0..self.table_count())
            .flat_map(|table| self.table_view(table).map)
            .map(|axis| axis + 1)
            .collect();
        let names = |params: &Self| -> Vec<_> {
            axes.iter()
                .map(|&axis| {
                    (
                        [0, 1, 2].map(|index| params.table_text(axis, index)),
                        [1, 2, 3].map(|index| params.table_number(axis, index)),
                    )
                })
                .collect()
        };
        let before = names(self);
        set(self)?;
        if names(self) != before {
            // SAFETY: self owns an initialized struct with its tables.
            unsafe { native::wcsr_wcs_drop_tables(self.as_mut_ptr()) };
        }
        Ok(())
    }

    fn table_view(&self, table: usize) -> TableView {
        assert!(table < self.table_count(), "number of a lookup table");
        // SAFETY: the table exists. WCSLIB allocated its map and lengths with
        // one element per axis, and the map holds axes of the WCS.
        unsafe {
            let table = native::wcsr_wcs_table(self.as_ptr(), table as c_int);
            let axes = native::wcsr_tab_axes(table) as usize;
            let to_usize = |values: *const c_int| {
                std::slice::from_raw_parts(values, axes)
                    .iter()
                    .map(|&value| value as usize)
                    .collect()
            };
            TableView {
                map: to_usize(native::wcsr_tab_map(table)),
                lengths: to_usize(native::wcsr_tab_lengths(table)),
                has_coordinates: !native::wcsr_tab_coord(table).is_null(),
                has_index: (0..axes)
                    .map(|axis| !native::wcsr_tab_index(table, axis as c_int).is_null())
                    .collect(),
            }
        }
    }
}

struct TableView {
    map: Vec<usize>,
    lengths: Vec<usize>,
    has_coordinates: bool,
    has_index: Vec<bool>,
}

/// Check that every `-TAB` axis has a complete table. For [`WcsParams::into_wcs`]
/// and the other functions that set up the struct.
pub(crate) fn check_tables(params: &WcsParams) -> Result<(), Error> {
    let tables: Vec<TableView> = (0..params.table_count())
        .map(|table| params.table_view(table))
        .collect();
    if tables.len() > MAX_TABLES {
        return Err(Error::Unsupported(Unsupported::TooManyTables));
    }
    if tables.iter().any(|table| table.map.len() > MAX_TABLE_AXES) {
        return Err(Error::Unsupported(Unsupported::TooManyTableAxes));
    }
    let requests = params.table_requests();
    if params.has_axis_without_table() || !requests.is_empty() {
        return Err(Error::MissingTables { requests });
    }
    Ok(())
}

impl Wcs {
    /// Copies of the lookup tables of the `-TAB` axes. Wraps the `tab` member
    /// of `struct wcsprm`.
    ///
    /// Row elements of these tables are the axes of the WCS.
    ///
    /// # Errors
    ///
    /// Returns an error if WCSLIB cannot allocate the copies.
    #[doc(alias = "tab")]
    pub fn to_tables(&self) -> Result<Vec<Tabular>, Error> {
        (0..self.table_count())
            .map(|table| {
                let width = self
                    .table_view(table)
                    .map
                    .iter()
                    .max()
                    .map_or(0, |axis| axis + 1);
                // SAFETY: the table exists, and wcsset has set it up.
                unsafe {
                    Tabular::copy_from_ptr(
                        native::wcsr_wcs_table(self.as_ptr(), table as c_int),
                        width,
                    )
                }
            })
            .collect()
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
        pub fn wcsr_tab_kind(status: c_int) -> c_int;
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
        pub fn wcsr_wcs_table(wcs: *const c_void, index: c_int) -> *const c_void;
        pub fn wcsr_wcs_find_tables(wcs: *mut c_void, error: *mut ShimError) -> c_int;
        pub fn wcsr_wcs_drop_tables(wcs: *mut c_void);
        pub fn wcsr_wcs_supply_coord(
            wcs: *mut c_void,
            index: c_int,
            lengths: *const c_int,
            values: *const c_double,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_wcs_supply_index(
            wcs: *mut c_void,
            index: c_int,
            axis: c_int,
            values: *const c_double,
            error: *mut ShimError,
        ) -> c_int;
    }
}

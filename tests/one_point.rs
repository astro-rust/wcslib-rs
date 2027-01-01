//! The methods for one point: no allocation, and the results of a batch.

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use common::{cards, keyrec_cards};
use wcslib_rust::{CelestialWcs, Error, PixelOrigin, Status, Wcs};

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

/// The allocator of the system, with a count of the calls of this thread.
struct Counting;

// SAFETY: every call goes to the allocator of the system.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        // SAFETY: the caller keeps the contract of alloc.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: pointer comes from System.alloc with this layout.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn allocations<T>(run: impl FnOnce() -> T) -> (usize, T) {
    let before = ALLOCATIONS.get();
    let result = run();
    (ALLOCATIONS.get() - before, result)
}

const ORIGINS: [PixelOrigin; 2] = [PixelOrigin::ZeroBased, PixelOrigin::OneBased];
const SKY: &str = "CTYPE1  = 'RA---TAN'\nCTYPE2  = 'DEC--TAN'\nCRVAL1  = 83.0\nCRVAL2  = 22.0\n\
                   CDELT1  = -0.1\nCDELT2  = 0.1";

#[test]
fn one_point_allocates_nothing() {
    let wcs = Wcs::from_header_cards(&cards(SKY)).unwrap();
    let sky = CelestialWcs::try_from(wcs.clone()).unwrap();
    for origin in ORIGINS {
        let (count, world) = allocations(|| sky.pixel_to_world_one([3.0, 4.0], origin));
        assert_eq!(count, 0);
        let (count, _) = allocations(|| sky.world_to_pixel_one(world.clone().unwrap(), origin));
        assert_eq!(count, 0);
        let (count, same) = allocations(|| wcs.pixel_to_world_one([3.0, 4.0], origin));
        assert_eq!((count, &same), (0, &world));
        let (count, _) = allocations(|| wcs.world_to_pixel_one(world.clone().unwrap(), origin));
        assert_eq!(count, 0);

        // Nor does an invalid point, or a call with slices of the caller.
        let (count, result) = allocations(|| sky.world_to_pixel_one([263.0, -22.0], origin));
        assert!(count == 0 && result.is_err());
        let (mut output, mut status) = ([[0.0; 2]; 200], [Status::VALID; 200]);
        let pixels = [[1.0, 2.0]; 200];
        let (count, result) =
            allocations(|| sky.pixel_to_world_into(&pixels, origin, &mut output, &mut status));
        assert!(count == 0 && result.is_ok());
    }
    // The counter works.
    assert!(allocations(|| sky.pixel_to_world(&[[3.0, 4.0]], ORIGINS[0])).0 > 0);
}

fn bits<const N: usize>(result: Result<[f64; N], Error>) -> Result<[u64; N], Error> {
    result.map(|values| values.map(f64::to_bits))
}

/// Compare both directions with a batch of one row and one of many rows.
fn check<const N: usize>(wcs: &Wcs, points: &[[f64; N]]) {
    for origin in ORIGINS {
        let flat = points.as_flattened();
        let batches = [
            wcs.pixel_to_world(flat, origin).unwrap(),
            wcs.world_to_pixel(flat, origin).unwrap(),
        ];
        for (index, &point) in points.iter().enumerate() {
            let one = [
                wcs.pixel_to_world_one(point, origin),
                wcs.world_to_pixel_one(point, origin),
            ];
            let single = [
                wcs.pixel_to_world(&point, origin).unwrap(),
                wcs.world_to_pixel(&point, origin).unwrap(),
            ];
            for ((one, batch), single) in one.into_iter().zip(&batches).zip(single) {
                let one = bits(one);
                for (result, index) in [(batch, index), (&single, 0)] {
                    let row = result.get(index).unwrap();
                    let row = row.map(|row| row.try_into().unwrap()).map_err(Error::from);
                    assert_eq!(one, bits(row), "{point:?}");
                }
            }
        }
    }
}

fn check_sky(wcs: &CelestialWcs, points: &[[f64; 2]]) {
    for origin in ORIGINS {
        let batches = [
            wcs.pixel_to_world(points, origin).unwrap(),
            wcs.world_to_pixel(points, origin).unwrap(),
        ];
        for (index, &point) in points.iter().enumerate() {
            let one = [
                wcs.pixel_to_world_one(point, origin),
                wcs.world_to_pixel_one(point, origin),
            ];
            let single = [
                wcs.pixel_to_world(&[point], origin).unwrap(),
                wcs.world_to_pixel(&[point], origin).unwrap(),
            ];
            for ((one, batch), single) in one.into_iter().zip(&batches).zip(single) {
                let one = bits(one);
                for (result, index) in [(batch, index), (&single, 0)] {
                    let row = result.get(index).unwrap().map_err(Error::from);
                    assert_eq!(one, bits(row), "{point:?}");
                }
            }
        }
    }
}

#[test]
fn one_point_is_a_batch_of_one() {
    let values = [
        -0.0,
        0.5,
        1.0,
        22.0,
        60.0,
        83.0,
        91.0,
        -95.0,
        263.0,
        1e5,
        1e300,
        f64::NAN,
        f64::INFINITY,
    ];
    let pairs: Vec<[f64; 2]> = values
        .iter()
        .flat_map(|&a| values.map(|b| [a, b]))
        .collect();
    let swapped = "CTYPE1  = 'DEC--SIN'\nCTYPE2  = 'RA---SIN'\nCRVAL1  = 40.0\nCRVAL2  = 10.0";
    let linear = "CTYPE1  = 'RA'\nCTYPE2  = 'DEC'\nCDELT2  = 2.0";
    for header in [
        cards(SKY),
        cards(swapped),
        cards(linear),
        keyrec_cards("TPV7.keyrec"),
    ] {
        let wcs = Wcs::from_header_cards(&header).unwrap();
        check(&wcs, &pairs);
        check_sky(&wcs.celestial().unwrap(), &pairs);
    }
    let cube = format!("{SKY}\nCTYPE3  = 'FREQ-LOG'\nCRVAL3  = 1.0E9\nCDELT3  = 1.0E6");
    let rows: Vec<[f64; 3]> = pairs
        .iter()
        .flat_map(|&[a, b]| [-1.0, 0.0, 1e9, f64::NAN].map(|c| [a, b, c]))
        .collect();
    check(&Wcs::from_header_cards(&cards(&cube)).unwrap(), &rows);

    let wcs = Wcs::builder(1).build().unwrap();
    assert!(wcs.pixel_to_world_one([1.0, 2.0], ORIGINS[0]).is_err());
}

/// A row of more axes than the smallest scratch arrays hold.
#[test]
fn many_axes() {
    for naxis in [7, 8, 9, 12] {
        let wcs = Wcs::builder(naxis).build().unwrap();
        assert!(wcs.pixel_to_world(&[], ORIGINS[1]).unwrap().is_empty());
        let row: Vec<f64> = (0..naxis).map(|axis| axis as f64).collect();
        let world = wcs.pixel_to_world(&row, ORIGINS[1]).unwrap();
        assert_eq!(world.values(), row);
    }
    let wcs = Wcs::builder(9).build().unwrap();
    assert_eq!(wcs.pixel_to_world_one([5.0; 9], ORIGINS[1]), Ok([5.0; 9]));
}

/// The smallest scratch arrays of a batch hold 16 rows.
#[test]
fn a_rejected_point_in_a_small_batch() {
    let sky = CelestialWcs::from_header_cards(&cards(SKY)).unwrap();
    for rows in [15, 16, 17] {
        for rejected in [0, 7, rows - 1] {
            let mut world = vec![[83.0, 22.0]; rows];
            world[rejected] = [263.0, -22.0];
            let pixels = sky.world_to_pixel(&world, ORIGINS[1]).unwrap();
            for (row, status) in pixels.status().iter().enumerate() {
                let expected = if row == rejected { 0b11 } else { 0 };
                assert_eq!(common::bits(&[*status]), [expected], "{row} of {rows}");
                let is_nan = pixels.values()[row].map(f64::is_nan);
                assert_eq!(is_nan, [row == rejected; 2], "{row} of {rows}");
            }
        }
    }
}

//! Measure the safe API against `benchmarks/direct.c` using the same inputs.
use std::hint::black_box;
use std::time::{Duration, Instant};

use wcslib_rust::{CelestialWcs, PixelOrigin};

fn measure(repeats: usize, mut run: impl FnMut()) -> Duration {
    let start = Instant::now();
    for _ in 0..repeats {
        run();
    }
    start.elapsed()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let target_rows = std::env::args()
        .nth(1)
        .map_or(Ok(250_000), |value| value.parse::<u32>())? as usize;
    if !(1..=i32::MAX as usize).contains(&target_rows) {
        return Err("supply a positive target row count that fits in int".into());
    }
    let header: Vec<[u8; 80]> = include_str!("tan.hdr")
        .lines()
        .map(|line| {
            let mut card = [b' '; 80];
            card[..line.len()].copy_from_slice(line.as_bytes());
            card
        })
        .collect();
    let parse_repeats = (target_rows / 250).max(1);
    let parse = measure(parse_repeats, || {
        black_box(CelestialWcs::from_fits_cards(black_box(&header)).unwrap());
    });
    println!(
        "parse_ns_per_header={:.1}",
        parse.as_secs_f64() * 1e9 / parse_repeats as f64
    );
    println!(
        "size repetitions forward_ns_per_row inverse_ns_per_row check_lon check_lat check_x check_y"
    );
    let mut wcs = CelestialWcs::from_fits_cards(&header)?;
    let origin = PixelOrigin::FitsOneBased;
    for size in [1, 16, 17, 32, 64, 128, 129, 1024, 1025, 100_000] {
        let repeats = (target_rows / size).max(1);
        let pixels: Vec<_> = (0..size)
            .map(|i| {
                [
                    32.0 + (i % 160) as f64 * 1.25,
                    32.0 + (i / 160 % 160) as f64 * 1.25,
                ]
            })
            .collect();
        let world: Vec<_> = wcs
            .pixel_to_world(&pixels, origin)?
            .into_iter()
            .collect::<Result<_, _>>()?;
        let back = wcs.world_to_pixel(&world, origin)?;
        let forward = measure(repeats, || {
            black_box(wcs.pixel_to_world(black_box(&pixels), origin).unwrap());
        });
        let inverse = measure(repeats, || {
            black_box(wcs.world_to_pixel(black_box(&world), origin).unwrap());
        });
        let rows = (size * repeats) as f64;
        let [lon, lat] = world[size - 1];
        let [x, y] = back[size - 1]?;
        println!(
            "{size} {repeats} {:.1} {:.1} {lon:.9} {lat:.9} {x:.9} {y:.9}",
            forward.as_secs_f64() * 1e9 / rows,
            inverse.as_secs_f64() * 1e9 / rows
        );
    }
    Ok(())
}

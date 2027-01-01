//! Measure the safe API against `benchmarks/direct.c` using the same inputs.
//!
//! The size `1` is a call of `pixel_to_world_one` or `world_to_pixel_one`. All
//! other rows are for the methods that return a new result, and `1-row` is such
//! a call with one row.
use std::hint::black_box;
use std::time::{Duration, Instant};

use wcslib_rust::{CelestialWcs, PixelOrigin, header};

fn measure(repeats: usize, mut run: impl FnMut()) -> Duration {
    let start = Instant::now();
    for _ in 0..repeats {
        run();
    }
    start.elapsed()
}

/// One line of the table: times per row, and results to compare with C.
fn print_row(
    label: &str,
    repeats: usize,
    rows: usize,
    times: [Duration; 2],
    [lon, lat]: [f64; 2],
    [x, y]: [f64; 2],
) {
    let [forward, inverse] = times.map(|time| time.as_secs_f64() * 1e9 / rows as f64);
    println!("{label} {repeats} {forward:.1} {inverse:.1} {lon:.9} {lat:.9} {x:.9} {y:.9}");
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let target_rows = std::env::args()
        .nth(1)
        .map_or(Ok(250_000), |value| value.parse::<u32>())? as usize;
    if !(1..=i32::MAX as usize).contains(&target_rows) {
        return Err("supply a positive target row count that fits in int".into());
    }
    let header = header::cards(include_str!("tan.hdr").lines())?;
    let parse_repeats = (target_rows / 250).max(1);
    let parse = measure(parse_repeats, || {
        black_box(CelestialWcs::from_header_cards(black_box(&header)).unwrap());
    });
    println!(
        "parse_ns_per_header={:.1}",
        parse.as_secs_f64() * 1e9 / parse_repeats as f64
    );
    println!(
        "size repetitions forward_ns_per_row inverse_ns_per_row check_lon check_lat check_x check_y"
    );
    let wcs = CelestialWcs::from_header_cards(&header)?;
    let origin = PixelOrigin::OneBased;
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
            .rows()
            .collect::<Result<_, _>>()?;
        let back = wcs.world_to_pixel(&world, origin)?;
        if size == 1 {
            let (pixel, sky) = (pixels[0], world[0]);
            let forward = measure(repeats, || {
                black_box(wcs.pixel_to_world_one(black_box(pixel), origin).unwrap());
            });
            let inverse = measure(repeats, || {
                black_box(wcs.world_to_pixel_one(black_box(sky), origin).unwrap());
            });
            let [lon, lat] = wcs.pixel_to_world_one(pixel, origin)?;
            let back = wcs.world_to_pixel_one(sky, origin)?;
            print_row("1", repeats, repeats, [forward, inverse], [lon, lat], back);
        }
        let forward = measure(repeats, || {
            black_box(wcs.pixel_to_world(black_box(&pixels), origin).unwrap());
        });
        let inverse = measure(repeats, || {
            black_box(wcs.world_to_pixel(black_box(&world), origin).unwrap());
        });
        let label = if size == 1 {
            "1-row".to_owned()
        } else {
            size.to_string()
        };
        print_row(
            &label,
            repeats,
            size * repeats,
            [forward, inverse],
            world[size - 1],
            back.values()[size - 1],
        );
    }
    Ok(())
}

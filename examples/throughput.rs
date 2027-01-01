//! Measure the wrapper on the same work as `benchmarks/direct.c`.
//!
//! `scripts/benchmark.py` runs both programs and compares them. Each line has
//! the image, the direction, the rows in each call, the form of the call, the
//! nanoseconds per row and the last result.
use std::hint::black_box;
use std::time::Instant;

use wcslib_rust::{CelestialWcs, PixelOrigin, Status, Wcs, header};

const ORIGIN: PixelOrigin = PixelOrigin::OneBased;
const ROWS: [usize; 4] = [1, 10, 1000, 100_000];

/// Time `run`, which transforms `rows` rows, for about `total` rows.
fn report(name: &str, rows: usize, form: &str, total: usize, last: &[f64], mut run: impl FnMut()) {
    let repeats = (total / rows).max(1);
    let start = Instant::now();
    for _ in 0..repeats {
        run();
    }
    let time = start.elapsed().as_secs_f64() * 1e9 / (repeats * rows) as f64;
    print!("{name} {rows} {form} {time:.1}");
    for value in last {
        print!(" {value:.9}");
    }
    println!();
}

/// Pixel `i` of a grid in the image, and its channel in the cube.
fn pixel(i: usize) -> [f64; 3] {
    [
        32.0 + (i % 160) as f64 * 1.25,
        32.0 + (i / 160 % 160) as f64 * 1.25,
        1.0 + (i % 64) as f64,
    ]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let total = std::env::args()
        .nth(1)
        .map_or(Ok(1_000_000), |value| value.parse::<u32>())? as usize;

    let tan = header::cards(include_str!("tan.hdr").lines())?;
    report("tan header", 1, "new", total / 250, &[], || {
        black_box(CelestialWcs::from_header_cards(black_box(&tan)).unwrap());
    });
    let cube = header::cards(include_str!("cube.hdr").lines())?;
    report("cube header", 1, "new", total / 250, &[], || {
        black_box(Wcs::from_header_cards(black_box(&cube)).unwrap());
    });

    let image = CelestialWcs::from_header_cards(&tan)?;
    for rows in ROWS {
        let pixels: Vec<[f64; 2]> = (0..rows).map(pixel).map(|[x, y, _]| [x, y]).collect();
        let world = image.pixel_to_world(&pixels, ORIGIN)?.into_values();
        let back = image.world_to_pixel(&world, ORIGIN)?.into_values();
        let (mut output, mut status) = (vec![[0.0; 2]; rows], vec![Status::VALID; rows]);

        let (name, last) = ("tan forward", &world[rows - 1]);
        if rows == 1 {
            report(name, rows, "one", total, last, || {
                black_box(image.pixel_to_world_one(black_box(pixels[0]), ORIGIN)).unwrap();
            });
        }
        report(name, rows, "into", total, last, || {
            let pixels = black_box(&pixels);
            image
                .pixel_to_world_into(pixels, ORIGIN, &mut output, &mut status)
                .unwrap();
            black_box(&output);
        });
        report(name, rows, "new", total, last, || {
            black_box(image.pixel_to_world(black_box(&pixels), ORIGIN).unwrap());
        });

        let (name, last) = ("tan inverse", &back[rows - 1]);
        if rows == 1 {
            report(name, rows, "one", total, last, || {
                black_box(image.world_to_pixel_one(black_box(world[0]), ORIGIN)).unwrap();
            });
        }
        report(name, rows, "into", total, last, || {
            let world = black_box(&world);
            image
                .world_to_pixel_into(world, ORIGIN, &mut output, &mut status)
                .unwrap();
            black_box(&output);
        });
        report(name, rows, "new", total, last, || {
            black_box(image.world_to_pixel(black_box(&world), ORIGIN).unwrap());
        });
    }

    let cube = Wcs::from_header_cards(&cube)?;
    for rows in ROWS {
        let pixels: Vec<f64> = (0..rows).flat_map(pixel).collect();
        let world = cube.pixel_to_world(&pixels, ORIGIN)?.into_values();
        let back = cube.world_to_pixel(&world, ORIGIN)?.into_values();
        let (mut output, mut status) = (vec![0.0; 3 * rows], vec![Status::VALID; rows]);

        let (name, last) = ("cube forward", &world[3 * (rows - 1)..]);
        if rows == 1 {
            let point = [pixels[0], pixels[1], pixels[2]];
            report(name, rows, "one", total, last, || {
                black_box(cube.pixel_to_world_one(black_box(point), ORIGIN)).unwrap();
            });
        }
        report(name, rows, "into", total, last, || {
            let pixels = black_box(&pixels);
            cube.pixel_to_world_into(pixels, ORIGIN, &mut output, &mut status)
                .unwrap();
            black_box(&output);
        });
        report(name, rows, "new", total, last, || {
            black_box(cube.pixel_to_world(black_box(&pixels), ORIGIN).unwrap());
        });

        let (name, last) = ("cube inverse", &back[3 * (rows - 1)..]);
        if rows == 1 {
            let point = [world[0], world[1], world[2]];
            report(name, rows, "one", total, last, || {
                black_box(cube.world_to_pixel_one(black_box(point), ORIGIN)).unwrap();
            });
        }
        report(name, rows, "into", total, last, || {
            let world = black_box(&world);
            cube.world_to_pixel_into(world, ORIGIN, &mut output, &mut status)
                .unwrap();
            black_box(&output);
        });
        report(name, rows, "new", total, last, || {
            black_box(cube.world_to_pixel(black_box(&world), ORIGIN).unwrap());
        });
    }
    Ok(())
}

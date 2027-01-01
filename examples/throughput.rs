//! Measure the wrapper on the same work as `benchmarks/direct.c`.
//!
//! `scripts/benchmark.py` runs both programs and compares them. Each line has
//! the image, the direction, the rows per call, the form of the call and the
//! nanoseconds per row. With `--check`, print the coordinates instead.
use std::hint::black_box;
use std::time::Instant;

use wcslib::{CelestialWcs, PixelOrigin, Status, Wcs, header};

const ORIGIN: PixelOrigin = PixelOrigin::OneBased;
const ROWS: [usize; 4] = [1, 10, 1000, 100_000];

/// Time `run`, which transforms `rows` rows, for about `total` rows.
fn report(name: &str, rows: usize, form: &str, total: usize, mut run: impl FnMut()) {
    let repeats = (total / rows).max(1);
    let start = Instant::now();
    for _ in 0..repeats {
        run();
    }
    let time = start.elapsed().as_secs_f64() * 1e9 / (repeats * rows) as f64;
    println!("{name} {rows} {form} {time:.1}");
}

/// Compare the two batch methods and print every coordinate for comparison with C.
fn check(name: &str, values: &[f64], output: &[f64], status: &[Status]) {
    assert!(
        status.iter().all(|row| row.is_valid()),
        "{name}: invalid row"
    );
    assert_eq!(values.len(), output.len(), "{name}");
    print!("{name} {}", status.len());
    for (index, (&value, &other)) in values.iter().zip(output).enumerate() {
        assert!(
            value.is_finite() && value == other,
            "{name} value {index}: {value} and {other}"
        );
        print!(" {value:?}");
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
    let arg = std::env::args().nth(1);
    let check_only = arg.as_deref() == Some("--check");
    let total = match arg.as_deref() {
        None | Some("--check") => 1_000_000,
        Some(rows) => rows.parse::<u32>()? as usize,
    };

    let tan = header::cards(include_str!("tan.hdr").lines())?;
    if !check_only {
        report("tan header", 1, "new", total / 250, || {
            black_box(CelestialWcs::from_header_cards(black_box(&tan)).unwrap());
        });
    }
    let cube = header::cards(include_str!("cube.hdr").lines())?;
    if !check_only {
        report("cube header", 1, "new", total / 250, || {
            black_box(Wcs::from_header_cards(black_box(&cube)).unwrap());
        });
    }

    let image = CelestialWcs::from_header_cards(&tan)?;
    for rows in ROWS {
        let pixels: Vec<[f64; 2]> = (0..rows).map(pixel).map(|[x, y, _]| [x, y]).collect();
        let world = image.pixel_to_world(&pixels, ORIGIN)?;
        assert!(!check_only || world.all_valid(), "tan forward: invalid row");
        let world = world.into_values();
        let back = image.world_to_pixel(&world, ORIGIN)?;
        assert!(!check_only || back.all_valid(), "tan inverse: invalid row");
        let back = back.into_values();
        let (mut output, mut status) = (vec![[0.0; 2]; rows], vec![Status::VALID; rows]);

        if check_only {
            image.pixel_to_world_into(&pixels, ORIGIN, &mut output, &mut status)?;
            check(
                "tan forward",
                world.as_flattened(),
                output.as_flattened(),
                &status,
            );
            image.world_to_pixel_into(&world, ORIGIN, &mut output, &mut status)?;
            check(
                "tan inverse",
                back.as_flattened(),
                output.as_flattened(),
                &status,
            );
            if rows == 1 {
                assert_eq!(image.pixel_to_world_one(pixels[0], ORIGIN)?, world[0]);
                assert_eq!(image.world_to_pixel_one(world[0], ORIGIN)?, back[0]);
            }
            continue;
        }

        let name = "tan forward";
        if rows == 1 {
            report(name, rows, "one", total, || {
                black_box(image.pixel_to_world_one(black_box(pixels[0]), ORIGIN)).unwrap();
            });
        }
        report(name, rows, "into", total, || {
            let pixels = black_box(&pixels);
            image
                .pixel_to_world_into(pixels, ORIGIN, &mut output, &mut status)
                .unwrap();
            black_box(&output);
        });
        report(name, rows, "new", total, || {
            black_box(image.pixel_to_world(black_box(&pixels), ORIGIN).unwrap());
        });

        let name = "tan inverse";
        if rows == 1 {
            report(name, rows, "one", total, || {
                black_box(image.world_to_pixel_one(black_box(world[0]), ORIGIN)).unwrap();
            });
        }
        report(name, rows, "into", total, || {
            let world = black_box(&world);
            image
                .world_to_pixel_into(world, ORIGIN, &mut output, &mut status)
                .unwrap();
            black_box(&output);
        });
        report(name, rows, "new", total, || {
            black_box(image.world_to_pixel(black_box(&world), ORIGIN).unwrap());
        });
    }

    let cube = Wcs::from_header_cards(&cube)?;
    for rows in ROWS {
        let pixels: Vec<f64> = (0..rows).flat_map(pixel).collect();
        let world = cube.pixel_to_world(&pixels, ORIGIN)?;
        assert!(
            !check_only || world.all_valid(),
            "cube forward: invalid row"
        );
        let world = world.into_values();
        let back = cube.world_to_pixel(&world, ORIGIN)?;
        assert!(!check_only || back.all_valid(), "cube inverse: invalid row");
        let back = back.into_values();
        let (mut output, mut status) = (vec![0.0; 3 * rows], vec![Status::VALID; rows]);

        if check_only {
            cube.pixel_to_world_into(&pixels, ORIGIN, &mut output, &mut status)?;
            check("cube forward", &world, &output, &status);
            cube.world_to_pixel_into(&world, ORIGIN, &mut output, &mut status)?;
            check("cube inverse", &back, &output, &status);
            if rows == 1 {
                let point = cube.pixel_to_world_one(pixel(0), ORIGIN)?;
                assert_eq!(point, world.as_slice());
                assert_eq!(cube.world_to_pixel_one(point, ORIGIN)?, back.as_slice());
            }
            continue;
        }

        let name = "cube forward";
        if rows == 1 {
            let point = [pixels[0], pixels[1], pixels[2]];
            report(name, rows, "one", total, || {
                black_box(cube.pixel_to_world_one(black_box(point), ORIGIN)).unwrap();
            });
        }
        report(name, rows, "into", total, || {
            let pixels = black_box(&pixels);
            cube.pixel_to_world_into(pixels, ORIGIN, &mut output, &mut status)
                .unwrap();
            black_box(&output);
        });
        report(name, rows, "new", total, || {
            black_box(cube.pixel_to_world(black_box(&pixels), ORIGIN).unwrap());
        });

        let name = "cube inverse";
        if rows == 1 {
            let point = [world[0], world[1], world[2]];
            report(name, rows, "one", total, || {
                black_box(cube.world_to_pixel_one(black_box(point), ORIGIN)).unwrap();
            });
        }
        report(name, rows, "into", total, || {
            let world = black_box(&world);
            cube.world_to_pixel_into(world, ORIGIN, &mut output, &mut status)
                .unwrap();
            black_box(&output);
        });
        report(name, rows, "new", total, || {
            black_box(cube.world_to_pixel(black_box(&world), ORIGIN).unwrap());
        });
    }
    Ok(())
}

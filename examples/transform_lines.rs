//! Convert coordinates that are given on the standard input.
//!
//! Each line has a direction, a file with one header card per line, and the
//! coordinates of one point. Pixels count from 1, as in FITS.
//!
//! ```text
//! $ echo "pixel_to_world examples/tan.hdr 128.5 128.5" |
//!     cargo run --example transform_lines
//! 83.0 22.0
//! ```
//!
//! The comparison with the FITS WCS papers in the repository uses this program.

use std::collections::HashMap;
use std::error::Error;
use std::{fs, io};

use wcslib_rust::{PixelOrigin, Wcs, header};

fn main() -> Result<(), Box<dyn Error>> {
    let mut headers = HashMap::new();
    for line in io::stdin().lines() {
        let line = line?;
        let mut words = line.split_whitespace();
        let (Some(direction), Some(path)) = (words.next(), words.next()) else {
            return Err(format!("expected a direction and a header: {line}").into());
        };
        let input = words.map(str::parse).collect::<Result<Vec<f64>, _>>()?;
        if !headers.contains_key(path) {
            let cards = header::cards(fs::read_to_string(path)?.lines())?;
            let wcs = Wcs::from_header_cards(&cards).map_err(|e| format!("{path}: {e}"))?;
            headers.insert(path.to_owned(), wcs);
        }
        let wcs = &headers[path];
        if input.len() != wcs.naxis() {
            return Err(format!("expected {} coordinates: {line}", wcs.naxis()).into());
        }
        let output = match direction {
            "pixel_to_world" => wcs.pixel_to_world(&input, PixelOrigin::OneBased)?,
            "world_to_pixel" => wcs.world_to_pixel(&input, PixelOrigin::OneBased)?,
            _ => return Err(format!("unknown direction: {direction}").into()),
        };
        for row in output.rows() {
            match row {
                // `{:?}` writes as many digits as are needed to read the same number.
                Ok(values) => println!(
                    "{}",
                    values
                        .iter()
                        .map(|v| format!("{v:?}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
                Err(error) => println!("invalid: {error}"),
            }
        }
    }
    Ok(())
}

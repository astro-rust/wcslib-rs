//! Describe an image by its keyword values, write the header and read it back.

use wcslib_rust::header::WriteOptions;
use wcslib_rust::{PixelOrigin, Wcs};

fn main() -> Result<(), wcslib_rust::Error> {
    let wcs = Wcs::builder(2)
        .ctype(["RA---TAN", "DEC--TAN"])
        .crpix([512.5, 512.5]) // The center of 1024 x 1024 pixels.
        .crval([83.63, 22.01])
        .cdelt([-0.01, 0.01])
        .radesys("ICRS")
        .build()?;

    // Short numbers to look at.
    let text = wcs.to_header_string_with(&WriteOptions::new().readable())?;
    for card in text.as_bytes().chunks(80) {
        println!("{}", String::from_utf8_lossy(card).trim_end());
    }

    // All digits for a file.
    let copy = Wcs::from_header_cards(&wcs.to_header()?)?;
    let corner = [0.0, 0.0];
    let sky = copy.pixel_to_world_one(corner, PixelOrigin::ZeroBased)?;
    assert_eq!(sky, wcs.pixel_to_world_one(corner, PixelOrigin::ZeroBased)?);
    println!("First pixel: RA {:.6} deg, Dec {:.6} deg", sky[0], sky[1]);
    Ok(())
}

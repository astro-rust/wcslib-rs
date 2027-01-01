//! Convert example TAN image pixels to ICRS right ascension and declination.

use wcslib_rust::{CelestialWcs, PixelOrigin};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The sample lists one FITS card per line. Pad each card to 80 bytes.
    let cards = include_str!("tan.hdr")
        .lines()
        .map(|line| {
            let mut card = [b' '; 80];
            let text = card.get_mut(..line.len()).ok_or("FITS card is too long")?;
            text.copy_from_slice(line.as_bytes());
            Ok(card)
        })
        .collect::<Result<Vec<_>, &str>>()?;
    let wcs = CelestialWcs::from_header_cards(&cards)?;

    let pixels = [
        [127.5, 127.5], // Reference point at FITS CRPIX = (128.5, 128.5).
        [137.5, 127.5],
        [127.5, 137.5],
        [f64::NAN, 127.5], // Demonstrate a recoverable coordinate error.
    ];
    let sky = wcs.pixel_to_world(&pixels, PixelOrigin::ZeroBased)?;

    println!("Zero-based pixels to ICRS coordinates");
    println!(
        "{:>8} {:>8} {:>13} {:>13}",
        "x [px]", "y [px]", "RA [deg]", "Dec [deg]"
    );
    for ([x, y], row) in pixels.into_iter().zip(sky.rows()) {
        match row {
            Ok([ra, dec]) => println!("{x:8.1} {y:8.1} {ra:13.6} {dec:13.6}"),
            Err(error) => println!("{x:8.1} {y:8.1} {error}"),
        }
    }
    Ok(())
}

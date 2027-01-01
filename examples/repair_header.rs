//! Read a header that departs from the FITS standard, and report every change.
//!
//! Pass the path of a text file with one card per line to check your own header.

use wcslib_rust::{Wcs, header};

const HEADER: &str = "\
CTYPE1  = 'RA---GLS'
CTYPE2  = 'DEC--GLS'
CUNIT1  = 'DEG'
CUNIT2  = 'DEG'
CRPIX01 = 64.0
CRVAL1  = 83.63
CRVAL2  = 22.01
CDELT1  = -0.1
CDELT2  = 0.1
RADECSYS= 'FK5'
DATE-OBS= '31/12/99'";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let text = match std::env::args_os().nth(1) {
        Some(path) => std::fs::read_to_string(path)?,
        None => HEADER.to_owned(),
    };
    let cards = header::cards(text.lines())?;
    if let Err(error) = Wcs::from_header_cards(&cards) {
        println!("Strict: {error}\n");
    }

    // `WcsHeader` and `WcsParams::fix` do the same in separate steps.
    let (wcs, repairs) = Wcs::from_header_cards_lenient(&cards)?;
    println!("Lenient:\n{repairs}\n\nAxes:");
    for axis in wcs.axes() {
        println!("  {} [{}], {:?}", axis.ctype, axis.unit, axis.kind);
    }
    Ok(())
}

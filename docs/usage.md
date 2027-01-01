# Usage

## Read a header and convert positions

`from_header_bytes` takes the header as a FITS reader returns it: 80 bytes per card,
without line breaks. For text with one card per line, use `header::cards`.

```rust
use wcslib::{CelestialWcs, PixelOrigin, header};

const HEADER: &str = "\
CTYPE1  = 'RA---TAN'
CTYPE2  = 'DEC--TAN'
CRPIX1  = 100.0
CRPIX2  = 50.0
CRVAL1  = 83.63
CRVAL2  = 22.01
CDELT1  = -0.01
CDELT2  = 0.01";

fn main() -> Result<(), wcslib::Error> {
    let wcs = CelestialWcs::from_header_cards(&header::cards(HEADER.lines())?)?;

    // One position, in degrees.
    let [ra, dec] = wcs.pixel_to_world_one([99.0, 49.0], PixelOrigin::ZeroBased)?;
    assert!((ra - 83.63).abs() < 1e-10 && (dec - 22.01).abs() < 1e-10);

    // Many positions. A bad row does not stop the others.
    let sky = [[83.63, 22.01], [263.63, -22.01]];
    for row in wcs.world_to_pixel(&sky, PixelOrigin::ZeroBased)?.rows() {
        match row {
            Ok([x, y]) => println!("{x:.1} {y:.1}"),
            Err(error) => println!("{error}"),
        }
    }
    Ok(())
}
```

## Cut out a part of an image

```rust
use wcslib::{PixelOrigin, Wcs, image::PixelSlice};

fn main() -> Result<(), wcslib::Error> {
    let image = Wcs::builder(2)
        .ctype(["RA---TAN", "DEC--TAN"])
        .crpix([512.0, 512.0])
        .crval([83.63, 22.01])
        .cdelt([-0.01, 0.01])
        .build()?;
    // Starts at column 400 and row 300, counted from 0.
    let cutout = image.slice(&[PixelSlice::new(400.0), PixelSlice::new(300.0)])?;
    let a = image.pixel_to_world_one([410.0, 320.0], PixelOrigin::ZeroBased)?;
    let b = cutout.pixel_to_world_one([10.0, 20.0], PixelOrigin::ZeroBased)?;
    assert!((a[0] - b[0]).abs() < 1e-10 && (a[1] - b[1]).abs() < 1e-10);

    // The WCS cards of the cut-out, 80 characters each, without line breaks.
    let cards = cutout.to_header_string()?; // CelestialWcs: as_wcs().to_header_string()
    assert_eq!(cards.len() % 80, 0);
    Ok(())
}
```

## Use the spectral axis of a cube

```rust
use wcslib::{PixelOrigin, Wcs};

fn main() -> Result<(), wcslib::Error> {
    let cube = Wcs::builder(3)
        .ctype(["RA---TAN", "DEC--TAN", "FREQ"])
        .cunit(["deg", "deg", "GHz"])
        .crval([83.63, 22.01, 1.4])
        .cdelt([-0.01, 0.01, 0.001])
        .build()?;
    let [frequency] = cube.spectral()?.pixel_to_world_one([3.0], PixelOrigin::OneBased)?;
    assert!((frequency - 1.403e9).abs() < 1e-3); // Hz, not GHz
    Ok(())
}
```

## Repair an old header

```rust
use wcslib::{CelestialWcs, header};

fn main() -> Result<(), wcslib::Error> {
    let text = "CTYPE1  = 'RA---TAN'\nCTYPE2  = 'DEC--TAN'\nRADECSYS= 'FK5'\nCRPIX01 = 64.0";
    let cards = header::cards(text.lines())?;
    let (wcs, repairs) = CelestialWcs::from_header_cards_lenient(&cards)?;
    println!("{repairs}");
    assert_eq!(wcs.radesys(), Some("FK5")); // from RADECSYS
    assert_eq!(repairs.rejected.len(), 1); // CRPIX01 is dropped
    Ok(())
}
```

Cards it cannot read are dropped and listed. Check the report, positions may move.

## Handle errors

| What fails | Result |
| --- | --- |
| The call, such as a bad header | `Error`, with WCSLIB's message |
| One row of many | NaN and a `Status` for this row |
| An old form of a keyword, such as `RADECSYS` | `Error` that names the card. Use the lenient read |

## Conventions

| Subject | Convention |
| --- | --- |
| First pixel | You say it in each call: `ZeroBased` or `OneBased`. `CRPIX` counts from 1 |
| Axis order | `CelestialWcs`: always longitude, latitude. `Wcs`: as in the header |
| Units | Sky in degrees, spectral axes in SI units, except for `-TAB`. Table values and other axes keep their units. Check `wcs.cunit()` |
| Many rows | `&[[f64; 2]]` for the sky, otherwise one slice, row by row |
| Threads | Give each thread a clone: the types are `Send`, not `Sync` |

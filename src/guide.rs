//! How to do common tasks. Every example runs as a test.
//!
//! | Group | Tasks |
//! | --- | --- |
//! | Transform | [one position](#convert-a-pixel-to-the-sky-and-back), [many positions](#transform-many-positions), [several threads](#use-several-threads), [intermediate steps](#see-the-intermediate-steps) |
//! | Cubes | [sky plane](#take-the-sky-plane-of-a-cube), [spectral axis](#turn-channels-into-frequencies), [velocity](#express-a-spectral-axis-as-a-velocity), [select axes](#select-and-reorder-axes) |
//! | Headers | [build and write](#build-a-wcs-and-write-its-header), [repair](#repair-a-non-standard-header), [alternates](#read-an-alternate-representation), [update a header](#replace-the-wcs-of-a-header), [compare](#compare-two-wcs) |
//! | Special images | [SIP and TPV](#use-an-image-with-sip-or-tpv), [lookup tables](#load-the-tables-of-a--tab-axis), [event lists](#read-the-wcs-of-an-event-list) |
//! | Images | [pixel size and footprint](#pixel-size-and-footprint), [cut-outs and bins](#cut-out-and-binned-images) |
//! | Parts of WCSLIB | [units](#convert-units), [projections](#use-a-projection-on-its-own), [separations](#measure-a-separation-and-position-angle) |
//! | Coming from elsewhere | [arrays](#arrays-and-columns), [traps](#traps), [Astropy](#coming-from-astropy), [WCSLIB in C](#coming-from-wcslib-in-c), [what is wrapped](#what-is-wrapped) |
//!
//! # Convert a pixel to the sky and back
//!
//! [`CelestialWcs`] is the type for images. Sky positions are
//! `[longitude, latitude]` in degrees, also if the header has the latitude first.
//!
//! ```
//! use wcslib::{CelestialWcs, PixelOrigin};
//!
//! # let text = ["CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'", "CRPIX1  = 100.0", "CRPIX2  = 50.0",
//! #     "CRVAL1  = 83.63", "CRVAL2  = 22.01", "CDELT1  = -0.01", "CDELT2  = 0.01"];
//! # let bytes = wcslib::header::cards(text)?.concat();
//! // `bytes` is the header as a FITS reader returns it, 80 bytes per card.
//! let wcs = CelestialWcs::from_header_bytes(&bytes)?;
//! let [ra, dec] = wcs.pixel_to_world_one([99.0, 49.0], PixelOrigin::ZeroBased)?;
//! assert!((ra - 83.63).abs() < 1e-10 && (dec - 22.01).abs() < 1e-10);
//!
//! let [x, y] = wcs.world_to_pixel_one([ra, dec], PixelOrigin::ZeroBased)?;
//! assert!((x - 99.0).abs() < 1e-9 && (y - 49.0).abs() < 1e-9);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Take the sky plane of a cube
//!
//! [`Wcs::celestial`] returns a [`CelestialWcs`], wherever the sky axes are in the
//! cube. It is an error if they depend on another axis.
//!
//! ```
//! use wcslib::{PixelOrigin, Wcs};
//!
//! let cube = Wcs::builder(3)
//!     .ctype(["FREQ", "RA---TAN", "DEC--TAN"])
//!     .crval([1.4e9, 83.63, 22.01])
//!     .cdelt([1e6, -0.01, 0.01])
//!     .build()?;
//! let sky = cube.celestial()?;
//! let [ra, dec] = sky.pixel_to_world_one([0.0, 0.0], PixelOrigin::OneBased)?;
//! assert!((ra - 83.63).abs() < 1e-10 && (dec - 22.01).abs() < 1e-10);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Turn channels into frequencies
//!
//! [`Wcs::spectral`] keeps all spectral axes. This cube has one. WCSLIB
//! converts its frequency from GHz to Hz. Check [`cunit`](WcsParams::cunit).
//!
//! ```
//! use wcslib::{PixelOrigin, Wcs};
//!
//! let cube = Wcs::builder(3)
//!     .ctype(["RA---TAN", "DEC--TAN", "FREQ"])
//!     .cunit(["deg", "deg", "GHz"])
//!     .crpix([1.0, 1.0, 1.0])
//!     .crval([83.63, 22.01, 1.4])
//!     .cdelt([-0.01, 0.01, 0.001])
//!     .build()?;
//! let spectrum = cube.spectral()?;
//! let channels: Vec<f64> = (0..4).map(f64::from).collect();
//! let frequency = spectrum.pixel_to_world(&channels, PixelOrigin::ZeroBased)?;
//! assert_eq!(spectrum.cunit(), ["Hz"]);
//! assert!((frequency.values()[3] - 1.403e9).abs() < 1e-3);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Express a spectral axis as a velocity
//!
//! [`Wcs::translate_spectral`] changes the keywords, not the pixels. WCSLIB
//! chooses the algorithm, here `F2W` for channels of equal width in frequency.
//!
//! ```
//! use wcslib::spectral::SpectralVariable;
//! use wcslib::{PixelOrigin, Wcs};
//!
//! let mut spectrum = Wcs::builder(1)
//!     .ctype(["FREQ"])
//!     .crval([1.42e9])
//!     .cdelt([1e4])
//!     .restfrq(1.420405752e9)
//!     .build()?;
//! spectrum.translate_spectral(SpectralVariable::OpticalVelocity)?;
//! assert_eq!(spectrum.ctype(), ["VOPT-F2W"]);
//! let [velocity] = spectrum.pixel_to_world_one([0.0], PixelOrigin::OneBased)?;
//! assert!((velocity - 85_663.0).abs() < 1.0); // m/s
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Build a WCS and write its header
//!
//! [`Wcs::builder`] takes keyword values and returns the first mistake from
//! `build`. Use [`WcsParams`] for keywords that the builder does not have.
//!
//! ```
//! use wcslib::Wcs;
//!
//! let wcs = Wcs::builder(2)
//!     .ctype(["RA---TAN", "DEC--TAN"])
//!     .crpix([512.5, 512.5]) // counts from 1, as in FITS
//!     .crval([83.63, 22.01])
//!     .cdelt([-0.01, 0.01])
//!     .radesys("ICRS")
//!     .build()?;
//! let cards: Vec<[u8; 80]> = wcs.to_header()?;
//! assert_eq!(Wcs::from_header_cards(&cards)?.crval(), wcs.crval());
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Repair a non-standard header
//!
//! The short constructors refuse non-standard WCS keywords and units. The lenient
//! ones use what WCSLIB can interpret and return a report.
//!
//! ```
//! use wcslib::{CelestialWcs, header};
//!
//! let cards = header::cards([
//!     "CTYPE1  = 'RA---TAN'",
//!     "CTYPE2  = 'DEC--TAN'",
//!     "CUNIT1  = 'DEG'",
//!     "CUNIT2  = 'DEG'",
//!     "RADECSYS= 'FK5'",
//!     "CRPIX01 = 64.0",
//! ])?;
//! assert!(CelestialWcs::from_header_cards(&cards).is_err());
//! let (wcs, repairs) = CelestialWcs::from_header_cards_lenient(&cards)?;
//! println!("{repairs}");
//! assert_eq!(wcs.radesys(), Some("FK5"));
//! assert!(repairs.accepted[0].card.starts_with("RADECSYS"));
//! assert!(repairs.rejected[0].card.starts_with("CRPIX01")); // had no effect
//! assert!(repairs.fixes.is_changed()); // 'DEG' is now 'deg'
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! To choose each step, parse with [`WcsHeader`](crate::header::WcsHeader), then
//! [`WcsParams::fix`] and [`WcsParams::into_wcs`]. There are three levels:
//!
//! | [`ParseOptions`](crate::header::ParseOptions) | Accepts |
//! | --- | --- |
//! | `strict()` | The standard without its deprecated keywords |
//! | `standard()` | The standard with `CROTAn`, `EPOCH`, `VELREF` and `RESTFREQ` |
//! | `relaxed()` | Also all extensions that WCSLIB knows, such as `RADECSYS` and `CD001001` |
//!
//! What a level does not accept is ignored by the last two, or listed in
//! `rejected()` after `report_ignored()`. The [`header`](crate::header) module has the full table.
//!
//! # Read an alternate representation
//!
//! A header can describe its pixels several times. [`WcsHeader`](crate::header::WcsHeader) parses it once.
//!
//! ```
//! use wcslib::header::{self, ParseOptions, WcsHeader};
//!
//! let cards = header::cards([
//!     "CTYPE1  = 'RA---TAN'",
//!     "CTYPE2  = 'DEC--TAN'",
//!     "CTYPE1G = 'GLON-TAN'",
//!     "CTYPE2G = 'GLAT-TAN'",
//! ])?;
//! let header = WcsHeader::parse_cards(&cards, &ParseOptions::default())?;
//! let keys: String = header.alternates().map(char::from).collect();
//! assert_eq!(keys, " G"); // a space is the primary
//! let galactic = header.celestial('G')?; // `wcs('G')` for other axes than the sky
//! assert_eq!(galactic.longitude_ctype(), "GLON-TAN");
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Use an image with SIP or TPV
//!
//! The same as any other image: WCSLIB reads the coefficients and applies them in
//! both directions. [`distortion`](crate::distortion) lists the conventions.
//!
//! ```
//! use wcslib::{CelestialWcs, PixelOrigin, header};
//!
//! let cards = header::cards([
//!     "CTYPE1  = 'RA---TAN-SIP'",
//!     "CTYPE2  = 'DEC--TAN-SIP'",
//!     "CRVAL1  = 83.63",
//!     "CRVAL2  = 22.01",
//!     "CD1_1   = -0.001",
//!     "CD2_2   = 0.001",
//!     "A_ORDER = 2",
//!     "A_2_0   = 1.0E-5",
//!     "B_ORDER = 2",
//!     "B_0_2   = 2.0E-5",
//! ])?;
//! let wcs = CelestialWcs::from_header_cards(&cards)?;
//! let sky = wcs.pixel_to_world_one([300.0, 200.0], PixelOrigin::ZeroBased)?;
//! let [x, y] = wcs.world_to_pixel_one(sky, PixelOrigin::ZeroBased)?;
//! assert!((x - 300.0).abs() < 1e-6 && (y - 200.0).abs() < 1e-6);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Load the tables of a `-TAB` axis
//!
//! A `-TAB` axis keeps the units of its coordinate array, here nanometers.
//! Read the requested column from a binary table in the same FITS file.
//! The closure can use `?` on any error.
//!
//! ```
//! use wcslib::tabular::TableData;
//! use wcslib::{PixelOrigin, WcsParams, header};
//!
//! let cards = header::cards([
//!     "CTYPE1  = 'WAVE-TAB'",
//!     "CUNIT1  = 'nm'",
//!     "CRVAL1  = 1.0",
//!     "CRPIX1  = 1.0",
//!     "PS1_0   = 'WCS-TABLE'",
//!     "PS1_1   = 'WAVELENGTH'",
//! ])?;
//! let mut params = WcsParams::from_header_cards(&cards)?;
//! params.load_tables(|request| {
//!     assert_eq!((&*request.extname, &*request.column), ("WCS-TABLE", "WAVELENGTH"));
//!     // Lengths in the order of TDIMn, the reverse of a NumPy shape.
//!     Ok(TableData::new([400.0, 500.0, 700.0], [1, 3]))
//! })?;
//! let wcs = params.into_wcs()?;
//! let [wavelength] = wcs.pixel_to_world_one([2.5], PixelOrigin::OneBased)?;
//! assert_eq!(wcs.cunit(), ["nm"]);
//! assert_eq!(wavelength, 600.0); // Halfway between 500 and 700 nm.
//! assert_eq!(wcs.world_to_pixel_one([600.0], PixelOrigin::OneBased)?, [2.5]);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Transform many positions
//!
//! Pass all of them in one call. A bad row does not fail the call: its values are
//! NaN and its [`Status`] says why. The `_into` forms reuse your memory.
//!
//! ```
//! use wcslib::{PixelOrigin, Status, Wcs};
//!
//! # let wcs = Wcs::builder(3).ctype(["RA---TAN", "DEC--TAN", "FREQ"]).crval([83.63, 22.01, 1.4e9]).build()?;
//! // Three axes, so three values per row.
//! let pixels = [1.0, 1.0, 1.0, f64::NAN, 1.0, 1.0];
//! let world = wcs.pixel_to_world(&pixels, PixelOrigin::OneBased)?;
//! for row in world.rows() {
//!     match row {
//!         Ok(values) => println!("{values:?}"),
//!         Err(error) => println!("{error}"),
//!     }
//! }
//! assert!(!world.status()[1].is_valid());
//!
//! let (mut output, mut status) = ([0.0; 6], [Status::VALID; 2]);
//! wcs.pixel_to_world_into(&pixels, PixelOrigin::OneBased, &mut output, &mut status)?;
//! assert_eq!(output[..3], world.values()[..3]);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! [`CelestialWcs`] has the same methods with `&[[f64; 2]]` for its rows.
//!
//! # Use several threads
//!
//! A WCS can move to another thread, but not be shared, because WCSLIB writes to
//! it during a transform. Give each thread a clone.
//!
//! ```
//! use wcslib::{CelestialWcs, PixelOrigin, Wcs};
//!
//! # let wcs = Wcs::builder(2).ctype(["RA---TAN", "DEC--TAN"]).build()?;
//! let wcs = CelestialWcs::try_from(wcs)?;
//! let pixels = vec![[1.0, 2.0]; 10_000];
//! let parts: Vec<_> = std::thread::scope(|scope| {
//!     let transform = |chunk| {
//!         let wcs = wcs.clone();
//!         scope.spawn(move || wcs.pixel_to_world(chunk, PixelOrigin::ZeroBased))
//!     };
//!     let threads: Vec<_> = pixels.chunks(2_500).map(transform).collect();
//!     threads.into_iter().map(|thread| thread.join().unwrap()).collect()
//! });
//! assert_eq!(parts.len(), 4);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # See the intermediate steps
//!
//! [`Wcs::pixel_to_world_steps`] also returns the position in the plane of
//! projection and on the native sphere of the projection.
//!
//! ```
//! use wcslib::{PixelOrigin, Wcs};
//!
//! let wcs = Wcs::builder(2)
//!     .ctype(["RA---TAN", "DEC--TAN"])
//!     .crval([83.63, 22.01])
//!     .cdelt([-0.01, 0.01])
//!     .build()?;
//! let steps = wcs.pixel_to_world_steps(&[0.0, 100.0], PixelOrigin::OneBased)?;
//! assert_eq!(steps.intermediate(), [0.0, 1.0]); // degrees in the plane
//! let [_phi, theta] = steps.native()[0];
//! assert!((90.0 - theta - 1.0).abs() < 1e-3); // about 1 degree from the pole
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Select and reorder axes
//!
//! [`Wcs::select_axes`] takes axes by kind or by index, counted from 0. The second
//! value says where each new axis comes from.
//!
//! ```
//! use wcslib::axis::AxisKind;
//! use wcslib::{AxisSelector, Wcs};
//!
//! let wcs = Wcs::builder(4)
//!     .ctype(["STOKES", "FREQ", "GLON-CAR", "GLAT-CAR"])
//!     .build()?;
//! let (cube, origin) = wcs.select_axes(&[AxisSelector::Celestial, AxisSelector::Spectral])?;
//! assert_eq!(cube.ctype(), ["GLON-CAR", "GLAT-CAR", "FREQ"]);
//! assert_eq!(origin, [Some(2), Some(3), Some(1)]);
//! assert_eq!(cube.axes()[2].kind, AxisKind::Spectral);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Replace the WCS of a header
//!
//! [`to_header`](Wcs::to_header) writes only the WCS cards. Insert them into
//! [`other_cards`](crate::header::WcsHeader::other_cards) before `END` if present.
//! When writing a FITS file, add `END` if missing and pad the header with
//! spaces to a multiple of 36 cards (2880 bytes).
//!
//! ```
//! use wcslib::header::{self, ParseOptions, WcsHeader};
//!
//! # let old = header::cards(["SIMPLE  = T", "OBJECT  = 'M1'", "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'", "END"])?;
//! let header = WcsHeader::parse_cards(&old, &ParseOptions::default())?;
//! let mut params = header.params(' ')?;
//! params.set_crval(&[83.63, 22.01])?;
//! let wcs = params.into_wcs()?;
//!
//! let mut new = header.other_cards().to_vec();
//! let end = new.iter()
//!     .position(|card| card.starts_with(b"END     "))
//!     .unwrap_or(new.len());
//! new.splice(end..end, wcs.to_header()?);
//! # assert!(new.iter().any(|card| card.starts_with(b"OBJECT")));
//! # assert!(new.last().unwrap().starts_with(b"END     "));
//! assert_eq!(wcslib::Wcs::from_header_cards(&new)?.crval(), [83.63, 22.01]);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! | A written header | |
//! | --- | --- |
//! | Keeps | The transformation: numbers have 17 significant digits and read back unchanged |
//! | Changes | Celestial units to degrees and spectral units to SI (except `-TAB`), `CDi_j` and `CROTAi` to `PCi_j`, distortions other than SIP and TPV to `TPD` |
//! | Lacks | `NAXIS`, `END` and the arrays of `-TAB` axes |
//!
//! # Pixel size and footprint
//!
//! The image size is an argument, because a WCS does not know it. The
//! [`image`](crate::image) module has all such quantities.
//!
//! ```
//! use wcslib::image::ImageCorners;
//! use wcslib::{CelestialWcs, PixelOrigin, Wcs};
//!
//! let wcs = Wcs::builder(2)
//!     .ctype(["RA---TAN", "DEC--TAN"])
//!     .crpix([500.5, 250.5])
//!     .crval([83.63, 22.01])
//!     .cdelt([-0.01, 0.01]);
//! let wcs = CelestialWcs::try_from(wcs.build()?)?;
//! assert_eq!(wcs.pixel_scales(), [0.01, 0.01]); // degrees, at the reference point
//! let [x, _y] = wcs.pixel_scales_at([0.0, 0.0], PixelOrigin::ZeroBased)?;
//! assert!(x < 0.01); // a TAN image has smaller pixels away from it
//!
//! let corners = wcs.footprint([1000, 500], ImageCorners::PixelEdges)?;
//! let [ra, dec] = corners.values()[0]; // of the first pixel
//! assert!(ra > 83.63 && dec < 22.01);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Cut-out and binned images
//!
//! [`Wcs::slice`] and [`CelestialWcs::slice`] take one [`PixelSlice`](crate::image::PixelSlice)
//! per axis, in the order of the FITS axes. NumPy has the reverse order.
//!
//! ```
//! use wcslib::image::PixelSlice;
//! use wcslib::{CelestialWcs, PixelOrigin, Wcs};
//!
//! # let wcs = Wcs::builder(2).ctype(["RA---TAN", "DEC--TAN"]).crval([83.63, 22.01]).cdelt([-0.01, 0.01]);
//! # let wcs = CelestialWcs::try_from(wcs.build()?)?;
//! // `data[200:, 100:]` in NumPy.
//! let cutout = wcs.slice(&[PixelSlice::new(100.0), PixelSlice::new(200.0)])?;
//! let first = cutout.pixel_to_world_one([0.0, 0.0], PixelOrigin::ZeroBased)?;
//! let same = wcs.pixel_to_world_one([100.0, 200.0], PixelOrigin::ZeroBased)?;
//! assert!((first[0] - same[0]).abs() < 1e-10 && (first[1] - same[1]).abs() < 1e-10);
//!
//! // Sums of 2 x 2 pixels.
//! let binned = wcs.slice(&[PixelSlice::new(0.0).step(2.0); 2])?;
//! assert!((binned.pixel_scales()[0] - 0.02).abs() < 1e-12);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Compare two WCS
//!
//! [`Wcs::compare`] compares the values after the setup, within a tolerance. It
//! does not compare distortions.
//!
//! ```
//! use wcslib::Wcs;
//! use wcslib::compare::{CompareOptions, CrpixComparison};
//!
//! let map = Wcs::builder(2).crpix([1.0, 1.0]).build()?;
//! let tile = Wcs::builder(2).crpix([-511.0, 1.0]).build()?;
//! assert!(!map.compare(&tile, CompareOptions::new(), 0.0)?);
//!
//! // Tiles of one map differ by whole pixels.
//! let tiling = CompareOptions::new().crpix(CrpixComparison::Tiling);
//! assert!(map.compare(&tile, tiling, 0.0)?);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Read the WCS of an event list
//!
//! A table with one row per photon has the WCS in the keywords of its columns.
//! Image arrays in a table column work in the same way, with
//! [`image_array_params`](crate::header::WcsHeader::image_array_params).
//!
//! ```
//! use wcslib::header::{Location, ParseOptions, WcsHeader};
//! use wcslib::{CelestialWcs, PixelOrigin, Status, header};
//!
//! let cards = header::cards([
//!     "XTENSION= 'BINTABLE'",
//!     "TCTYP3  = 'RA---TAN'",
//!     "TCTYP4  = 'DEC--TAN'",
//!     "TCRVL3  = 83.63",
//!     "TCRVL4  = 22.01",
//!     "TCDLT3  = -0.001",
//!     "TCDLT4  = 0.001",
//! ])?;
//! let header = WcsHeader::parse_table_cards(&cards, &ParseOptions::standard())?;
//! let columns = vec![3, 4]; // X and Y are in these columns
//! assert_eq!(header.representations()[0].location, Location::PixelList { columns });
//! let wcs = CelestialWcs::try_from(header.pixel_list_params(' ')?.into_wcs()?)?;
//!
//! let (x, y) = ([0.0, 10.0], [0.0, 20.0]); // the values of the columns
//! let (mut ra, mut dec, mut status) = ([0.0; 2], [0.0; 2], [Status::VALID; 2]);
//! wcs.pixel_to_world_columns(&x, &y, PixelOrigin::OneBased, &mut ra, &mut dec, &mut status)?;
//! assert!((ra[0] - 83.63).abs() < 1e-10 && (dec[0] - 22.01).abs() < 1e-10);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Convert units
//!
//! [`conversion`](crate::units::conversion) and [`parse`](crate::units::parse) take
//! standard FITS units. [`translate`](crate::units::translate) corrects common other spellings first.
//!
//! ```
//! use wcslib::units::{self, AmbiguousUnits, Dimension};
//!
//! let to_si = units::conversion("km/s", "m/s")?;
//! assert_eq!(to_si.apply(2.5), 2500.0);
//! assert!(units::conversion("km/s", "Hz").is_err());
//!
//! let unit = units::translate("KM/SEC", AmbiguousUnits::KEEP)?.unit;
//! assert_eq!(unit, "km/s");
//! assert_eq!(units::parse(&unit)?.exponent(Dimension::Time), -1.0);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Use a projection on its own
//!
//! [`Projection`](crate::projection::Projection) maps between the plane and the
//! native sphere. [`Celestial`](crate::celestial::Celestial) adds the rotation to
//! the sky. Both work without a header.
//!
//! ```
//! use wcslib::projection::{Projection, ProjectionCode};
//!
//! // Conic equal area, standard parallels at 30 and 60 degrees.
//! let projection = Projection::builder(ProjectionCode::Coe)
//!     .parameter(1, 45.0) // PVi_1 of the latitude axis
//!     .parameter(2, 15.0)
//!     .build()?;
//! let plane = projection.native_to_plane(&[[10.0, 50.0]])?;
//! let native = projection.plane_to_native(plane.values())?;
//! assert!((native.values()[0][1] - 50.0).abs() < 1e-10);
//! # Ok::<(), wcslib::Error>(())
//! ```
//!
//! # Measure a separation and position angle
//!
//! [`sphere`](crate::sphere) works on `[longitude, latitude]` in degrees. Position
//! angles count from north through east.
//!
//! ```
//! use wcslib::sphere::{distance_and_position_angle, offset_by};
//!
//! let center = [83.63, 22.01];
//! let row = distance_and_position_angle(center, &[[83.63, 23.01]])[0];
//! assert!((row[0] - 1.0).abs() < 1e-10 && row[1].abs() < 1e-10);
//!
//! let west = offset_by(center, &[[0.5, -90.0]])[0]; // half a degree to the west
//! assert!(west[0] < center[0]);
//! ```
//!
//! # Arrays and columns
//!
//! [`Wcs`] takes `n * naxis` numbers, row by row. This is the memory order of a
//! NumPy array with the shape `(n, naxis)`.
//!
//! | You have | Pass or convert with |
//! | --- | --- |
//! | `Vec<[f64; 2]>` for [`Wcs`] | `points.as_flattened()` |
//! | `Vec<f64>` for [`CelestialWcs`] | `values.as_chunks::<2>().0` |
//! | `ndarray::Array2<f64>` in standard layout | `array.as_slice()` |
//! | A result for `ndarray` | `ArrayView2::from_shape((n, naxis), world.values())` |
//! | Separate columns for [`CelestialWcs`] | [`CelestialWcs::world_to_pixel_columns`], [`CelestialWcs::pixel_to_world_columns`] |
//!
//! ```
//! let points = vec![[1.0, 2.0], [3.0, 4.0]];
//! let flat: &[f64] = points.as_flattened();
//! assert_eq!(flat, [1.0, 2.0, 3.0, 4.0]);
//! assert_eq!(flat.as_chunks::<2>().0, points);
//! ```
//!
//! # Traps
//!
//! | Trap | What happens |
//! | --- | --- |
//! | Units change | Check [`cunit`](WcsParams::cunit) after setup. Celestial axes use degrees and spectral axes use SI, except for `-TAB` axes. All others keep their units |
//! | `CDELT` with TPV, TNX or ZPX | WCSLIB applies the polynomial before `CDELT`. With `CDELT` other than 1, some other programs differ. A `CD` matrix is unambiguous |
//! | Speed with distortions | WCSLIB transforms distorted coordinates one row at a time. Expect much more time per row |
//! | `CD` and `PC` in one header | Not allowed by the standard, but accepted. See [`MatrixForm`](crate::keywords::MatrixForm) |
//! | Header without a WCS | The short constructors return [`Error::NoPrimaryWcs`], where WCSLIB itself has a linear default |
//! | A part that is not there | An operation that needs it, such as [`Wcs::spectral`], returns an error. A view, such as [`Wcs::spectral_axis`], returns `None`. See [`error`](mod@crate::error) |
//! | Pixels outside the image | Valid: the image size does not limit a transform |
//!
//! # Coming from Astropy
//!
//! | Astropy | Here |
//! | --- | --- |
//! | `WCS(header)` | [`Wcs::from_header_bytes_lenient`], which also returns what it repaired. [`Wcs::from_header_bytes`] refuses such headers |
//! | `WCS(header, key='A')` | [`WcsHeader::wcs`](crate::header::WcsHeader::wcs)`('A')` |
//! | `WCS(header, fobj=hdulist)` | [`WcsParams::load_tables`] for `-TAB`. Distortions in lookup tables are not supported |
//! | `WCS(naxis=2)` | [`Wcs::builder`]`(2)` or [`WcsParams::new`]`(2)` |
//! | `w.all_pix2world(xy, 0)` | [`Wcs::pixel_to_world`]`(xy, PixelOrigin::ZeroBased)`, with the distortions |
//! | `w.wcs_pix2world(xy, 1)` | The same with `OneBased`. To leave out a SIP distortion, as this function does, remove its cards |
//! | `w.all_world2pix`, `w.wcs_world2pix` | [`Wcs::world_to_pixel`] |
//! | `w.pixel_to_world_values(x, y)` | [`Wcs::pixel_to_world_one`]`([x, y], PixelOrigin::ZeroBased)` |
//! | `w.world_to_pixel_values(ra, dec)` | [`Wcs::world_to_pixel_one`]`([ra, dec], PixelOrigin::ZeroBased)` |
//! | `w.pixel_to_world(x, y)` | No `SkyCoord`. Combine `[ra, dec]` with [`radesys`](WcsParams::radesys) and [`equinox`](WcsParams::equinox) |
//! | `w.celestial` | [`Wcs::celestial`]. Values are always `[longitude, latitude]` |
//! | `w.spectral` | [`Wcs::spectral`] |
//! | `w.sub([WCSSUB_CELESTIAL])` | [`Wcs::select_axes`]`(&[AxisSelector::Celestial])` |
//! | `w.to_header()` | [`Wcs::to_header`] |
//! | `w.fix()`, `w.wcs.fix()` | [`WcsParams::fix`] before [`into_wcs`](WcsParams::into_wcs) |
//! | `w.wcs.set()` | [`WcsParams::into_wcs`] |
//! | `w.wcs.sptr('VOPT-F2W')` | [`Wcs::translate_spectral`] |
//! | `w.wcs.mix(...)` | [`Wcs::solve_mixed`] |
//! | `w.wcs.compare(other)` | [`Wcs::compare`] |
//! | `w.wcs.ctype`, `crval`, `cdelt`, `restfrq`, ... | Methods of [`WcsParams`] with the same names, and `set_ctype`, ... `restfrq`, `restwav` and `velref` are `None` if they are not given, not 0 |
//! | `w.wcs.get_pv()`, `get_ps()` | [`WcsParams::pv`], [`WcsParams::ps`] |
//! | `w.wcs.lng`, `lat`, `spec` | [`Wcs::longitude_axis`], [`Wcs::latitude_axis`], [`Wcs::spectral_axis`], `None` instead of −1 |
//! | `w.wcs.axis_types` | [`Wcs::axes`] |
//! | `w.wcs.dateobs`, `mjdobs`, ... | [`WcsParams::time_keywords`] |
//! | `w.wcs.obsgeo`, `w.wcs.aux` | [`WcsParams::observer_keywords`], [`WcsParams::aux_keywords`] |
//! | `w.pixel_scale_matrix` | [`Linear::pixel_scale_matrix`](crate::linear::Linear::pixel_scale_matrix) of [`Wcs::to_linear`] |
//! | `proj_plane_pixel_scales(w)` | [`CelestialWcs::pixel_scales`]. With projection and distortion: [`pixel_scales_at`](CelestialWcs::pixel_scales_at) |
//! | `proj_plane_pixel_area(w)` | [`CelestialWcs::pixel_area`], [`pixel_area_at`](CelestialWcs::pixel_area_at) |
//! | `is_proj_plane_distorted(w)` | `!w.has_square_pixels(1e-5)`, see [`CelestialWcs::has_square_pixels`] |
//! | `local_partial_pixel_derivatives(w, ...)` | [`Wcs::pixel_derivatives`], [`CelestialWcs::pixel_derivatives`] |
//! | `w.calc_footprint()` | [`CelestialWcs::footprint`]`([nx, ny], ImageCorners::PixelCenters)`, always `[longitude, latitude]` |
//! | `w[10:, ::2]`, `w.slice(...)` | [`Wcs::slice`], in the order of the FITS axes. A start is not clipped to the image, and a step with SIP is an error |
//! | `pixel_to_pixel(w1, w2, ...)` | [`Wcs::pixel_to_pixel`], between equal celestial systems |
//! | `w.axis_correlation_matrix` | [`Wcs::axis_correlation`] |
//! | `w.wcs.print_contents()` | [`Wcs::describe`] |
//! | `w.naxis` | [`WcsParams::naxis`] |
//! | `w.wcs.has_cd()` | [`WcsParams::matrix_form`] |
//! | `w.wcs.piximg_matrix`, `cel`, `tab` | [`Wcs::to_linear`], [`Wcs::to_celestial`], [`Wcs::to_tables`] |
//! | Not included | `array_shape`, `pixel_shape`: a WCS here does not know the image size. `fit_wcs_from_points`, `add_stokes_axis_to_wcs`, `world_axis_physical_types`. Frames: `skycoord_to_pixel`, `pixel_to_skycoord`, `wcs_to_celestial_frame`, `obsgeo_to_frame` |
//!
//! # Coming from WCSLIB in C
//!
//! Search for the C name of a wrapped function, such as `wcsp2s` or `tanx2s`.
//!
//! | C | Here |
//! | --- | --- |
//! | `wcspih`, then `wcsset` | [`Wcs::from_header_cards`], or [`WcsHeader::parse_cards`](crate::header::WcsHeader::parse_cards) for all representations |
//! | `wcsbth` | [`WcsHeader::parse_table_cards`](crate::header::WcsHeader::parse_table_cards) |
//! | `wcsidx`, `wcsbdx` | [`WcsHeader::params`](crate::header::WcsHeader::params), [`image_array_params`](crate::header::WcsHeader::image_array_params), [`pixel_list_params`](crate::header::WcsHeader::pixel_list_params) |
//! | `wcsinit` | [`WcsParams::new`], [`Wcs::builder`] |
//! | `wcsset` | [`WcsParams::into_wcs`]. To change a value later, [`Wcs::into_params`] |
//! | `wcsp2s`, `wcss2p` | [`Wcs::pixel_to_world`], [`Wcs::world_to_pixel`] |
//! | `imgcrd`, `phi`, `theta` of `wcsp2s` | [`Wcs::pixel_to_world_steps`] |
//! | `stat[]` | [`Status`], from [`Coordinates::status`] |
//! | `wcsmix` | [`Wcs::solve_mixed`] |
//! | `wcssub` | [`Wcs::select_axes`] |
//! | `wcscopy`, `wcsfree` | `clone()`, drop |
//! | `wcscompare` | [`Wcs::compare`] |
//! | `wcshdo` | [`Wcs::to_header`] |
//! | `wcsfix`, `wcsfixi` | [`WcsParams::fix`] |
//! | `wcspcx` | [`WcsParams::split_cd`] |
//! | `wcssptr`, `wcsccs` | [`Wcs::translate_spectral`], [`Wcs::change_celestial_system`] |
//! | `wcstab`, `fits_read_wcstab` | [`WcsParams::load_tables`] |
//! | `wcsunitse`, `wcsulexe`, `wcsutrne` | [`units::conversion`](crate::units::conversion), [`parse`](crate::units::parse), [`translate`](crate::units::translate) |
//! | `prjx2s`, `celx2s`, `spcx2s`, `linp2x`, `tabx2s` | [`Projection`](crate::projection::Projection), [`Celestial`](crate::celestial::Celestial), [`Spectral`](crate::spectral::Spectral), [`Linear`](crate::linear::Linear), [`Tabular`](crate::tabular::Tabular) |
//! | `sphdpa`, `sphpad` | [`distance_and_position_angle`](crate::sphere::distance_and_position_angle), [`offset_by`](crate::sphere::offset_by) |
//! | `wcsprt`, `wcsperr` | [`Wcs::describe`], `Display` of [`Error`] |
//! | `UNDEFINED` | `None` |
//!
//! # What is wrapped
//!
//! | WCSLIB header | Module | In Astropy |
//! | --- | --- | --- |
//! | `wcs.h` | the [crate root](crate), [`axis`](mod@crate::axis), [`compare`](mod@crate::compare), [`keywords`](mod@crate::keywords), [`mixed`](mod@crate::mixed) | yes, without `wcsccs` |
//! | `wcshdr.h` | [`header`](mod@crate::header) | yes |
//! | `wcsfix.h` | [`fix`](mod@crate::fix) | yes, without `wcspcx` |
//! | `wcsunits.h` | [`units`](mod@crate::units) | only to repair headers |
//! | `lin.h` | [`linear`](mod@crate::linear) | the matrices |
//! | `dis.h` | [`distortion`](mod@crate::distortion) | only in transforms |
//! | `cel.h` | [`celestial`](mod@crate::celestial) | the parameters |
//! | `prj.h` | [`projection`](mod@crate::projection) | yes |
//! | `sph.h` | [`sphere`](mod@crate::sphere) | no |
//! | `spc.h`, `spx.h` | [`spectral`](mod@crate::spectral) | only in transforms |
//! | `log.h` | [`logarithmic`](mod@crate::logarithmic) | only in transforms |
//! | `tab.h`, `wtbarr.h` | [`tabular`](mod@crate::tabular) | the parameters |
//! | `fitshdr.h` | [`header::fits_records`](crate::header::fits_records) | no |
//! | `wcserr.h`, `wcsprintf.h` | [`error`](mod@crate::error) | messages |
//!
//! Most functions that are left out are deprecated forms of others or belong to the
//! C structs. Each module lists those of its header. The rest:
//!
//! | Left out | Reason |
//! | --- | --- |
//! | `wcsini`, `wcsnpv`, `wcsnps` | Use limits for the whole process. `wcsinit` gets them as arguments |
//! | `wcstrim` | Frees members that other functions read |
//! | `wcssize`, `auxsize`, `wcsenq`, `wcserr_size` | Report internal state of the C structs |
//! | `wcsperr`, `wcserr_prt` | Print what [`Error`] shows |
//! | `fits_read_wcstab` | Needs CFITSIO. [`load_tables`](WcsParams::load_tables) takes the arrays from any reader |
//! | `wcserr_set`, `wcserr_copy`, `wcsprintf`, `wcsfprintf`, `wcsutil_*` | For internal use by WCSLIB |
//! | `cosd`, `sind`, `sincosd`, `tand`, `acosd`, `asind`, `atand`, `atan2d` | Trigonometric functions in degrees, used inside WCSLIB |
//! | PGSBOX, Fortran wrappers, utility programs | Not part of the C library |

#[cfg(doc)]
use crate::{CelestialWcs, Coordinates, Error, PixelOrigin, Status, Wcs, WcsParams};

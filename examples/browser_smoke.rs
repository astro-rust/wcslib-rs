mod wcs_checks;

fn main() {
    let [ra, dec] = wcs_checks::check_tan_rotation();
    #[cfg(feature = "bundled")]
    wcs_checks::check_tan_horizon();
    wcs_checks::check_sin_invalid_rows();
    wcs_checks::check_alternate();
    println!("TAN sample: RA {ra:.9} deg, Dec {dec:.9} deg");
    println!("PASS: WCSLIB TAN round trip (1025 coordinates), SIN row status and alternate A");
}

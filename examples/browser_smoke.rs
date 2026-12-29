mod wcs_checks;

fn main() {
    let [ra, dec] = wcs_checks::check_tan_rotation();
    wcs_checks::check_sin_invalid_rows();
    println!("TAN sample: RA {ra:.9} deg, Dec {dec:.9} deg");
    println!("PASS: WCSLIB TAN round trip (1025 coordinates) and SIN row status");
}

//! WCSLIB's test header `pih.keyrec`, which has nearly every WCS keyword.

use crate::common::keyrec_cards;

/// Cards that strict parsing refuses: older conventions, and the incomplete
/// representation X.
const REFUSED: [&str; 24] = [
    "CROTA2", "EPOCH", "VELREF", "RESTFREQ", "PROJP0", "PROJP1", "PROJP2", "VSOURCEI", "CROTA2I",
    "EPOCHI", "VELREFI", "LONPOLEX", "LATPOLEX", "RESTFRQX", "RESTWAVX", "WCSNAMEX", "RADESYSX",
    "EQUINOXX", "SPECSYSX", "SSYSOBSX", "VELOSYSX", "ZSOURCEX", "SSYSSRCX", "VELANGLX",
];

/// The header with the primary WCS and the alternates A and I, without the
/// cards that strict parsing refuses.
pub fn pih_cards() -> Vec<[u8; 80]> {
    let mut cards = keyrec_cards("pih.keyrec");
    let count = cards.len();
    cards.retain(|card| !REFUSED.contains(&str::from_utf8(&card[..8]).unwrap().trim_end()));
    assert_eq!(cards.len(), count - REFUSED.len());
    cards
}

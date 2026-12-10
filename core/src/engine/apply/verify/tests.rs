//! verify unit tests (split from verify.rs).

use super::*;

#[test]
fn freq_mismatches_are_transient_classified() {
    assert!(mismatch_is_transient(catalog::Kind::Freq));
    assert!(mismatch_is_transient(catalog::Kind::FreqMin));
    assert!(mismatch_is_transient(catalog::Kind::FreqMax));
    assert!(!mismatch_is_transient(catalog::Kind::Int));
    assert!(!mismatch_is_transient(catalog::Kind::Mask));
}

#[test]
fn readback_got_tracks_the_verified_readback_format() {
    // The pass-2 floor-race retry parses the live value out of the
    // `verified_readback` error. If the prose ever changes, this test must
    // fail so both sides move together.
    let (ok, err) = verified_readback("policy0.scaling_max_freq", "/dev/null", "1708800");
    assert!(!ok);
    let err = err.expect("mismatch must produce an error string");
    assert_eq!(readback_got(&err), None, "unreadable live value");
    assert_eq!(
        readback_got("read-back mismatch: wrote 1708800 got 979200"),
        Some(979200)
    );
    assert_eq!(
        readback_got("read-back mismatch: wrote 1248000 got 1843200"),
        Some(1843200)
    );
    assert_eq!(readback_got("unrelated error"), None);
}

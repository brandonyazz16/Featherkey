//! The clipboard gives back what was copied.
use featherkey::clip::{get, set};

#[test]
fn copy_and_paste() {
    for t in [
        "Hyper Ultra Racing",
        "\u{54b2}\u{591c} 2, \u{e9}, \u{1f3b9}",
        "one\ntwo",
    ] {
        assert!(set(t));
        assert_eq!(get().unwrap().replace("\r\n", "\n"), t);
    }
}

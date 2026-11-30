use super::bare::colorref;

#[test]
fn the_background_reaches_gdi_as_bgr() {
    assert_eq!(colorref([0x20, 0x40, 0x80]), 0x0080_4020);
}

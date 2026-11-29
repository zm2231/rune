use crate::color::hex;
use crate::{Color, Cx, El, Env, Runtime, el};

fn filled(fill: &Color, _: &mut Cx<Color>) -> El {
    el().fill(*fill)
}

fn rgb8(c: Color) -> [u8; 3] {
    [c.r, c.g, c.b].map(|v| (crate::color::srgb_encode(v) * 255.0).round() as u8)
}

#[test]
fn a_window_shown_before_its_first_frame_fills_with_its_own_background() {
    let blue = hex("#204080").unwrap();
    let mut rt = Runtime::new(blue, filled, (64.0, 48.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert_eq!(rt.core().window_background_rgb8(), Some([0x20, 0x40, 0x80]));

    for dark in [false, true] {
        let unbuilt = Runtime::new(blue, filled, (64.0, 48.0), Env::new(dark, 1.0));
        assert_eq!(unbuilt.core().window_background_rgb8(), Some(rgb8(crate::tok::theme(dark).bg)), "dark {dark}: theme background before the view is built");
    }
}

#[test]
fn a_transparent_window_has_no_opaque_background_to_show_before_its_first_frame() {
    let mut rt = Runtime::new(hex("#204080").unwrap(), filled, (64.0, 48.0), Env::new(true, 1.0));
    rt.transparent = true;
    rt.frame(0.0);
    assert_eq!(rt.core().window_background_rgb8(), None);
}

use crate::color::hex;
use crate::{Color, Cx, El, Env, Runtime, el};

fn filled(fill: &Color, _: &mut Cx<Color>) -> El {
    el().fill(*fill)
}

#[test]
fn a_window_shown_before_its_first_frame_fills_with_the_colour_its_frame_clears_to() {
    for srgb in [true, false] {
        let mut rt = Runtime::new(hex("#204080").unwrap(), filled, (64.0, 48.0), Env::new(true, 1.0));
        rt.core_mut().set_srgb_blend(srgb);
        rt.frame(0.0);
        assert_eq!(rt.core().window_background_rgb8(), Some([0x20, 0x40, 0x80]), "srgb_blend {srgb}");
    }
    let mut unfilled = Runtime::new(Color::TRANSPARENT, filled, (64.0, 48.0), Env::new(false, 1.0));
    unfilled.frame(0.0);
    assert_eq!(unfilled.core().window_background_rgb8(), Some([0, 0, 0]), "a root with no fill clears to black, whatever the theme");
}

#[test]
fn a_transparent_window_has_no_opaque_background_to_show_before_its_first_frame() {
    let mut rt = Runtime::new(hex("#204080").unwrap(), filled, (64.0, 48.0), Env::new(true, 1.0));
    rt.transparent = true;
    rt.frame(0.0);
    assert_eq!(rt.core().window_background_rgb8(), None);
}

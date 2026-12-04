use rune::TextStyle;

use crate::{ButtonMetrics, ControlSize, FieldMetrics, Kit, Metrics, TEXT_SCALES};

fn sizes(k: &Kit) -> Vec<f32> {
    let t = &k.ty;
    [
        t.ui,
        t.ui_medium,
        t.ui_compact,
        t.small,
        t.small_medium,
        t.body,
        t.body_medium,
        t.text_small,
        t.text_small_medium,
        t.text_xsmall,
        t.text_xsmall_medium,
        t.mono,
    ]
    .iter()
    .flat_map(|s| [s.size, s.line_height, s.tracking])
    .collect()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn every_type_style_scales() {
    let base = Kit::neutral(true);
    for s in [0.75, 1.5, 2.0] {
        let k = base.with_text_scale(s);
        assert_eq!(k.text_scale, s);
        for (a, b) in sizes(&base).iter().zip(sizes(&k)) {
            assert!(close(a * s, b), "{a} * {s} != {b}");
        }
        assert_eq!(k.ty.ui.weight, base.ty.ui.weight);
        assert_eq!(k.ty.ui.family, base.ty.ui.family);
    }
}

#[test]
fn the_scale_is_absolute_and_returns_to_the_theme() {
    let base = Kit::neutral(false);
    let back = base.with_text_scale(2.0).with_text_scale(1.5).with_text_scale(1.0);
    for (a, b) in sizes(&base).iter().zip(sizes(&back)) {
        assert!(close(*a, b));
    }
    assert!(close(back.field_metrics().height, base.field_metrics().height));
    assert!(close(back.button_metrics(ControlSize::Regular).height, base.button_metrics(ControlSize::Regular).height));
    assert_eq!(base.with_text_scale(2.0).with_text_scale(2.0).ty.ui.size, base.ty.ui.size * 2.0);
}

#[test]
fn scale_is_clamped_and_ignores_non_finite_input() {
    let base = Kit::neutral(true);
    assert_eq!(base.with_text_scale(10.0).text_scale, TEXT_SCALES.1);
    assert_eq!(base.with_text_scale(0.1).text_scale, TEXT_SCALES.0);
    assert_eq!(base.with_text_scale(f32::NAN).text_scale, 1.0);
    assert_eq!(base.with_text_scale(f32::INFINITY).ty.ui.size, base.ty.ui.size);
}

#[test]
fn heights_that_hold_text_scale_and_padding_stays() {
    let base = Kit::neutral(true);
    let k = base.with_text_scale(2.0);
    for size in [ControlSize::Mini, ControlSize::Small, ControlSize::Regular, ControlSize::Large] {
        let (a, b) = (base.button_metrics(size), k.button_metrics(size));
        assert!(close(b.height, a.height * 2.0));
        assert!(close(b.icon, a.icon * 2.0));
        assert_eq!(b.padding_x, a.padding_x);
        assert_eq!(b.radius, a.radius);
        let (a, b) = (base.icon_button_metrics(size), k.icon_button_metrics(size));
        assert!(close(b.icon, a.icon * 2.0));
        assert!(close(b.size - b.icon, a.size - a.icon));
    }
    let (a, b) = (base.field_metrics(), k.field_metrics());
    assert!(close(b.height, a.height * 2.0) && close(b.large_height, a.large_height * 2.0));
    assert_eq!((b.padding_x, b.radius), (a.padding_x, a.radius));
    assert!(close(k.text_area_metrics().style.size, base.text_area_metrics().style.size * 2.0));
    assert!(close(k.text_area_min_height(), base.text_area_min_height() * 2.0));
    assert!(close(k.segmented_metrics().height, base.segmented_metrics().height * 2.0));
    assert!(close(k.disclosure_header_height(), base.disclosure_header_height() * 2.0));
    assert!(close(k.keybind_metrics().height, base.keybind_metrics().height * 2.0));
    assert!(close(k.keybind_metrics().label.size, base.keybind_metrics().label.size * 2.0));
    assert!(close(k.popup_row_metrics().height, base.popup_row_metrics().height * 2.0));
    assert!(close(k.select_metrics().chevron, base.select_metrics().chevron * 2.0));
    assert!(close(k.popover_metrics().max_width, base.popover_metrics().max_width * 2.0));
    assert_eq!(k.switch_metrics(ControlSize::Regular), base.switch_metrics(ControlSize::Regular));
    assert_eq!(k.progress_metrics(), base.progress_metrics());
    assert_eq!(k.menu_metrics(), base.menu_metrics());
    assert_eq!(k.radius.md, base.radius.md);
}

#[test]
fn a_theme_override_scales_with_the_rest() {
    let mut base = Kit::neutral(true);
    let field = FieldMetrics { height: 40.0, ..FieldMetrics::kit(&base) };
    base.metrics = Metrics { field: Some(field), ..Metrics::default() };
    let buttons = ButtonMetrics::kit(&base);
    let k = base.with_text_scale(1.5);
    assert!(close(k.field_metrics().height, 60.0));
    assert!(close(k.button_metrics(ControlSize::Large).height, buttons.large.height * 1.5));
}

#[test]
fn caption_follows_the_scale_in_both_directions() {
    let base = Kit::neutral(true);
    assert_eq!(base.caption().line_height, base.ty.caption().line_height);
    assert_eq!(base.caption().size, base.ty.caption().size);
    for s in [0.5, 2.0, 3.0] {
        let k = base.with_text_scale(s);
        assert!(close(k.caption().line_height, 16.0 * s), "{s}");
        assert!(close(k.caption().size, base.ty.small.size * s), "{s}");
    }
}

#[test]
fn text_and_text_size_follow_the_scale() {
    let k = Kit::neutral(true).with_text_scale(1.5);
    let own = TextStyle::new(10.0, 600.0).lh(14.0).tracking(0.2);
    let t = k.text(own);
    assert!(close(t.size, 15.0) && close(t.line_height, 21.0) && close(t.tracking, 0.3));
    assert_eq!(t.weight, 600.0);
    assert_eq!(k.text_size(24.0), 36.0);
    let plain = Kit::neutral(true);
    assert_eq!(plain.text(own).size, 10.0);
    assert_eq!(plain.text_size(24.0), 24.0);
}

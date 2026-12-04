use rune::runtime::ElementInfo;
use rune::{Cx, El, Env, Runtime, TextEdit, col, row};
use rune_kit::shell::{TOOLBAR_HEIGHT, TabItem, TabOrientation};
use rune_kit::shell::RowStatus;
use rune_kit::{BySize, Button, IconButton, IconButtonMetrics, Kit, SegmentedControl, SidebarRow, TabStrip, TextInput, Toolbar};

struct App {
    kit: Kit,
    edit: TextEdit,
}

fn view(s: &App, _: &mut Cx<App>) -> El {
    let k = &s.kit;
    let tabs = TabStrip::<App>::new("tabs", TabOrientation::Horizontal)
        .tabs([TabItem::new("t0", "Tab"), TabItem::new("t1", "Second")])
        .viewport_width(Some(900.0))
        .active(Some("t0"))
        .on_close(|_: &mut App, _, _| {})
        .trailing_action(IconButton::new(k.glyph.copy).label("New tab").build(k))
        .build(k);
    col()
        .w(900.0)
        .items_start()
        .child(Toolbar::new().title("Title").trailing(Button::new("Share").build(k).key("tool-button")).build(k))
        .child(Button::new("Save").build(k).key("button"))
        .child(TextInput::new(&s.edit).build(k).key("input"))
        .child(row().w(240.0).child(SidebarRow::new("Inbox").icon(k.glyph.search).build(k).key("sidebar-row")))
        .child(row().w(240.0).child(SidebarRow::new("Updates").status(RowStatus::Unread).on_close(|_: &mut App, _| {}).build(k).key("status-row")))
        .child(row().w(900.0).child(tabs))
        .child(SegmentedControl::new(&["Day", "Week", "Month"], Some(1)).build(k).key("segmented"))
}

fn layout(kit: Kit) -> Vec<ElementInfo> {
    let mut rt = Runtime::new(App { kit, edit: TextEdit::new("Value") }, view, (900.0, 600.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn find<'a>(els: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    els.iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("no {key}"))
}

fn under<'a>(els: &'a [ElementInfo], parent: &str, key: &str) -> &'a ElementInfo {
    let prefix = format!("{}/", find(els, parent).path);
    els.iter()
        .find(|e| e.key.as_deref() == Some(key) && e.path.starts_with(&prefix))
        .unwrap_or_else(|| panic!("no {key} under {parent}"))
}

fn inside(inner: &ElementInfo, outer: &ElementInfo) -> bool {
    inner.rect[1] >= outer.rect[1] - 0.5 && inner.rect[1] + inner.rect[3] <= outer.rect[1] + outer.rect[3] + 0.5
}

#[test]
fn kit_components_grow_with_the_text_scale_and_keep_their_text_inside() {
    let base = Kit::neutral(true);
    let one = layout(base.clone());
    for s in [1.5, 2.0] {
        let k = base.with_text_scale(s);
        let els = layout(k);
        let h = |els: &[ElementInfo], key: &str| find(els, key).rect[3];
        for key in ["button", "input", "sidebar-row"] {
            assert!((h(&els, key) - h(&one, key) * s).abs() < 0.5, "{key} at {s}: {} vs {}", h(&els, key), h(&one, key));
        }
        let band = find(&els, "toolbar").rect[3];
        assert_eq!(h(&one, "toolbar"), TOOLBAR_HEIGHT);
        assert!((band - (TOOLBAR_HEIGHT + 28.0 * (s - 1.0))).abs() < 0.5, "toolbar at {s}: {band}");
        assert!(inside(find(&els, "tool-button"), find(&els, "toolbar")), "toolbar button inside its band at {s}");
        let pill = |els: &[ElementInfo]| els.iter().find(|e| e.key.as_deref() == Some("pill")).expect("tab pill").rect[3];
        assert!((pill(&els) - pill(&one) * s).abs() < 0.5, "tab at {s}: {}", pill(&els));
        let icon = |els: &[ElementInfo]| under(els, "sidebar-row", "icon").rect[2];
        assert!((icon(&els) - icon(&one) * s).abs() < 0.5, "sidebar icon at {s}");
        assert!(inside(under(&els, "sidebar-row", "label"), find(&els, "sidebar-row")), "sidebar label inside its row at {s}");
        let label = under(&els, "button", "label");
        assert!(inside(label, find(&els, "button")), "button label inside the button at {s}");
    }
}

#[test]
fn text_scale_one_lays_out_as_the_theme_does() {
    let base = Kit::neutral(false);
    let a = layout(base.clone());
    let b = layout(base.with_text_scale(2.0).with_text_scale(1.0));
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(x.key, y.key);
        for i in 0..4 {
            assert!((x.rect[i] - y.rect[i]).abs() < 1e-3, "{:?}: {:?} vs {:?}", x.key, x.rect, y.rect);
        }
    }
}

#[test]
fn a_themed_icon_button_table_leaves_tab_and_sidebar_slots_as_they_were() {
    let base = Kit::neutral(true);
    let mut themed = base.clone();
    let m = |size, icon| IconButtonMetrics { size, radius: 4.0, icon };
    themed.metrics.icon_button =
        Some(BySize { mini: m(20.0, 12.0), small: m(28.0, 16.0), regular: m(32.0, 16.0), large: m(36.0, 18.0), extra_large: m(44.0, 20.0) });
    let a = layout(base);
    let b = layout(themed.clone());
    assert_eq!(under(&b, "status-row", "status").rect[2], 20.0);
    let pills = |els: &[ElementInfo]| els.iter().filter(|e| e.key.as_deref() == Some("pill")).map(|e| e.rect[2]).collect::<Vec<_>>();
    assert_eq!(pills(&a), pills(&b), "tab widths at scale 1 do not follow the theme's icon buttons");
    for kit in [Kit::neutral(true), themed.clone()] {
        let one = layout(kit.clone());
        let spare = |els: &[ElementInfo]| under(els, "status-row", "status").rect[2] - under(els, "status-row", "close").rect[2];
        for s in [0.5, 2.0, 3.0] {
            let els = layout(kit.with_text_scale(s));
            assert!((spare(&els) - spare(&one)).abs() < 0.01, "slot keeps its room around the close button at {s}");
            assert!(inside(under(&els, "status-row", "status"), find(&els, "status-row")), "status slot inside its row at {s}");
        }
    }
    let neutral = layout(Kit::neutral(true).with_text_scale(0.5));
    assert!((under(&neutral, "status-row", "status").rect[2] - under(&neutral, "status-row", "close").rect[2]).abs() < 0.01);
}

#[test]
fn the_segmented_default_width_grows_only_as_far_as_its_labels_need() {
    let base = Kit::neutral(true);
    assert_eq!(find(&layout(base.clone()), "segmented").rect[2], 232.0);
    let half = layout(base.with_text_scale(0.5));
    assert_eq!(find(&half, "segmented").rect[2], 116.0);
    let k = base.with_text_scale(2.0);
    let w = find(&layout(k.clone()), "segmented").rect[2];
    assert!((232.0..464.0).contains(&w), "default width at 2x: {w}");
    assert!(SegmentedControl::new(&["Day", "Week", "Month"], Some(1)).labels_fit(&k), "labels read whole at 2x");
}

struct Strip {
    closable: bool,
}

fn strip_view(s: &Strip, _: &mut Cx<Strip>) -> El {
    let k = Kit::neutral(true);
    let strip = TabStrip::<Strip>::new("tabs", TabOrientation::Horizontal)
        .tabs([TabItem::new("t0", "Overview"), TabItem::new("t1", "Second"), TabItem::new("t2", "Third")])
        .viewport_width(Some(180.0))
        .active(Some("t0"));
    let strip = if s.closable { strip.on_close(|_: &mut Strip, _, _| {}) } else { strip };
    col().w(180.0).child(strip.build(&k))
}

#[test]
fn a_compact_active_tab_hides_its_title_only_for_a_slot() {
    for closable in [false, true] {
        let mut rt = Runtime::new(Strip { closable }, strip_view, (180.0, 100.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let els: Vec<ElementInfo> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
        let w = find(&els, "t-t0").rect[2];
        assert!(w > 44.0 && w <= 64.0, "compact width {w}");
        let label = under(&els, "t-t0", "label");
        assert_eq!(label.opacity > 0.0, !closable, "closable {closable}: label opacity {}", label.opacity);
        if !closable {
            for tab in ["t-t0", "t-t1"] {
                let title = under(&els, tab, "title");
                assert!(title.rect[2] >= 10.0, "{tab}: title has room to show ({})", title.rect[2]);
                assert!(!els.iter().any(|e| e.key.as_deref() == Some("hovered") && e.path.starts_with(&title.path)), "{tab}: no hover swap without a slot");
            }
        }
    }
}

struct Viewer {
    zoom: rune_kit::ImageZoom,
    kit: Kit,
}

fn viewer(s: &Viewer, _: &mut Cx<Viewer>) -> El {
    let picture = rune::el().key("picture").w_full().h_full();
    let preview = rune_kit::Preview::new(|s: &mut Viewer| &mut s.zoom, [800.0, 3000.0], picture);
    rune::el().w_full().h_full().child(preview.build(&s.zoom, &s.kit, [600.0, 500.0], true))
}

#[test]
fn the_preview_bar_stays_clear_of_the_image_at_every_scale() {
    for s in [0.5, 1.0, 2.0, 3.0] {
        let kit = Kit::neutral(true).with_text_scale(s);
        let mut rt = Runtime::new(Viewer { zoom: rune_kit::ImageZoom::new(), kit }, viewer, (600.0, 500.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let els: Vec<ElementInfo> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
        let bar = find(&els, "image-preview-controls").rect;
        let picture = find(&els, "picture").rect;
        assert!(picture[1] + picture[3] <= bar[1] + 0.5, "at {s} the image ends at {} under the bar at {}", picture[1] + picture[3], bar[1]);
    }
}

struct Framed {
    kit: Kit,
}

fn framed(s: &Framed, _: &mut Cx<Framed>) -> El {
    let doc = rune::el().key("doc").w_full().h_full();
    rune::el().w_full().h_full().child(rune_kit::PreviewFrame::<Framed>::new(doc).build(&s.kit))
}

#[test]
fn the_preview_frame_bar_stays_clear_of_its_content_at_every_scale() {
    let mut themed = Kit::neutral(true);
    let m = |size, icon| IconButtonMetrics { size, radius: 4.0, icon };
    themed.metrics.icon_button =
        Some(BySize { mini: m(20.0, 12.0), small: m(28.0, 16.0), regular: m(32.0, 16.0), large: m(36.0, 18.0), extra_large: m(44.0, 20.0) });
    let gap = |kit: Kit| {
        let mut rt = Runtime::new(Framed { kit }, framed, (600.0, 500.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let els: Vec<ElementInfo> = rt.elements().into_iter().filter(|e| !e.exiting).collect();
        let (bar, doc) = (find(&els, "image-preview-controls").rect, find(&els, "doc").rect);
        bar[1] - (doc[1] + doc[3])
    };
    for kit in [Kit::neutral(true), themed] {
        let at_one = gap(kit.clone());
        for s in [0.5, 2.0, 3.0] {
            let g = gap(kit.with_text_scale(s));
            assert!(g >= at_one.min(0.0) - 0.5, "at {s} the bar overlaps the content by {} (at 1: {at_one})", -g);
        }
    }
    assert!(gap(Kit::neutral(true)) >= 0.0);
}

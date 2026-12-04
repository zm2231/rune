//! Kit components following the system text size: the kit is built with
//! `Kit::with_text_scale(cx.system_text_scale())`, so its type, the controls that hold a line of
//! text and the glyphs beside it grow together while padding and gaps stay.
//!
//! `cargo run -p rune-kit --example text_scale` opens the window at the system's text size.
//! Stills at a set size: `RUNE_TEXT_SCALE=2 cargo run -p rune-kit --example text_scale -- --snap
//! scale.png --theme dark --size 900x900`; `--size 360x900` shows a narrow window.
use rune::{AppSpec, Cx, El, TextEdit, col, row, text};
use rune_kit::shell::{SidebarRow, TabItem, TabOrientation, TabStrip, Toolbar};
use rune_kit::{Badge, Button, ButtonVariant, Checkbox, IconButton, Kit, List, ListItem, SegmentedControl, Select, Switch, TextInput};

struct App {
    name: TextEdit,
    empty: TextEdit,
}

fn init() -> App {
    App { name: TextEdit::new("A long project name that runs past the field"), empty: TextEdit::new("") }
}

fn caption(k: &Kit, s: &str) -> El {
    text(s.to_owned()).font(k.caption()).color(k.c.text_muted)
}

fn view(s: &App, cx: &mut Cx<App>) -> El {
    let k = &Kit::neutral(cx.system_dark()).with_text_scale(cx.system_text_scale());
    let c = &k.c;
    let mut layer = Vec::new();
    let toolbar = Toolbar::new()
        .title("Quarterly planning document")
        .leading(IconButton::new(k.glyph.search).label("Search").build(k))
        .trailing(Button::new("Share").build(k))
        .trailing(Button::new("Export everything").variant(ButtonVariant::Submit).build(k))
        .build(k);
    let tabs = TabStrip::<App>::new("tabs", TabOrientation::Horizontal)
        .tabs([
            TabItem::new("t0", "Overview"),
            TabItem::new("t1", "Fix price formatting in the invoice export"),
            TabItem::new("t2", "Notes"),
        ])
        .viewport_width(cx.layout_size("tab-row").map(|s| s[0]))
        .active(Some("t1"))
        .build(k);
    let sidebar = col()
        .key("sidebar")
        .w(220.0)
        .gap(2.0)
        .padding(4.0)
        .fill(c.bg_deep)
        .child(SidebarRow::new("Inbox").icon(k.glyph.search).selected(true).build(k))
        .child(SidebarRow::new("A sidebar row with a long name").icon(k.glyph.copy).build(k))
        .child(SidebarRow::new("Drafts").subtitle("Two lines with a subtitle").build(k));
    let list = List::new()
        .item(ListItem::new("Short item"))
        .item(ListItem::new("A list row whose label is long enough to truncate").selected(true))
        .build(k);
    let controls = col()
        .key("controls")
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(12.0)
        .child(caption(k, "Buttons"))
        .child(row().gap(8.0).child(Button::new("Save").build(k)).child(Button::new("Save and close all windows").build(k)))
        .child(caption(k, "Text field"))
        .child(TextInput::new(&s.name).width(None).build(k))
        .child(TextInput::new(&s.empty).placeholder("Search everything in the project").width(None).build(k))
        .child(SegmentedControl::new(&["Day", "Week", "Month"], Some(1)).build(k))
        .child(Select::new("select", &["Comfortable", "Compact"]).current(Some("Comfortable")).build(k, &mut layer))
        .child(row().gap(12.0).child(Checkbox::new(true).label("Remember me").build(k)).child(Switch::new(true).label("Sync").build(k)))
        .child(row().gap(8.0).child(Badge::new("New").build(k)).child(Badge::new("Beta").build(k)))
        .child(caption(k, "List rows"))
        .child(list);
    let mut body = row().key("body").w_full().grow(1.0).min_h(0.0).gap(16.0).padding(16.0);
    if cx.window_size().0 >= 600.0 {
        body = body.child(sidebar);
    }
    let body = body.child(controls);
    rune_kit::root(
        col()
            .key("window")
            .w_full()
            .h_full()
            .fill(c.bg_base)
            .child(toolbar)
            .child(row().key("tab-row").w_full().px(8.0).child(tabs))
            .child(body),
        layer,
    )
}

fn main() {
    rune::App::new(AppSpec::new("Text scale", (900.0, 900.0), init, view)).run();
}

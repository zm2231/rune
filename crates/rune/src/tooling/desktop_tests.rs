use super::*;

/// A `--desktop` window whose key handler does `act` to another window.
struct Pair { name: &'static str, color: crate::Color, other: Option<crate::AppHandle<Pair>>, act: fn(&crate::AppHandle<Pair>, &mut crate::Tx) }
/// The windows `Pair`'s key handler ran in, in order.
static KEYED: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
const RED: crate::Color = crate::Color { r: 1.0, g: 0.0, b: 0.0, a: 1.0 };
const GREEN: crate::Color = crate::Color { r: 0.0, g: 1.0, b: 0.0, a: 1.0 };
const BLUE: crate::Color = crate::Color { r: 0.0, g: 0.0, b: 1.0, a: 1.0 };

fn pair(name: &'static str, color: crate::Color, other: Option<crate::AppHandle<Pair>>, act: fn(&crate::AppHandle<Pair>, &mut crate::Tx), options: crate::WindowOptions) -> (crate::WindowSpec<Pair>, crate::AppHandle<Pair>) {
    let spec = AppSpec {
        on_key: Some(|p: &mut Pair, _: &crate::KeyEvent, tx: &mut crate::Tx| {
            KEYED.lock().unwrap().push(p.name);
            if let Some(other) = &p.other { (p.act)(other, tx); }
            true
        }),
        ..AppSpec::new("pair", (1.0, 1.0), || Pair { name: "", color: crate::Color::TRANSPARENT, other: None, act: |_, _| {} },
            |p, _| crate::el().w_full().h_full().fill(p.color))
    };
    let app = crate::App::new(spec).init(move || Pair { name, color, other, act });
    let handle = app.handle();
    (crate::WindowSpec::from_app(name, app).options(options), handle)
}

/// Runs `windows` over a grey 120x80-point backdrop at scale 2: the snap at `at`, and the run.
fn desktop_case(name: &str, script: &str, at: f64, extra: &[&str], windows: impl FnOnce() -> Vec<crate::AnyWindowSpec> + 'static) -> (::image::RgbaImage, &'static HeadlessRun) {
    let dir = std::env::temp_dir().join(format!("rune-desktop-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let backdrop = dir.join("backdrop.png");
    ::image::RgbaImage::from_pixel(240, 160, ::image::Rgba([128, 128, 128, 255])).save(&backdrop).unwrap();
    let (script_path, snap) = (dir.join("script.json"), dir.join("snap.png"));
    std::fs::write(&script_path, script).unwrap();
    KEYED.lock().unwrap().clear();
    let at = at.to_string();
    let mut args = vec!["--desktop", backdrop.to_str().unwrap(), "--script", script_path.to_str().unwrap(),
        "--scale", "2", "--fps", "10", "--at", &at, "--snap", snap.to_str().unwrap()];
    args.extend_from_slice(extra);
    crate::try_run_windows_with_args(crate::RunOptions::default(), args.into_iter().map(String::from).collect::<Vec<_>>(), move |_| windows()).unwrap();
    let png = ::image::open(&snap).unwrap().into_rgba8();
    std::fs::remove_dir_all(&dir).unwrap();
    (png, headless_run().unwrap())
}

/// Window pixels at (20, 20) to (120, 80) of the output, and at (160, 40) to (220, 100).
fn left() -> crate::WindowOptions { crate::WindowOptions { position: Some((20, 20)), physical_size: Some((100, 60)), ..Default::default() } }
fn right() -> crate::WindowOptions { crate::WindowOptions { position: Some((160, 40)), physical_size: Some((60, 60)), ..Default::default() } }
fn focus_of(run: &HeadlessRun, t: f64, key: &str) -> (bool, bool) {
    let f = run.windows_at(t).into_iter().find(|f| f.key == key).unwrap();
    (f.visible, f.focused)
}

#[test]
fn desktop_frame_shows_what_a_handler_did_to_another_window_that_frame() {
    if !crate::render::Gpu::test_adapter_available() { return; }
    let _turn = headless_run::test_turn();
    // The launcher's Return updates and focuses the notes window and closes the launcher;
    // the frame of that key shows the new note in the focused window.
    let (png, run) = desktop_case("stale", r#"[{"t": 0.1, "type": "key", "name": "Enter"}]"#, 0.1, &[], || {
        let (notes, handle) = pair("notes", RED, None, |_, _| {}, left());
        let (launcher, _) = pair("launcher", BLUE, Some(handle), |notes, tx| {
            notes.update(|p, tx| { p.color = GREEN; tx.instant(); });
            notes.focus();
            tx.close_window();
        }, right());
        vec![notes.boxed(), launcher.boxed()]
    });
    assert_eq!(*KEYED.lock().unwrap(), ["launcher"]);
    let p = png.get_pixel(70, 50).0;
    assert!(p[1] > 245 && p[0] < 10, "the note changed in this frame: {p:?}");
    assert_eq!((focus_of(&run, 0.1, "notes"), focus_of(&run, 0.1, "launcher")), ((true, true), (false, false)));
}

#[test]
fn desktop_window_closing_itself_on_blur_closes_in_that_frame() {
    if !crate::render::Gpu::test_adapter_available() { return; }
    let _turn = headless_run::test_turn();
    // Return in `a` focuses `b`, which blurs `a`, whose on_focus closes it.
    let script = r#"[{"t": 0.1, "type": "tap", "x": 30, "y": 25}, {"t": 0.2, "type": "key", "name": "Enter"}]"#;
    let (png, run) = desktop_case("blur", script, 0.2, &[], || {
        let (b, handle) = pair("b", BLUE, None, |_, _| {}, right());
        let (a, _) = pair("a", RED, Some(handle), |b, _| b.focus(), left());
        vec![a.on_focus(|_, focused, tx| if !focused { tx.close_window() }).boxed(), b.boxed()]
    });
    assert_eq!(focus_of(&run, 0.1, "a"), (true, true));
    assert_eq!((focus_of(&run, 0.2, "a"), focus_of(&run, 0.2, "b")), ((false, false), (true, true)));
    assert_eq!(png.get_pixel(40, 50).0, [128, 128, 128, 255], "a is gone from the frame");

    // The last shown window closes; losing the keyboard, it opens `c`, which shows at once.
    let (png, run) = desktop_case("blur-open", r#"[{"t": 0.1, "type": "key", "name": "Enter"}]"#, 0.1, &[], || {
        let (c, handle) = pair("c", BLUE, None, |_, _| {}, crate::WindowOptions { visible: false, ..right() });
        let (a, _) = pair("a", RED, Some(handle), |_, tx| tx.close_window(), left());
        let a = a.on_focus(|p, focused, _| if !focused && let Some(c) = &p.other { c.open() });
        vec![c.boxed(), a.boxed()]
    });
    assert_eq!((focus_of(&run, 0.1, "a"), focus_of(&run, 0.1, "c")), ((false, false), (true, true)));
    let p = png.get_pixel(190, 70).0;
    assert!(p[2] > 245 && p[0] < 10, "c draws in that frame: {p:?}");
}

#[test]
fn desktop_click_on_the_backdrop_deactivates_the_app_until_it_refocuses() {
    if !crate::render::Gpu::test_adapter_available() { return; }
    let _turn = headless_run::test_turn();
    // As on macOS, a click on the desktop activates another app: no window has focus and
    // keys go nowhere until the app is active again.
    let script = r#"[{"t": 0.1, "type": "tap", "x": 110, "y": 75}, {"t": 0.2, "type": "key", "name": "Enter"},
        {"t": 0.3, "focus": true}, {"t": 0.4, "type": "key", "name": "Enter"}]"#;
    let dir = std::env::temp_dir().join(format!("rune-desktop-tree-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let tree = dir.join("tree.json");
    let (_, run) = desktop_case("inactive", script, 0.2, &["--tree", tree.to_str().unwrap()], || {
        vec![pair("a", RED, None, |_, _| {}, left()).0.boxed()]
    });
    let tree: Value = serde_json::from_str(&std::fs::read_to_string(&tree).unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(tree["windows"][0]["focused"], json!(false), "--tree reports no focus while inactive");
    assert_eq!(focus_of(&run, 0.0, "a"), (true, true));
    assert_eq!(focus_of(&run, 0.2, "a"), (true, false));
    assert!(KEYED.lock().unwrap().is_empty(), "keys while inactive go to another app");

    let (_, run) = desktop_case("inactive", script, 0.5, &[], || vec![pair("a", RED, None, |_, _| {}, left()).0.boxed()]);
    assert_eq!(focus_of(&run, 0.3, "a"), (true, true));
    assert_eq!(*KEYED.lock().unwrap(), ["a"], "only the key after refocusing lands");
}

#[test]
fn desktop_click_through_window_never_takes_the_keyboard() {
    if !crate::render::Gpu::test_adapter_available() { return; }
    let _turn = headless_run::test_turn();
    // `a` opens and focuses a click-through HUD; `a` keeps the keyboard.
    let script = r#"[{"t": 0.1, "type": "key", "name": "Enter"}, {"t": 0.2, "type": "key", "name": "Enter"}]"#;
    let (_, run) = desktop_case("hud", script, 0.3, &[], || {
        let hud = crate::WindowOptions { visible: false, click_through: true, borderless: true, ..right() };
        let (hud, handle) = pair("hud", BLUE, None, |_, _| {}, hud);
        let (a, _) = pair("a", RED, Some(handle), |hud, _| { hud.open(); hud.focus(); }, left());
        vec![a.boxed(), hud.boxed()]
    });
    assert_eq!((focus_of(&run, 0.1, "a"), focus_of(&run, 0.1, "hud")), ((true, true), (true, false)));
    assert_eq!(*KEYED.lock().unwrap(), ["a", "a"]);
}

/// The reopen hooks that ran: window, `has_visible_windows`.
static REOPENED: std::sync::Mutex<Vec<(&'static str, bool)>> = std::sync::Mutex::new(Vec::new());

/// Reopen hooks for `closer`: each records the reopen.
fn record(p: &mut Pair, visible: bool, _: &mut crate::Tx) -> bool { REOPENED.lock().unwrap().push((p.name, visible)); false }
fn handle(p: &mut Pair, visible: bool, tx: &mut crate::Tx) -> bool { record(p, visible, tx); true }
/// Opens the other window and leaves the rest to the default.
fn open_other(p: &mut Pair, visible: bool, tx: &mut crate::Tx) -> bool {
    if let Some(other) = &p.other { other.open(); }
    record(p, visible, tx)
}

/// A `keep_running` window that closes on any key, with `hook` as its `on_reopen`.
fn closer_with(name: &'static str, color: crate::Color, other: Option<crate::AppHandle<Pair>>,
    hook: fn(&mut Pair, bool, &mut crate::Tx) -> bool, options: crate::ConfiguredWindowOptions) -> (crate::AnyWindowSpec, crate::AppHandle<Pair>) {
    let spec = AppSpec {
        on_key: Some(|_: &mut Pair, _: &crate::KeyEvent, tx: &mut crate::Tx| { tx.close_window(); true }),
        ..AppSpec::new("closer", (1.0, 1.0), || Pair { name: "", color: crate::Color::TRANSPARENT, other: None, act: |_, _| {} },
            |p, _| crate::el().w_full().h_full().fill(p.color))
    };
    let app = crate::App::new(spec).init(move || Pair { name, color, other, act: |_, _| {} }).keep_running().on_reopen(hook);
    let handle = app.handle();
    (crate::WindowSpec::from_app(name, app).configured_options(options).boxed(), handle)
}

/// `closer_with` that records reopens, handling them when `handles`.
fn closer(name: &'static str, color: crate::Color, handles: bool, options: crate::ConfiguredWindowOptions) -> crate::AnyWindowSpec {
    closer_with(name, color, None, if handles { handle } else { record }, options).0
}

/// Runs `windows` on a headless desktop with `script`, as `desktop_case` does.
fn reopen_case(script: &str, accessory: bool, windows: impl FnOnce() -> Vec<crate::AnyWindowSpec> + 'static) -> &'static HeadlessRun {
    REOPENED.lock().unwrap().clear();
    let dir = std::env::temp_dir().join(format!("rune-reopen-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let backdrop = dir.join("backdrop.png");
    ::image::RgbaImage::from_pixel(240, 160, ::image::Rgba([128, 128, 128, 255])).save(&backdrop).unwrap();
    let (script_path, tree) = (dir.join("script.json"), dir.join("tree.json"));
    std::fs::write(&script_path, script).unwrap();
    let args = ["--desktop", backdrop.to_str().unwrap(), "--script", script_path.to_str().unwrap(),
        "--scale", "2", "--fps", "10", "--tree", tree.to_str().unwrap()];
    let options = crate::RunOptions { accessory, ..Default::default() };
    crate::try_run_windows_with_args(options, args.map(String::from), move |_| windows()).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    headless_run().unwrap()
}

#[test]
fn desktop_reopen_shows_the_window_closed_last_with_the_keyboard() {
    if !crate::render::Gpu::test_adapter_available() { return; }
    let _turn = headless_run::test_turn();
    // Enter closes `b` (on top, with the keyboard), then `a`; reopening brings back `a`.
    let script = r#"[{"t": 0.1, "type": "key", "name": "Enter"}, {"t": 0.2, "type": "key", "name": "Enter"},
        {"t": 0.3, "reopen": true}]"#;
    let run = reopen_case(script, false, || vec![closer("a", RED, false, left().macos(Default::default())),
        closer("b", BLUE, false, right().macos(Default::default()))]);
    assert_eq!((focus_of(run, 0.2, "a"), focus_of(run, 0.2, "b")), ((false, false), (false, false)));
    assert_eq!((focus_of(run, 0.3, "a"), focus_of(run, 0.3, "b")), ((true, true), (false, false)));
    assert_eq!(*REOPENED.lock().unwrap(), [("a", false), ("b", false)], "every hook runs, before the default");
    assert!(run.events().iter().any(|e| matches!(e.event, ScriptEvent::Reopen)));
}

#[test]
fn desktop_reopen_with_a_window_showing_changes_nothing() {
    if !crate::render::Gpu::test_adapter_available() { return; }
    let _turn = headless_run::test_turn();
    let script = r#"[{"t": 0.1, "type": "key", "name": "Enter"}, {"t": 0.2, "reopen": true}]"#;
    let run = reopen_case(script, false, || vec![closer("a", RED, false, left().macos(Default::default())),
        closer("b", BLUE, false, right().macos(Default::default()))]);
    assert_eq!((focus_of(run, 0.2, "a"), focus_of(run, 0.2, "b")), ((true, true), (false, false)));
    assert_eq!(*REOPENED.lock().unwrap(), [("a", true), ("b", true)]);
}

#[test]
fn desktop_reopen_default_sees_what_the_hooks_did() {
    if !crate::render::Gpu::test_adapter_available() { return; }
    let _turn = headless_run::test_turn();
    // `a` closes, then `b`, so `b` would come back; but `b`'s hook opens `a` and leaves
    // the rest to the default, which then finds a window showing.
    let script = r#"[{"t": 0.1, "type": "tap", "x": 30, "y": 25}, {"t": 0.2, "type": "key", "name": "Enter"},
        {"t": 0.3, "type": "key", "name": "Enter"}, {"t": 0.4, "reopen": true}]"#;
    let run = reopen_case(script, false, || {
        let (a, handle) = closer_with("a", RED, None, record, left().macos(Default::default()));
        let (b, _) = closer_with("b", BLUE, Some(handle), open_other, right().macos(Default::default()));
        vec![a, b]
    });
    assert_eq!((focus_of(run, 0.3, "a"), focus_of(run, 0.3, "b")), ((false, false), (false, false)), "both closed");
    assert_eq!((focus_of(run, 0.4, "a"), focus_of(run, 0.4, "b")), ((true, true), (false, false)));
    assert_eq!(*REOPENED.lock().unwrap(), [("a", false), ("b", false)]);
}

#[test]
fn desktop_reopen_hook_that_handles_it_skips_the_default() {
    if !crate::render::Gpu::test_adapter_available() { return; }
    let _turn = headless_run::test_turn();
    let script = r#"[{"t": 0.1, "type": "key", "name": "Enter"}, {"t": 0.2, "reopen": true}]"#;
    let run = reopen_case(script, false, || vec![closer("a", RED, true, left().macos(Default::default()))]);
    assert_eq!(focus_of(run, 0.2, "a"), (false, false));
    assert_eq!(*REOPENED.lock().unwrap(), [("a", false)]);
}

#[test]
fn desktop_reopen_never_brings_back_a_launcher_or_an_accessory_app_window() {
    if !crate::render::Gpu::test_adapter_available() { return; }
    let _turn = headless_run::test_turn();
    // The launcher closes last, so a launcher-blind rule would pick it; `a` comes back.
    let launcher = || {
        let mut options = crate::WindowOptions::launcher_panel();
        let (position, physical_size) = (right().position, right().physical_size);
        options.options = crate::WindowOptions { visible: true, position, physical_size, ..options.options };
        closer("launcher", BLUE, false, options)
    };
    let script = r#"[{"t": 0.1, "type": "tap", "x": 30, "y": 25}, {"t": 0.2, "type": "key", "name": "Enter"},
        {"t": 0.3, "type": "tap", "x": 95, "y": 35}, {"t": 0.4, "type": "key", "name": "Enter"}, {"t": 0.5, "reopen": true}]"#;
    let run = reopen_case(script, false, move || vec![closer("a", RED, false, left().macos(Default::default())), launcher()]);
    assert_eq!((focus_of(run, 0.4, "a"), focus_of(run, 0.4, "launcher")), ((false, false), (false, false)), "both closed");
    assert_eq!((focus_of(run, 0.5, "a"), focus_of(run, 0.5, "launcher")), ((true, true), (false, false)));

    // A launcher alone stays hidden.
    let run = reopen_case(r#"[{"t": 0.1, "type": "tap", "x": 95, "y": 35}, {"t": 0.2, "type": "key", "name": "Enter"},
        {"t": 0.3, "reopen": true}]"#, false, move || vec![launcher()]);
    assert_eq!(focus_of(run, 0.3, "launcher"), (false, false));

    // An accessory app's hooks run, but nothing comes back.
    let script = r#"[{"t": 0.1, "type": "key", "name": "Enter"}, {"t": 0.2, "reopen": true}]"#;
    let run = reopen_case(script, true, || vec![closer("a", RED, false, left().macos(Default::default()))]);
    assert_eq!(focus_of(run, 0.2, "a"), (false, false));
    assert_eq!(*REOPENED.lock().unwrap(), [("a", false)]);
}

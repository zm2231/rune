//! The macOS clipboard converts RTF to HTML and pasted images to PNG off the main thread,
//! checked in a process of its own so nothing else in it uses AppKit or competes for time while
//! the main thread waits.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
mod macos_support;

#[cfg(target_os = "macos")]
fn main() {
    use rune::main_thread_checks::clipboard as checks;
    const CHILD: &str = "RUNE_CLIPBOARD_OFF_MAIN_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let exe = macos_support::child_exe::ChildExe::new();
        let status = exe.command().env(CHILD, "1").status().expect("start the checks' process");
        assert!(status.success(), "clipboard_off_main_macos: checks failed ({status})");
        return;
    }
    assert!(objc2::MainThreadMarker::new().is_some(), "a harness-free test runs on the main thread");
    checks::rtf_becomes_html_off_the_main_thread();
    checks::images_become_png_off_the_main_thread();
    println!("clipboard_off_main_macos: ok");
}

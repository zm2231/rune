//! Tests AppKit requires on the main thread, run there for real.
//!
//! libtest runs every test on a spawned thread (`--test-threads=1` included), so a test that
//! began `let Some(mtm) = MainThreadMarker::new() else { return };` silently passed without
//! asserting anything. A main-thread test instead becomes a body taking the marker and calls
//! [`on_main`]; off the main thread `on_main` re-runs the test binary for that one test with
//! `RUNE_APPKIT_CHILD=1`, where [`register`] (an image initializer, run on the process's real
//! main thread before libtest starts) runs the body and exits with its result. The parent test
//! passes only when that run succeeds, so a body that panics fails the test.

use objc2::MainThreadMarker;

/// A main-thread test's body, and the name libtest gives the test: its module path without the
/// crate name (`tray::native::tests::x`).
pub(crate) type MainThreadTest = (&'static str, fn(MainThreadMarker));

/// The bodies a test file hands [`register`].
static BODIES: std::sync::Mutex<Vec<MainThreadTest>> = std::sync::Mutex::new(Vec::new());

/// The environment variable that marks the child re-run for one test.
const CHILD_ENV: &str = "RUNE_APPKIT_CHILD";

/// Registers a test file's main-thread bodies, then runs the one this process is a child for:
/// `register_main_thread_tests!` calls this once per file from an image initializer.
pub(crate) fn register(bodies: &'static [MainThreadTest]) {
    BODIES.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(bodies);
    run_child();
}

/// The registered body for the test libtest calls `name`.
fn body_for(name: &str) -> Option<fn(MainThreadMarker)> {
    BODIES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(registered, _)| matches(registered, name))
        .map(|(_, body)| *body)
}

/// Runs the registered body for `name` on the main thread.
fn run(name: &str, mtm: MainThreadMarker) {
    let body = body_for(name).unwrap_or_else(|| panic!("{name}: no main-thread body is registered for this test"));
    objc2::rc::autoreleasepool(|_| body(mtm));
}

/// Whether a registered key names the test libtest calls `name`: libtest drops the crate name
/// from the module path the key is built from (`rune::tray::native::tests::x` is `tray::…::x`).
fn matches(key: &str, name: &str) -> bool {
    key == name || key.strip_prefix(concat!(env!("CARGO_CRATE_NAME"), "::")) == Some(name)
}

/// Runs the body this process was re-run for on its real main thread, then exits with 0 when it
/// passed and 1 when it panicked. libtest would otherwise run it on a spawned thread.
fn run_child() {
    let Some(name) = crate::env::var_os(CHILD_ENV) else { return };
    let name = name.to_string_lossy();
    let Some(mtm) = MainThreadMarker::new() else { return };
    // Each file's initializer registers its own bodies then calls this: a file that isn't this
    // test's returns above, and the initializer that registers the body runs it here.
    let Some(body) = body_for(&name) else { return };
    let passed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| objc2::rc::autoreleasepool(|_| body(mtm)))).is_ok();
    std::process::exit(if passed { 0 } else { 1 });
}

/// Runs the calling test's body on the real main thread: here when this is the main thread, else
/// in a child re-run of this test binary whose main thread runs it before libtest.
pub(crate) fn on_main() {
    let name = std::thread::current().name().map(str::to_owned).unwrap_or_else(|| panic!("a main-thread test must run on a named test thread"));
    if let Some(mtm) = MainThreadMarker::new() {
        run(&name, mtm);
        return;
    }
    assert!(
        crate::env::var_os(CHILD_ENV).is_none(),
        "{name}: still off the main thread in the child re-run for it"
    );
    let status = std::process::Command::new(child_exe())
        .args(["--exact", &name, "--test-threads=1", "--nocapture"])
        .env(CHILD_ENV, &name)
        .status()
        .unwrap_or_else(|e| panic!("{name}: could not re-run the test binary for the main thread: {e}"));
    assert!(status.success(), "{name}: its main-thread run failed ({status})");
}

/// The running test binary, linked into a folder of its own for child re-runs to start from: an
/// unbundled executable's folder is its main bundle, which AppKit (`NSApplication.shared`, and
/// the first RTF conversion reading a user default) lists entry by entry, and
/// `target/<profile>/deps` can hold hundreds of thousands of files. The folder sits beside
/// `deps`, on its filesystem, so the link is a hard link, made again only for a new build.
fn child_exe() -> &'static std::path::Path {
    static EXE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    EXE.get_or_init(|| {
        let built = std::env::current_exe().unwrap_or_else(|e| panic!("the test binary's path: {e}"));
        let file = built.file_name().unwrap_or_else(|| panic!("the test binary has no file name")).to_owned();
        let profile = built.parent().and_then(std::path::Path::parent).unwrap_or_else(|| panic!("the test binary has no profile folder"));
        let dir = profile.join("main-thread-child").join(&file);
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("create {}: {e}", dir.display()));
        let exe = dir.join(&file);
        let same = |a: &std::path::Path, b: &std::path::Path| {
            use std::os::unix::fs::MetadataExt;
            matches!((std::fs::metadata(a), std::fs::metadata(b)), (Ok(a), Ok(b)) if a.dev() == b.dev() && a.ino() == b.ino())
        };
        if same(&built, &exe) {
            return exe;
        }
        let mut staged = file.clone();
        staged.push(format!(".{}", std::process::id()));
        let staged = dir.join(staged);
        std::fs::remove_file(&staged).ok();
        std::fs::hard_link(&built, &staged)
            .or_else(|_| std::fs::copy(&built, &staged).map(drop))
            .and_then(|()| std::fs::rename(&staged, &exe))
            .unwrap_or_else(|e| panic!("place the test binary in {}: {e}", dir.display()));
        exe
    })
}

/// Registers this file's main-thread test bodies at image load, so a child re-run for one of them
/// can run it on the real main thread before libtest spawns anything. Each entry pairs the
/// `#[test]` fn calling [`on_main`] with the body it runs (taking an `objc2::MainThreadMarker`).
macro_rules! register_main_thread_tests {
    ($($test:ident => $body:ident),+ $(,)?) => {
        const MAIN_THREAD_TESTS: &[$crate::testing::MainThreadTest] =
            &[$((concat!(module_path!(), "::", stringify!($test)), $body as fn(::objc2::MainThreadMarker))),+];

        #[allow(unsafe_code)]
        extern "C" fn register_main_thread_bodies() {
            $crate::testing::register(MAIN_THREAD_TESTS);
        }

        /// Run by dyld on the process's real main thread, before `main`.
        #[allow(unsafe_code)]
        #[used]
        #[unsafe(link_section = "__DATA,__mod_init_func")]
        static REGISTER_MAIN_THREAD_BODIES: extern "C" fn() = register_main_thread_bodies;
    };
}
pub(crate) use register_main_thread_tests;

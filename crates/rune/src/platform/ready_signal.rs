//! A launcher can wait for readiness. With `RUNE_READY_DIR` set, the process writes
//! `$RUNE_READY_DIR/<bundle id>.<pid>` once its first window's `on_ready` has returned (or would
//! have, with none), and removes it when it exits normally. The file is one line of JSON:
//! `{"pid":123,"bundle_id":"com.example.app","ready_ms":412,"rune":"0.1.0"}`, where `ready_ms`
//! counts from the process's start (from `run` where that's unknown). A window under
//! `GpuLossPolicy::Terminal` whose GPU fails before then never becomes ready, so the same file
//! says so instead: `{"pid":123,"bundle_id":"com.example.app","failed_ms":412,"error":"the GPU
//! device was lost","rune":"0.1.0"}`. Whichever comes first is the only one written. A failed file
//! stays after the process exits, so a launcher reads the reason even if the app then quit. The
//! bundle id is the main bundle's on macOS, else the executable's name. A process killed outright
//! leaves a ready file behind, so a reader treats one whose PID is no longer running as stale.

#[cfg(not(target_os = "ios"))]
use std::ffi::OsStr;
#[cfg(not(target_os = "ios"))]
use std::io::Write;
#[cfg(not(target_os = "ios"))]
use std::path::{Path, PathBuf};
#[cfg(not(target_os = "ios"))]
use std::sync::OnceLock;
#[cfg(all(not(target_os = "ios"), not(test)))]
use std::sync::Mutex;
#[cfg(not(target_os = "ios"))]
use std::time::Instant;

#[cfg(not(target_os = "ios"))]
const VAR: &str = "RUNE_READY_DIR";

#[cfg(not(target_os = "ios"))]
static RUN: OnceLock<Instant> = OnceLock::new();

/// The readiness file, as far as this process goes.
#[derive(Debug, PartialEq)]
#[cfg(not(target_os = "ios"))]
enum Written {
    /// Neither ready nor failed yet.
    NotYet,
    Failing { reason: String, ms: u64 },
    /// Settled, with no file to show for it (no `RUNE_READY_DIR`, a failed write), or the file
    /// has been removed.
    NoFile,
    At(PathBuf),
}

/// `run` starts the event loop.
#[cfg(not(target_os = "ios"))]
pub(crate) fn run_starts() { RUN.get_or_init(crate::time::now); }

/// A window's `on_ready` returned. Only the process's first outcome writes the file.
#[cfg(not(target_os = "ios"))]
pub(crate) fn ready() { with_process(|written, dir| ready_in(written, dir)) }

#[cfg(not(target_os = "ios"))]
pub(crate) fn failed(reason: &str) {
    with_process(|written, _| if *written == Written::NotYet {
        *written = Written::Failing { reason: reason.to_owned(), ms: age_ms() };
    })
}

#[cfg(not(target_os = "ios"))]
pub(crate) fn write_failed() { with_process(write_failed_in) }

#[cfg(all(not(target_os = "ios"), not(test)))]
static WRITTEN: Mutex<Written> = Mutex::new(Written::NotYet);

#[cfg(all(not(target_os = "ios"), not(test)))]
fn with_process(settle: impl FnOnce(&mut Written, Option<&OsStr>)) {
    let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    settle(&mut written, std::env::var_os(VAR).as_deref());
}

#[cfg(all(not(target_os = "ios"), test))]
thread_local! {
    static TEST_PROCESS: std::cell::RefCell<(Written, Option<std::ffi::OsString>)> =
        const { std::cell::RefCell::new((Written::NotYet, None)) };
}

#[cfg(all(not(target_os = "ios"), test))]
fn with_process(settle: impl FnOnce(&mut Written, Option<&OsStr>)) {
    TEST_PROCESS.with_borrow_mut(|(written, dir)| settle(written, dir.as_deref()));
}

#[cfg(not(target_os = "ios"))]
fn age_ms() -> u64 {
    crate::tooling::perf_warn::launch::process_age().or_else(|| RUN.get().map(Instant::elapsed)).map_or(0, |age| age.as_millis() as u64)
}

#[cfg(not(target_os = "ios"))]
fn ready_in(written: &mut Written, dir: Option<&OsStr>) {
    if *written != Written::NotYet { return; }
    *written = match write(dir, age_ms(), None) {
        Some(path) => {
            on_exit();
            Written::At(path)
        }
        None => Written::NoFile,
    };
}

#[cfg(not(target_os = "ios"))]
fn write_failed_in(written: &mut Written, dir: Option<&OsStr>) {
    let Written::Failing { reason, ms } = written else { return };
    let (reason, ms) = (std::mem::take(reason), *ms);
    write(dir, ms, Some(reason));
    *written = Written::NoFile;
}

#[cfg(not(target_os = "ios"))]
fn write(dir: Option<&OsStr>, ms: u64, error: Option<String>) -> Option<PathBuf> {
    let signal = Signal { pid: std::process::id(), bundle_id: bundle_id(), ms, error };
    match signal.write_in(dir)? {
        Ok(path) => Some(path),
        Err(error) => {
            #[cfg(debug_assertions)]
            eprintln!("rune: couldn't write the {VAR} readiness file: {error}");
            let _ = error;
            None
        }
    }
}

/// The process is ending, as the event loop returns and at exit: a ready file is removed, and a
/// failure not yet written is written and kept.
#[cfg(all(not(target_os = "ios"), not(test)))]
pub(crate) fn ends() {
    // At exit, another thread may hold the lock; leaving the file then is what a kill does.
    let Ok(mut written) = WRITTEN.try_lock() else { return };
    ends_in(&mut written, std::env::var_os(VAR).as_deref());
}

#[cfg(all(not(target_os = "ios"), test))]
pub(crate) fn ends() {
    TEST_PROCESS.try_with(|process| {
        if let Ok(mut process) = process.try_borrow_mut() {
            let (written, dir) = &mut *process;
            ends_in(written, dir.as_deref());
        }
    }).unwrap_or_default();
}

#[cfg(not(target_os = "ios"))]
fn ends_in(written: &mut Written, dir: Option<&OsStr>) {
    write_failed_in(written, dir);
    if let Written::At(path) = &*written { std::fs::remove_file(path).ok(); }
    if *written != Written::NotYet { *written = Written::NoFile; }
}

/// What the file says.
#[cfg(not(target_os = "ios"))]
struct Signal { pid: u32, bundle_id: String, ms: u64, error: Option<String> }

#[cfg(not(target_os = "ios"))]
impl Signal {
    fn json(&self) -> String {
        let quote = |text: &str| serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
        let id = quote(&self.bundle_id);
        let rune = env!("CARGO_PKG_VERSION");
        match &self.error {
            None => format!(r#"{{"pid":{},"bundle_id":{id},"ready_ms":{},"rune":"{rune}"}}"#, self.pid, self.ms),
            Some(error) => format!(r#"{{"pid":{},"bundle_id":{id},"failed_ms":{},"error":{},"rune":"{rune}"}}"#, self.pid, self.ms, quote(error)),
        }
    }

    /// Writes the file into `dir`, made 0700 if it's missing, through a temporary file renamed
    /// over it. Nothing without a `dir`.
    fn write_in(&self, dir: Option<&OsStr>) -> Option<std::io::Result<PathBuf>> {
        let dir = Path::new(dir.filter(|dir| !dir.is_empty())?);
        Some((|| {
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder.create(dir)?;
            let name = format!("{}.{}", self.bundle_id.replace(['/', '\\'], "_"), self.pid);
            let path = dir.join(&name);
            let temp = dir.join(format!(".{name}.tmp"));
            let mut file = std::fs::File::create(&temp)?;
            file.write_all(format!("{}\n", self.json()).as_bytes())?;
            drop(file);
            std::fs::rename(&temp, &path).inspect_err(|_| { std::fs::remove_file(&temp).ok(); })?;
            Ok(path)
        })())
    }
}

/// The main bundle's identifier on macOS, else the executable's name.
#[cfg(not(target_os = "ios"))]
fn bundle_id() -> String {
    #[cfg(target_os = "macos")]
    if let Some(id) = main_bundle_id() { return id; }
    std::env::current_exe().ok().and_then(|exe| exe.file_name().map(|name| name.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "rune-app".into())
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn main_bundle_id() -> Option<String> {
    use objc2_foundation::NSString;
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    // SAFETY: NSBundle reads, which are thread-safe.
    unsafe {
        let bundle: Option<Retained<AnyObject>> = msg_send![class!(NSBundle), mainBundle];
        let id: Option<Retained<NSString>> = msg_send![&*bundle?, bundleIdentifier];
        id.map(|id| id.to_string()).filter(|id| !id.is_empty())
    }
}

/// Removes the file when the process exits through `exit`, as AppKit's Quit does.
#[allow(unsafe_code)]
#[cfg(not(target_os = "ios"))]
fn on_exit() {
    #[cfg(unix)]
    {
        extern "C" fn at_exit() { ends() }
        // SAFETY: registers a plain function with no captured state.
        unsafe { libc::atexit(at_exit) };
    }
}

#[cfg(all(not(target_os = "ios"), test))]
#[path = "ready_signal_tests.rs"]
pub(crate) mod tests;

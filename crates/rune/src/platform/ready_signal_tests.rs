#![cfg(not(target_os = "ios"))]
use super::*;

fn scratch(name: &str) -> PathBuf {
    let nanos = crate::time::system_now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("rune-{name}-{}-{nanos}", std::process::id()))
}

static SERIAL: Mutex<()> = Mutex::new(());

pub(crate) fn in_dir(dir: &Path) -> std::sync::MutexGuard<'static, ()> {
    let serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    *WRITTEN.lock().unwrap_or_else(|e| e.into_inner()) = Written::NotYet;
    *TEST_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir.as_os_str().to_owned());
    serial
}

pub(crate) fn read(dir: &Path) -> serde_json::Value {
    let path = dir.join(format!("{}.{}", bundle_id(), std::process::id()));
    let text = std::fs::read_to_string(&path).expect("the ready file");
    assert!(text.ends_with('\n') && text.lines().count() == 1, "{text:?}");
    serde_json::from_str(&text).unwrap()
}

/// The first `on_ready` writes `<bundle id>.<pid>` as one line of JSON into a directory it
/// makes private; later ones write nothing; exiting removes it.
#[test]
fn a_launcher_can_wait_for_the_ready_file() {
    let root = scratch("ready");
    let dir = root.join("ready");
    let _serial = in_dir(&dir);
    ready();
    let json = read(&dir);
    assert_eq!(json["pid"], std::process::id());
    assert_eq!(json["bundle_id"], bundle_id());
    assert_eq!(json["rune"], env!("CARGO_PKG_VERSION"));
    assert!(json["ready_ms"].is_u64());
    assert!(json.get("error").is_none());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temporary file is left");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    }

    failed("the GPU device was lost");
    write_failed();
    assert!(read(&dir).get("error").is_none(), "a GPU lost after the process was ready changes nothing");

    ends();
    assert!(!dir.join(format!("{}.{}", bundle_id(), std::process::id())).exists(), "exiting removes it");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_launcher_learns_the_process_failed_before_it_was_ready() {
    let root = scratch("failed");
    let _serial = in_dir(&root);
    failed("the GPU device was lost");
    ready();
    assert!(!root.exists(), "nothing is written until the UI thread's next turn");
    write_failed();
    let json = read(&root);
    assert_eq!(json["pid"], std::process::id());
    assert_eq!(json["error"], "the GPU device was lost");
    assert!(json["failed_ms"].is_u64());
    assert!(json.get("ready_ms").is_none());

    ready();
    write_failed();
    assert_eq!(read(&root)["error"], "the GPU device was lost", "the first outcome stays");
    ends();
    assert_eq!(read(&root)["error"], "the GPU device was lost", "a failure outlives the process");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn a_failure_is_written_when_the_process_ends_before_its_next_turn() {
    let root = scratch("exited");
    let _serial = in_dir(&root);
    failed("the GPU device was lost");
    ends();
    assert_eq!(read(&root)["error"], "the GPU device was lost");
    std::fs::remove_dir_all(&root).ok();
}

#[cfg(unix)]
#[test]
fn a_failure_is_written_when_the_process_exits_through_exit() {
    const CHILD: &str = "RUNE_READY_EXIT_CHILD";
    if std::env::var_os(CHILD).is_some() {
        failed("the GPU device was lost");
        std::process::exit(0);
    }
    let root = scratch("exit");
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "platform::ready_signal::tests::a_failure_is_written_when_the_process_exits_through_exit", "--test-threads=1"])
        .env(CHILD, "1")
        .env(VAR, &root)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let pid = child.id();
    assert!(child.wait_with_output().unwrap().status.success());
    let path = root.join(format!("{}.{pid}", bundle_id()));
    let json: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("the failed file")).unwrap();
    assert_eq!(json["pid"], pid);
    assert_eq!(json["error"], "the GPU device was lost");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn without_the_variable_nothing_is_written() {
    let signal = Signal { pid: 7, bundle_id: "com.example.app".into(), ms: 412, error: None };
    assert!(signal.write_in(None).is_none());
    assert!(signal.write_in(Some(OsStr::new(""))).is_none());
    assert_eq!(signal.json(), format!(r#"{{"pid":7,"bundle_id":"com.example.app","ready_ms":412,"rune":"{}"}}"#, env!("CARGO_PKG_VERSION")));
    let failed = Signal { error: Some("lost \"it\"".into()), ..signal };
    assert_eq!(failed.json(), format!(r#"{{"pid":7,"bundle_id":"com.example.app","failed_ms":412,"error":"lost \"it\"","rune":"{}"}}"#, env!("CARGO_PKG_VERSION")));
}

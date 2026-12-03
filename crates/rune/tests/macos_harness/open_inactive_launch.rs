//! An app launched with `App::open_inactive` opens its window without activating, so the app
//! that was frontmost stays frontmost. Starts a helper app to hold the front first (handed to it
//! with CuaDriver when nothing yields), so it only runs with RUNE_GUI_TESTS=1 in a logged-in
//! macOS GUI session.

pub fn main() { mac::main() }

#[cfg(target_os = "macos")]
mod mac {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::Duration;
    use rune::*;
    use crate::macos_support::{activate_helper, app_active, frontmost_pid, on_main, wait};

    const HELPER: &str = "RUNE_OPEN_INACTIVE_LAUNCH_HELPER";

    fn view<S>(_: &S, _: &mut Cx<S>) -> El { text("open inactive launch") }

    fn helper() {
        std::thread::spawn(|| { std::thread::sleep(Duration::from_secs(60)); std::process::exit(0) });
        let app = App::new(AppSpec::new("open inactive helper", (240.0, 80.0), || (), view)).args(Vec::new());
        let handle = app.handle();
        std::thread::spawn(move || {
            activate_helper(&handle, std::process::id() as i32);
            let mut out = std::io::stdout();
            writeln!(out, "front").ok();
            out.flush().ok();
        });
        app.run();
    }

    pub fn main() {
        if std::env::var_os(HELPER).is_some() { return helper() }
        if std::env::var_os("RUNE_GUI_TESTS").is_none() {
            println!("open_inactive_launch: skipped (set RUNE_GUI_TESTS=1 in a GUI session)");
            return;
        }
        std::thread::spawn(|| { std::thread::sleep(Duration::from_secs(90)); eprintln!("timeout"); std::process::exit(2) });
        let exe = std::env::current_exe().unwrap_or_else(|e| panic!("current exe: {e}"));
        let spawned = Command::new(exe).env_remove("RUNE_HARNESS_SUITE").env(HELPER, "1").stdout(Stdio::piped()).spawn();
        let mut child = spawned.unwrap_or_else(|e| panic!("helper: {e}"));
        let pid = child.id() as i32;
        let mut line = String::new();
        if let Some(stdout) = child.stdout.take() {
            BufReader::new(stdout).read_line(&mut line).ok();
        }
        assert_eq!(line.trim(), "front", "the helper didn't take the front");

        rune::orderly_exit();
        let app = App::new(AppSpec::new("open inactive launch", (240.0, 120.0), || (), view)).args(Vec::new())
            .open_inactive();
        let main = app.handle();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            wait("the window to open", || main.is_visible());
            std::thread::sleep(Duration::from_millis(800));
            tx.send(on_main(&main, || (app_active(), frontmost_pid()))).ok();
            main.quit();
        });
        app.run();
        child.kill().ok();
        child.wait().ok();
        let Ok((active, front)) = rx.try_recv() else { panic!("open_inactive_launch didn't finish") };
        let me = std::process::id() as i32;
        assert!(!active && front == pid,
            "an open_inactive launch activated: active={active}, frontmost={front} (helper {pid}, this app {me})");
        println!("open_inactive_launch: ok");
    }
}

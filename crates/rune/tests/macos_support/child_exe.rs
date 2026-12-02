use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const PARENT: &str = "RUNE_TEST_PARENT";

/// The running test binary, alone in a folder for child processes to start from: an unbundled
/// executable's folder is its main bundle, which AppKit lists the first time anything asks for it,
/// and `target/<profile>/deps` can hold hundreds of thousands of files. Each build gets one folder,
/// kept between runs, so repeat runs start from the same path (and, when it could be hard-linked,
/// the same file; a copy is made again on every run). Staging a new build removes this binary's
/// earlier builds, and whatever any build of the same test left in earlier layouts.
pub struct ChildExe {
    exe: PathBuf,
}

impl ChildExe {
    pub fn new() -> Self {
        let built = std::env::current_exe().expect("current_exe");
        let name = built.file_name().expect("executable name").to_owned();
        let id = std::fs::metadata(&built).expect("the test binary's metadata");
        let tmp = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
        let builds = tmp.join("child-exe");
        let build = format!("{}-{:x}-{:x}", name.to_string_lossy(), id.dev(), id.ino());
        let dir = builds.join(&build);
        let exe = dir.join(&name);
        if !same_file(&built, &exe) {
            std::fs::create_dir_all(&dir).expect("create the child's folder");
            let staged = dir.join(format!(".staging-{}", std::process::id()));
            std::fs::remove_file(&staged).ok();
            std::fs::hard_link(&built, &staged)
                .or_else(|_| std::fs::copy(&built, &staged).map(drop))
                .expect("place the child executable in its own folder");
            std::fs::rename(&staged, &exe).expect("move the child executable into place");
            std::fs::remove_file(&staged).ok();
            remove_other_builds(&tmp, &builds, &name.to_string_lossy(), &build);
        }
        Self { exe }
    }

    /// A command that starts the staged binary, telling it which process started it (see
    /// [`exit_with_parent`](super::exit_with_parent)).
    pub fn command(&self) -> Command {
        let mut command = Command::new(&self.exe);
        command.env(PARENT, std::process::id().to_string());
        command
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

fn remove_other_builds(tmp: &Path, builds: &Path, name: &str, build: &str) {
    let test = env!("CARGO_CRATE_NAME");
    let other_build = |entry: &str| is_binary_of(test, entry) || (entry.starts_with(&format!("{name}-")) && entry != build);
    for entry in std::fs::read_dir(builds).into_iter().flatten().flatten() {
        if other_build(&entry.file_name().to_string_lossy()) {
            remove(&entry.path());
        }
    }
    for entry in std::fs::read_dir(tmp).into_iter().flatten().flatten() {
        let per_run = entry.file_name().to_string_lossy().starts_with("child-exe-");
        let holds_test = || {
            std::fs::read_dir(entry.path())
                .into_iter()
                .flatten()
                .flatten()
                .any(|file| is_binary_of(test, &file.file_name().to_string_lossy()))
        };
        if per_run && holds_test() {
            remove(&entry.path());
        }
    }
}

fn is_binary_of(test: &str, entry: &str) -> bool {
    let hash = entry.strip_prefix(test).and_then(|rest| rest.strip_prefix('-'));
    hash.is_some_and(|hash| hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn remove(path: &Path) {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path).ok(),
        Ok(_) => std::fs::remove_file(path).ok(),
        Err(_) => None,
    };
}

/// For a harness-free test whose checks use AppKit in-process: in the process cargo started,
/// runs this binary again from its [`ChildExe`] folder and exits with the child's result; in
/// that child, returns so the checks run on its main thread.
pub fn rerun_alone() {
    const CHILD: &str = "RUNE_TEST_RERUN_ALONE";
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let status = ChildExe::new().command().env(CHILD, "1").status().expect("start the test's own child");
    assert!(status.success(), "the test's checks failed in its child ({status})");
    std::process::exit(0);
}

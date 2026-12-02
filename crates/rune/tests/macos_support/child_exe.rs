use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The running test binary, alone in a folder for child processes to start from: an unbundled
/// executable's folder is its main bundle, which AppKit lists the first time anything asks for it,
/// and `target/<profile>/deps` can hold hundreds of thousands of files. Each build gets one folder,
/// kept between runs, so repeat runs start from the same path (and, when it could be hard-linked,
/// the same file; a copy is made again on every run); folders of the same test's earlier builds
/// are removed when a new build is staged.
pub struct ChildExe {
    exe: PathBuf,
}

impl ChildExe {
    pub fn new() -> Self {
        let built = std::env::current_exe().expect("current_exe");
        let name = built.file_name().expect("executable name").to_owned();
        let id = std::fs::metadata(&built).expect("the test binary's metadata");
        let builds = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("child-exe").join(&name);
        let dir = builds.join(format!("{:x}-{:x}", id.dev(), id.ino()));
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
            for old in std::fs::read_dir(&builds).into_iter().flatten().flatten() {
                if old.path() != dir {
                    std::fs::remove_dir_all(old.path()).ok();
                }
            }
        }
        Self { exe }
    }

    pub fn command(&self) -> Command {
        Command::new(&self.exe)
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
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

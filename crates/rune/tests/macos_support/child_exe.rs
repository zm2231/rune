use std::path::PathBuf;
use std::process::Command;

/// The running test binary, alone in a folder for child processes to start from: an unbundled
/// executable's folder is its main bundle, which `NSApplication.shared` lists as it starts, and
/// `target/<profile>/deps` can hold hundreds of thousands of files.
pub struct ChildExe {
    dir: PathBuf,
    exe: PathBuf,
}

impl ChildExe {
    pub fn new() -> Self {
        let built = std::env::current_exe().expect("current_exe");
        let name = built.file_name().expect("executable name");
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("child-exe-{}", std::process::id()));
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).expect("create the child's folder");
        let exe = dir.join(name);
        std::fs::hard_link(&built, &exe)
            .or_else(|_| std::fs::copy(&built, &exe).map(drop))
            .expect("place the child executable in its own folder");
        Self { dir, exe }
    }

    pub fn command(&self) -> Command {
        Command::new(&self.exe)
    }

    pub fn remove(&self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

impl Drop for ChildExe {
    fn drop(&mut self) {
        self.remove();
    }
}

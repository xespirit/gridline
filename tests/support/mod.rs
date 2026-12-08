use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

static NEXT_DIRECTORY: AtomicU64 = AtomicU64::new(0);

pub struct TempDirectory(pub PathBuf);

impl TempDirectory {
    pub fn new() -> Self {
        let sequence = NEXT_DIRECTORY.fetch_add(1, Ordering::Relaxed);
        let name = format!("gridline-test-{}-{sequence}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).expect("create isolated test directory");

        Self(path)
    }
}

impl Drop for TempDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn wait_until(mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);

    while !ready() {
        assert!(Instant::now() < deadline, "background operation timed out");
        thread::sleep(Duration::from_millis(5));
    }
}

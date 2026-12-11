//! Writing files so that a crash or power cut never leaves one half
//! written: each file is written beside itself under a temporary name,
//! flushed to the disk, and only then renamed over the old one, so the
//! name always holds either the old contents or the new, whole.
//!
//! Flushing to the disk can take tens of milliseconds (more on macOS, where
//! it waits for the drive itself), too long for the frame loop, so the
//! files saved while riding go through [`Writer`], which does it on a
//! thread of its own.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Replace `path` with `bytes`, whole or not at all.
pub fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_as(path, bytes, false)
}

/// As [`write`], for a file only you may read: on Unix its permissions
/// say so; on Windows it lives in your own AppData folder, which other
/// accounts cannot read.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_as(path, bytes, true)
}

fn write_as(path: &Path, bytes: &[u8], private: bool) -> std::io::Result<()> {
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    std::fs::create_dir_all(dir)?;
    let tmp = temp_name(path);
    let written = (|| {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        if private {
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        }
        let mut f = options.open(&tmp)?;
        // The mode above only applies to a new file: a temporary file left
        // by a crash keeps its own, so set it again.
        #[cfg(unix)]
        if private {
            std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        }
        #[cfg(not(unix))]
        let _ = private;
        f.write_all(bytes)?;
        f.sync_all()
    })();
    if let Err(e) = written.and_then(|_| std::fs::rename(&tmp, path)) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    sync_dir(dir);
    Ok(())
}

/// Give a file a new name in the same folder, and make the new name last.
pub fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to)?;
    if let Some(dir) = to.parent() {
        sync_dir(dir);
    }
    Ok(())
}

/// `ride.tcx` is written as `ride.tcx.tmp`.
fn temp_name(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

/// On Unix a rename is only kept through a power cut once the folder
/// holding it is flushed too. Windows keeps it with the file.
fn sync_dir(dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = std::fs::File::open(if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    }) {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

enum Job {
    Write(PathBuf, Vec<u8>),
    Remove(PathBuf),
    Done(Sender<()>),
}

/// Writes files on a thread of its own, one after another in the order
/// asked, so a later save of a file always wins over an earlier one.
pub struct Writer {
    jobs: Sender<Job>,
    failed: Arc<Mutex<Vec<String>>>,
}

impl Writer {
    pub fn new() -> Self {
        let (jobs, rx) = mpsc::channel::<Job>();
        let failed = Arc::new(Mutex::new(Vec::new()));
        let report = failed.clone();
        std::thread::Builder::new()
            .name("file writer".into())
            .spawn(move || run(rx, report))
            .expect("starting the file writer");
        Writer { jobs, failed }
    }

    /// Replace `path` with `bytes` (see [`write`]), soon.
    pub fn write(&self, path: PathBuf, bytes: Vec<u8>) {
        self.send(Job::Write(path, bytes));
    }

    /// Delete `path` once the writes asked for before it are done.
    pub fn remove(&self, path: PathBuf) {
        self.send(Job::Remove(path));
    }

    /// Wait until every file asked for so far is on the disk.
    pub fn flush(&self) {
        let (tx, rx) = mpsc::channel();
        self.send(Job::Done(tx));
        let _ = rx.recv();
    }

    /// What could not be written since last asked, one line each.
    pub fn failures(&self) -> Vec<String> {
        std::mem::take(&mut *self.failed.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn send(&self, job: Job) {
        if let Err(mpsc::SendError(job)) = self.jobs.send(job) {
            // The thread is gone (it never should be): do it here instead.
            run_one(job, &self.failed);
        }
    }
}

fn run(rx: Receiver<Job>, failed: Arc<Mutex<Vec<String>>>) {
    for job in rx {
        run_one(job, &failed);
    }
}

fn run_one(job: Job, failed: &Mutex<Vec<String>>) {
    let res = match &job {
        Job::Write(path, bytes) => write(path, bytes).map_err(|e| (path, e)),
        Job::Remove(path) => match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err((path, e)),
            _ => Ok(()),
        },
        Job::Done(tx) => {
            let _ = tx.send(());
            Ok(())
        }
    };
    if let Err((path, e)) = res {
        failed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(format!("{}: {e}", path.display()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vf-disk-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_file_is_replaced_whole_and_no_temporary_file_is_left() {
        let d = dir("replace");
        let path = d.join("ride.tcx");
        write(&path, b"first").unwrap();
        write(&path, b"second, longer").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second, longer");
        let names: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("ride.tcx")]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A crash part way through a write leaves only the temporary file
    /// half written; the file itself keeps what it had.
    #[test]
    fn a_half_written_temporary_file_does_not_touch_the_file() {
        let d = dir("crash");
        let path = d.join("state.json");
        write(&path, b"{\"whole\": true}").unwrap();
        std::fs::write(d.join("state.json.tmp"), b"{\"wh").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"{\"whole\": true}");
        // The next save writes over the leftover and replaces the file.
        write(&path, b"{}").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"{}");
        assert!(!d.join("state.json.tmp").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_failed_write_keeps_the_old_file() {
        let d = dir("fail");
        let path = d.join("state.json");
        write(&path, b"old").unwrap();
        // A folder in the temporary file's place makes the write fail.
        std::fs::create_dir_all(d.join("state.json.tmp")).unwrap();
        assert!(write(&path, b"new").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_writer_keeps_the_order_asked() {
        let d = dir("writer");
        let path = d.join("in-progress.tcx");
        let w = Writer::new();
        for i in 0..20 {
            w.write(path.clone(), format!("minute {i}").into_bytes());
        }
        w.flush();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "minute 19");
        // A removal asked after a write happens after it.
        w.write(path.clone(), b"last".to_vec());
        w.remove(path.clone());
        w.flush();
        assert!(!path.exists());
        assert!(w.failures().is_empty());
        // A failure is reported once.
        std::fs::create_dir_all(d.join("blocked.json.tmp")).unwrap();
        w.write(d.join("blocked.json"), b"x".to_vec());
        w.flush();
        assert_eq!(w.failures().len(), 1);
        assert!(w.failures().is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }
}

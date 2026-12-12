//! Shared Unix (macOS and Linux) helpers: per-user runtime folder, single-instance file
//! locks, the "show window" wake socket, and small command-runner utilities.

use std::{
    ffi::OsStr,
    fs::{self, File, OpenOptions, TryLockError},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use crate::{PlatformError, SingleInstanceGuard, WakeSignal};

/// Turns a Windows-style object name such as `Local\wally-gui` into a safe file stem.
pub(crate) fn object_file_stem(name: &str) -> String {
    let last = name.rsplit(['\\', '/']).next().unwrap_or(name);
    let cleaned: String = last
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        String::from("wally")
    } else {
        cleaned
    }
}

/// Numeric id of the current user, read from the home folder's owner (no `libc` needed).
pub(crate) fn current_uid() -> Option<u32> {
    let home = std::env::var_os("HOME")?;
    fs::metadata(home).ok().map(|meta| meta.uid())
}

/// Private per-user folder for lock files and the wake socket (mode `0700`).
pub(crate) fn runtime_dir() -> Result<PathBuf, PlatformError> {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    let uid = current_uid().map_or_else(|| String::from("user"), |uid| uid.to_string());
    let dir = base.join(format!("wally-{uid}"));
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)
        .map_err(|err| PlatformError::Api(format!("cannot create {}: {err}", dir.display())))?;
    Ok(dir)
}

struct FileLockGuard {
    _file: File,
}

impl SingleInstanceGuard for FileLockGuard {}

/// Takes an exclusive advisory lock on `<runtime>/<name>.lock`; the OS drops it when the
/// process exits, so a crash never leaves a stale lock behind.
pub(crate) fn acquire_file_lock(
    name: &str,
) -> Result<Option<Box<dyn SingleInstanceGuard>>, PlatformError> {
    let path = runtime_dir()?.join(format!("{}.lock", object_file_stem(name)));
    acquire_lock_at(&path)
}

pub(crate) fn acquire_lock_at(
    path: &Path,
) -> Result<Option<Box<dyn SingleInstanceGuard>>, PlatformError> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(|err| PlatformError::Api(format!("cannot open {}: {err}", path.display())))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(Box::new(FileLockGuard { _file: file }))),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(err)) => Err(PlatformError::Api(format!(
            "cannot lock {}: {err}",
            path.display()
        ))),
    }
}

struct SocketWake {
    listener: UnixListener,
}

impl WakeSignal for SocketWake {
    fn wait_for_wake(&self) -> bool {
        self.listener.accept().is_ok()
    }
}

/// Listens on `<runtime>/<name>.sock`. Only the instance holding the GUI lock calls this,
/// so removing a stale socket left by a crashed run is safe.
pub(crate) fn create_socket_listener(name: &str) -> Result<Box<dyn WakeSignal>, PlatformError> {
    let path = runtime_dir()?.join(format!("{}.sock", object_file_stem(name)));
    create_listener_at(&path)
}

pub(crate) fn create_listener_at(path: &Path) -> Result<Box<dyn WakeSignal>, PlatformError> {
    let _ = fs::remove_file(path);
    let listener = UnixListener::bind(path)
        .map_err(|err| PlatformError::Api(format!("cannot listen on {}: {err}", path.display())))?;
    Ok(Box::new(SocketWake { listener }))
}

/// Pokes a running instance; returns `Ok(false)` when nobody is listening.
pub(crate) fn signal_socket(name: &str) -> Result<bool, PlatformError> {
    let path = runtime_dir()?.join(format!("{}.sock", object_file_stem(name)));
    Ok(signal_socket_at(&path))
}

pub(crate) fn signal_socket_at(path: &Path) -> bool {
    UnixStream::connect(path).is_ok()
}

/// Runs `program` with `args`, returning stdout on success or stderr as the error text.
pub(crate) fn run<S: AsRef<OsStr>>(program: &str, args: &[S]) -> Result<String, PlatformError> {
    let output = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| PlatformError::Api(format!("failed to run {program}: {err}")))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(PlatformError::Api(format!(
            "{program} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

/// Starts `program` detached (used for opening the browser) without waiting for it.
pub(crate) fn spawn_detached<S: AsRef<OsStr>>(
    program: &str,
    args: &[S],
) -> Result<(), PlatformError> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| PlatformError::Api(format!("failed to run {program}: {err}")))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Returns `true` when `program` is an executable file on `PATH`.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn command_exists(program: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| {
            fs::metadata(dir.join(program))
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        })
    })
}

/// Absolute path to an image as a string, rejecting paths that are not valid UTF-8.
pub(crate) fn utf8_path(path: &Path) -> Result<String, PlatformError> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|err| PlatformError::InvalidPath(err.to_string()))?
            .join(path)
    };
    absolute
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| PlatformError::InvalidPath(format!("{} is not UTF-8", path.display())))
}

/// Writes `contents` to `path`, creating parent folders.
pub(crate) fn write_file(path: &Path, contents: &str) -> Result<(), PlatformError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            PlatformError::Api(format!("cannot create {}: {err}", parent.display()))
        })?;
    }
    fs::write(path, contents)
        .map_err(|err| PlatformError::Api(format!("cannot write {}: {err}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wally-unix-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    #[test]
    fn object_names_become_safe_file_stems() {
        assert_eq!(object_file_stem("Local\\wally-gui"), "wally-gui");
        assert_eq!(object_file_stem("a/b c"), "b_c");
        assert_eq!(object_file_stem(""), "wally");
    }

    #[test]
    fn file_lock_blocks_a_second_holder_until_dropped() {
        let dir = temp_path("lock");
        let path = dir.join("test.lock");
        let first = acquire_lock_at(&path).expect("lock").expect("first holder");
        assert!(acquire_lock_at(&path).expect("query").is_none());
        drop(first);
        assert!(acquire_lock_at(&path).expect("relock").is_some());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn wake_socket_delivers_a_signal() {
        let dir = temp_path("wake");
        let path = dir.join("show.sock");
        assert!(!signal_socket_at(&path));
        let listener = create_listener_at(&path).expect("listen");
        let waiter = std::thread::spawn(move || listener.wait_for_wake());
        assert!(signal_socket_at(&path));
        assert!(waiter.join().expect("join"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn finds_programs_on_path() {
        assert!(command_exists("sh"));
        assert!(!command_exists("wally-definitely-not-a-real-program"));
    }
}

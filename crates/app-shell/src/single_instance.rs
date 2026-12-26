use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};

pub(crate) const LOCK_FILE_NAME: &str = "instance.lock";

#[derive(Debug, thiserror::Error)]
pub enum AcquireError {
    #[error("another SupportOS+ instance is already running")]
    AlreadyRunning,
    #[error("failed to acquire the instance lock: {0}")]
    Io(#[source] std::io::Error),
}

pub struct InstanceLock {
    file: File,
    path: PathBuf,
}

impl InstanceLock {
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        platform::release(&self.file);
    }
}

pub fn acquire(data_dir: &Path) -> Result<InstanceLock, AcquireError> {
    std::fs::create_dir_all(data_dir).map_err(AcquireError::Io)?;
    let path = data_dir.join(LOCK_FILE_NAME);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(AcquireError::Io)?;
    platform::lock(&file)?;
    Ok(InstanceLock { file, path })
}

#[cfg(unix)]
mod platform {
    use std::fs::File;
    use std::io::ErrorKind;
    use std::os::fd::AsRawFd;

    use super::AcquireError;

    pub(super) fn lock(file: &File) -> Result<(), AcquireError> {
        // SAFETY: `file` is an open `File`, so the raw descriptor is valid for the
        // duration of the call and stays open while the lock is held; `flock` only
        // reads that integer argument and touches no Rust memory.
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if rc != 0 {
            let err = std::io::Error::last_os_error();
            return match err.kind() {
                ErrorKind::WouldBlock => Err(AcquireError::AlreadyRunning),
                _ => Err(AcquireError::Io(err)),
            };
        }
        Ok(())
    }

    pub(super) fn release(file: &File) {
        // SAFETY: the lock file is still open here, so its descriptor is a valid
        // `flock` target; the unlock is best effort and ignores the return code.
        let _ = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_UN) };
    }
}

#[cfg(windows)]
mod platform {
    use std::fs::File;
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Foundation::{ERROR_LOCK_VIOLATION, HANDLE};
    use windows_sys::Win32::Storage::FileSystem::{
        LOCKFILE_EXCLUSIVE_LOCK, LOCKFILE_FAIL_IMMEDIATELY, LockFileEx, UnlockFileEx,
    };
    use windows_sys::Win32::System::IO::OVERLAPPED;

    use super::AcquireError;

    const LOCK_FLAGS: u32 = LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY;

    pub(super) fn lock(file: &File) -> Result<(), AcquireError> {
        let handle: HANDLE = file.as_raw_handle();
        let mut overlapped = OVERLAPPED::default();
        // SAFETY: `handle` comes from an open `File` and `overlapped` is a live,
        // zero-initialised `OVERLAPPED` that outlives the call; those are the only
        // handle and pointer preconditions of `LockFileEx`.
        let acquired = unsafe { LockFileEx(handle, LOCK_FLAGS, 0, 1, 0, &raw mut overlapped) };
        if acquired == 0 {
            let err = std::io::Error::last_os_error();
            return if is_lock_violation(&err) {
                Err(AcquireError::AlreadyRunning)
            } else {
                Err(AcquireError::Io(err))
            };
        }
        Ok(())
    }

    pub(super) fn release(file: &File) {
        let handle: HANDLE = file.as_raw_handle();
        let mut overlapped = OVERLAPPED::default();
        // SAFETY: `handle` is the still-open lock file handle and `overlapped` is a
        // live, zero-initialised value for the duration of the call; the unlock is
        // best effort and ignores the return code.
        let _ = unsafe { UnlockFileEx(handle, 0, 1, 0, &raw mut overlapped) };
    }

    fn is_lock_violation(err: &std::io::Error) -> bool {
        matches!(err.raw_os_error(), Some(code) if u32::try_from(code) == Ok(ERROR_LOCK_VIOLATION))
    }
}

#[cfg(not(any(unix, windows)))]
compile_error!("single-instance locking is implemented for Unix and Windows only");

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> crate::testsupport::TempDir {
        crate::testsupport::TempDir::new(&format!("spp-shell-lock-{tag}"))
    }
    fn cleanup(dir: &Path) {
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn second_lock_on_same_file_is_rejected() {
        let dir = temp_dir("second");
        let first = acquire(&dir).expect("first acquire");
        match acquire(&dir) {
            Err(AcquireError::AlreadyRunning) => {}
            Err(e) => panic!("expected AlreadyRunning, got: {e}"),
            Ok(_) => panic!("expected AlreadyRunning, got Ok"),
        }
        drop(first);
        let again = acquire(&dir).expect("acquire after release");
        drop(again);
        cleanup(&dir);
    }

    #[test]
    fn lock_file_is_created_with_expected_name() {
        let dir = temp_dir("created");
        let lock = acquire(&dir).expect("acquire");
        let expected = dir.join(LOCK_FILE_NAME);
        assert!(expected.is_file(), "lock file must exist");
        assert_eq!(lock.path(), expected);
        drop(lock);
        cleanup(&dir);
    }

    #[test]
    fn the_lock_is_released_when_the_guard_is_dropped() {
        let dir = temp_dir("released");
        let lock = acquire(&dir).expect("acquire");
        let path = lock.path();
        drop(lock);
        let again = acquire(&dir).expect("acquire after drop");
        assert_eq!(again.path(), path);
        drop(again);
        cleanup(&dir);
    }
}

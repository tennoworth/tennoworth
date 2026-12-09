//! OS-specific filesystem + user helpers shared across the core.
//!
//! Two cross-cutting invariants live here:
//!   * secrets and partial-state files are created at 0600 from the first
//!     syscall (`atomic_file` with `Access::Private` for a file replaced whole,
//!     `write_restricted` otherwise), never chmod'd after a default-umask
//!     create - there's no window where another local user can read them;
//!   * files written under `~` while running as root via `sudo` are chowned
//!     back to `$SUDO_USER` (`chown_to_real_user`) so the user's file manager
//!     can still read them.

use anyhow::{Context, Result};
use std::fs;
use std::path::PathBuf;

/// Writes `bytes` to `path`, creating the file at 0o600 from the first
/// syscall on Unix. This avoids the race window where a default-umask
/// (0o644) file exists on disk before a later `restrict_file_perms` call
/// tightens it - a window in which another local user can read the
/// secret content. On Windows file ACLs are user-scoped by default; fall
/// back to plain write there.
pub fn write_restricted(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(path)
            .with_context(|| format!("creating {} with mode 0600", path.display()))?;
        f.write_all(bytes)
            .with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))
    }
}

#[cfg(unix)]
pub fn restrict_dir_perms(path: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
pub fn restrict_dir_perms(_path: &std::path::Path) {}

/// The account that ran `sudo`, when this process is root through sudo.
#[cfg(unix)]
struct SudoUser {
    uid: libc::uid_t,
    gid: libc::gid_t,
    home: PathBuf,
}

#[cfg(unix)]
fn sudo_user() -> Option<SudoUser> {
    if unsafe { libc::geteuid() } != 0 {
        return None;
    }
    let user = std::env::var("SUDO_USER").ok()?;
    let c_user = std::ffi::CString::new(user).ok()?;
    // getpwnam returns static storage: copy everything out before another
    // libc call can overwrite it.
    unsafe {
        let pw = libc::getpwnam(c_user.as_ptr());
        if pw.is_null() {
            return None;
        }
        let dir = std::ffi::CStr::from_ptr((*pw).pw_dir);
        Some(SudoUser {
            uid: (*pw).pw_uid,
            gid: (*pw).pw_gid,
            home: PathBuf::from(dir.to_string_lossy().into_owned()),
        })
    }
}

#[cfg(unix)]
pub fn real_user_home() -> Option<PathBuf> {
    // Resolve $SUDO_USER's home when invoked via sudo so we don't drop the
    // file into /root.
    sudo_user().map(|u| u.home)
}

#[cfg(not(unix))]
pub fn real_user_home() -> Option<PathBuf> {
    None
}

pub fn dirs_home() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

#[cfg(unix)]
pub fn chown_to_real_user(path: &std::path::Path) {
    let Some(user) = sudo_user() else {
        return;
    };
    let Ok(c_path) = std::ffi::CString::new(path.to_string_lossy().into_owned()) else {
        return;
    };
    unsafe {
        libc::chown(c_path.as_ptr(), user.uid, user.gid);
    }
}

#[cfg(not(unix))]
pub fn chown_to_real_user(_path: &std::path::Path) {}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::env;

    fn tmp_path(name: &str) -> PathBuf {
        let mut p = env::temp_dir();
        p.push(format!("wfmcore-test-{}-{}.bin", std::process::id(), name));
        p
    }

    #[test]
    fn write_restricted_creates_file_at_0600_from_first_syscall() {
        use std::os::unix::fs::PermissionsExt;
        let path = tmp_path("perms");
        let _ = std::fs::remove_file(&path);
        write_restricted(&path, b"hello").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            mode, 0o600,
            "file must be created at 0600, not chmod'd later"
        );
        let _ = std::fs::remove_file(&path);
    }
}

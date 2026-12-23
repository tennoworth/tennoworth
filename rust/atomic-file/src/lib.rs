//! The one way the workspace replaces a file in place: bytes go to a hidden
//! sibling, are flushed, and are renamed over the target, whose directory is
//! then flushed too. A reader sees the old file or the new one, never a torn
//! mix, and a crash leaves one of the two rather than an empty file. The fresh
//! sibling cannot inherit a leftover's permissions or follow a link.
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// The process umask decides, as for `std::fs::write`.
    Default,
    /// Readable by this user only (0600 on Unix) from the first byte written.
    /// Windows profile ACLs already keep a user's files to that user.
    Private,
    /// Readable by everyone (0644 on Unix) whatever the umask, for a file another
    /// account serves. Windows behaves as `Default`.
    Published,
}

/// Replaces `path`; the directory must already exist. Callers serialize writers
/// to one path: overlapping writers share the partial file and can expose a
/// short file. Errors name the path the failing step touched.
pub fn write(path: &Path, bytes: &[u8], access: Access) -> io::Result<()> {
    let partial = partial_path(path)?;
    remove(&partial)?;
    let result = fill(&partial, bytes, access).and_then(|()| {
        fs::rename(&partial, path).map_err(|e| at(path, e))?;
        sync_directory(path)
    });
    if result.is_err() {
        let _ = remove(&partial);
    }
    result
}

/// Moves `partial`, filled by another writer, over `path` with the same
/// crash-ordering as `write`. The caller owns `partial`'s name and permissions;
/// on error it is left in place.
pub fn rename(partial: &Path, path: &Path) -> io::Result<()> {
    // Windows flushes only through a handle that may write.
    OpenOptions::new()
        .write(true)
        .open(partial)
        .and_then(|file| file.sync_all())
        .map_err(|e| at(partial, e))?;
    fs::rename(partial, path).map_err(|e| at(path, e))?;
    sync_directory(path)
}

/// Where a write cut short leaves its bytes; code deleting the target because
/// its contents must go removes this too.
pub fn partial_path(path: &Path) -> io::Result<PathBuf> {
    let name = path.file_name().ok_or_else(|| {
        io::Error::new(
            ErrorKind::InvalidInput,
            format!("{}: no file name", path.display()),
        )
    })?;
    let mut hidden = std::ffi::OsString::from(".");
    hidden.push(name);
    hidden.push(".tmp");
    Ok(path.with_file_name(hidden))
}

fn fill(partial: &Path, bytes: &[u8], access: Access) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        match access {
            Access::Default => {}
            Access::Private => {
                options.mode(0o600);
            }
            Access::Published => {
                options.mode(0o644);
            }
        }
    }
    let mut file = options.open(partial).map_err(|e| at(partial, e))?;
    #[cfg(unix)]
    if access == Access::Published {
        use std::os::unix::fs::PermissionsExt;
        // An explicit chmod is not filtered by the umask, unlike the create mode.
        file.set_permissions(fs::Permissions::from_mode(0o644))
            .map_err(|e| at(partial, e))?;
    }
    #[cfg(not(unix))]
    let _ = access;
    file.write_all(bytes).map_err(|e| at(partial, e))?;
    file.sync_all().map_err(|e| at(partial, e))
}

/// Makes the rename itself survive a crash. Windows has no directory handle to
/// flush; NTFS journals the rename.
fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        let parent = match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        fs::File::open(parent)
            .and_then(|dir| dir.sync_all())
            .map_err(|e| at(parent, e))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Deletes `path` so that it stays deleted after a crash. False when there was
/// nothing to delete.
pub fn delete(path: &Path) -> io::Result<bool> {
    match fs::remove_file(path) {
        Ok(()) => sync_directory(path).map(|()| true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(at(path, e)),
    }
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(at(path, e)),
        _ => Ok(()),
    }
}

fn at(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("atomic-file-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn replaces_the_file_and_leaves_nothing_beside_it() {
        let dir = Dir::new("replace");
        let path = dir.0.join("market.json");
        write(&path, b"first", Access::Default).unwrap();
        write(&path, b"second", Access::Default).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(entries(&dir.0), ["market.json"]);
    }

    #[test]
    fn siblings_sharing_a_stem_do_not_share_a_partial_file() {
        let dir = Dir::new("stem");
        write(&dir.0.join("history.json"), b"json", Access::Default).unwrap();
        write(&dir.0.join("history.csv"), b"csv", Access::Default).unwrap();
        assert_eq!(fs::read(dir.0.join("history.json")).unwrap(), b"json");
        assert_eq!(fs::read(dir.0.join("history.csv")).unwrap(), b"csv");
    }

    #[test]
    fn a_failed_write_keeps_the_old_file_and_cleans_up() {
        let dir = Dir::new("failed");
        let path = dir.0.join("state.json");
        write(&path, b"kept", Access::Default).unwrap();
        // A directory where the target is cannot be replaced by a file.
        let blocked = dir.0.join("blocked");
        fs::create_dir(&blocked).unwrap();
        fs::write(blocked.join("child"), b"").unwrap();
        let error = write(&blocked, b"new", Access::Default).unwrap_err();
        assert!(error.to_string().contains("blocked"), "{error}");
        assert_eq!(fs::read(&path).unwrap(), b"kept");
        assert_eq!(entries(&dir.0), ["blocked", "state.json"]);
    }

    #[test]
    fn a_missing_directory_is_an_error_naming_the_path() {
        let dir = Dir::new("missing");
        let path = dir.0.join("absent").join("file.json");
        let error = write(&path, b"x", Access::Default).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::NotFound);
        assert!(error.to_string().contains("absent"), "{error}");
    }

    #[test]
    fn a_path_without_a_file_name_is_refused() {
        let error = write(Path::new("/"), b"x", Access::Default).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidInput);
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_is_never_readable_by_others_even_over_a_stale_partial() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Dir::new("private");
        let path = dir.0.join("policy.json");
        let stale = dir.0.join(".policy.json.tmp");
        fs::write(&stale, b"left by a crash").unwrap();
        fs::set_permissions(&stale, fs::Permissions::from_mode(0o644)).unwrap();
        write(&path, b"secret", Access::Private).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(fs::read(&path).unwrap(), b"secret");
        assert_eq!(entries(&dir.0), ["policy.json"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_planted_at_the_partial_path_is_not_followed() {
        let dir = Dir::new("link");
        let elsewhere = dir.0.join("elsewhere");
        fs::write(&elsewhere, b"untouched").unwrap();
        std::os::unix::fs::symlink(&elsewhere, dir.0.join(".out.json.tmp")).unwrap();
        write(&dir.0.join("out.json"), b"new", Access::Private).unwrap();
        assert_eq!(fs::read(&elsewhere).unwrap(), b"untouched");
        assert_eq!(fs::read(dir.0.join("out.json")).unwrap(), b"new");
    }

    /// The umask is process-wide, so the check runs in a child of this test
    /// binary started under a private umask.
    #[cfg(unix)]
    #[test]
    fn a_published_file_is_readable_by_others_under_a_private_umask() {
        use std::os::unix::fs::PermissionsExt;
        const CHILD: &str = "ATOMIC_FILE_PUBLISHED_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let exe = std::env::current_exe().unwrap();
            let out = std::process::Command::new("sh")
                .arg("-c")
                .arg("umask 077 && exec \"$0\" --exact \"$1\" --nocapture")
                .arg(exe)
                .arg("tests::a_published_file_is_readable_by_others_under_a_private_umask")
                .env(CHILD, "1")
                .output()
                .unwrap();
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(out.status.success(), "{stdout}");
            // A filter that matches nothing also exits 0.
            assert!(
                stdout.contains("1 passed"),
                "the child ran no test: {stdout}"
            );
            return;
        }
        let dir = Dir::new("published");
        let mode = |name: &str, access| {
            let path = dir.0.join(name);
            write(&path, b"feed", access).unwrap();
            fs::metadata(&path).unwrap().permissions().mode() & 0o777
        };
        assert_eq!(mode("private.json", Access::Default), 0o600);
        assert_eq!(mode("feed.json", Access::Published), 0o644);
    }

    #[test]
    fn rename_moves_a_filled_file_into_place() {
        let dir = Dir::new("rename");
        let path = dir.0.join("store.bak");
        let partial = dir.0.join("store.bak.partial");
        fs::write(&path, b"old").unwrap();
        fs::write(&partial, b"copy").unwrap();
        rename(&partial, &path).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"copy");
        assert_eq!(entries(&dir.0), ["store.bak"]);
        let error = rename(&partial, &path).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::NotFound);
        assert!(error.to_string().contains("store.bak.partial"), "{error}");
    }

    #[test]
    fn the_partial_file_is_a_hidden_sibling() {
        assert_eq!(
            partial_path(Path::new("bare.json")).unwrap(),
            Path::new(".bare.json.tmp")
        );
        assert_eq!(
            partial_path(Path::new("out/run.csv.partial")).unwrap(),
            Path::new("out/.run.csv.partial.tmp")
        );
    }

    #[test]
    fn delete_says_whether_there_was_a_file_and_refuses_what_it_cannot_remove() {
        let dir = Dir::new("delete");
        let file = dir.0.join("mark");
        assert!(!delete(&file).unwrap());
        write(&file, b"", Access::Default).unwrap();
        assert!(delete(&file).unwrap());
        assert!(!file.exists());
        fs::create_dir(&file).unwrap();
        assert!(delete(&file).is_err());
    }
}

//! Where the device keeps the key to its warframe.market sign-in file: the OS
//! keyring (Secret Service / Windows Credential Manager), or, where no keyring
//! answers (Steam Deck Gaming Mode starts none), a file beside the sign-in file
//! that only the user can read.
//!
//! The key is random per sign-in and useless without the sign-in file. The file
//! fallback protects the token the way browsers without a keyring protect their
//! cookies: by the user account's file permissions, so anything running as the
//! user can read it. The keyring adds the login session's own lock on top.
//!
//! A keyring entry from the passphrase era holds that era's PBKDF2-derived key,
//! which opens the old file the same way; the session rewrites such a file
//! under a fresh key the first time it opens it.
//!
//! Failures never carry the key itself.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use keyring_core::{CredentialStore, Entry, Error as KeyringError};
use std::path::Path;
use std::sync::{mpsc, Arc};
use std::time::Duration;

const SERVICE: &str = "tennoworth";
const ACCOUNT: &str = "wfm-jwt-key";

/// KDE Plasma ships `ksecretd` DBus-activatable ONLY as
/// `org.kde.secretservicecompat` - no activation file claims
/// `org.freedesktop.secrets` (verified on CachyOS/Plasma, 2026-07) - so the
/// first Secret Service call in a session fails with "name is not
/// activatable" unless the daemon happens to be up. A blocking ping on the
/// compat name activates it; on GNOME (where gnome-keyring owns the name)
/// the dest doesn't exist and this fails harmlessly.
#[cfg(target_os = "linux")]
fn nudge_kde_secret_service() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::process::Command::new("dbus-send")
            .args([
                "--session",
                "--print-reply",
                "--reply-timeout=2000",
                "--dest=org.kde.secretservicecompat",
                "/org/freedesktop/secrets",
                "org.freedesktop.DBus.Peer.Ping",
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    });
}

/// A store opened for this one call, so a keyring that comes up later in the
/// session (or a daemon that restarts) is reached by the next call.
fn entry() -> Result<Entry, KeyringError> {
    #[cfg(target_os = "linux")]
    let store: Arc<CredentialStore> = {
        nudge_kde_secret_service();
        zbus_secret_service_keyring_store::Store::new()?
    };
    #[cfg(target_os = "windows")]
    let store: Arc<CredentialStore> = windows_native_keyring_store::Store::new()?;
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    return Err(KeyringError::NoDefaultStore);
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    Entry::new_in_store(&store, SERVICE, ACCOUNT)
}

/// How long one keyring call may take before it counts as "did not answer".
/// The zbus store sets no D-Bus call timeout, so a Secret Service daemon that
/// takes a call and never replies would otherwise block the caller forever,
/// with the sign-in file's lock held. The same call can be waiting on an
/// unlock prompt the user is typing into, which is far more common than a
/// stall, so the bound is long enough not to cut a prompt off. Unlock and
/// logout both run off the window's thread, so a long wait cannot freeze it.
const STORE_CALL_TIMEOUT: Duration = Duration::from_secs(60);

/// Run one keyring operation on its own thread and give up after `timeout`.
/// A call that has not answered by then is an `Err`, never "no key". The
/// thread it ran on stays blocked until the daemon replies or the process
/// exits; it holds no lock of ours, and its late result is discarded.
fn bounded<T: Send + 'static>(
    timeout: Duration,
    op: impl FnOnce() -> Result<T, KeyringError> + Send + 'static,
) -> Result<T, KeyringError> {
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("keyring-call".into())
        .spawn(move || {
            let _ = tx.send(op());
        })
        .map_err(|e| KeyringError::PlatformFailure(Box::new(e)))?;
    match rx.recv_timeout(timeout) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => Err(KeyringError::NoStorageAccess(
            format!(
                "the keyring did not answer within {} s",
                timeout.as_secs_f32()
            )
            .into(),
        )),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(KeyringError::PlatformFailure(
            "the keyring call ended without a result".into(),
        )),
    }
}

/// Store the key in the keyring. The caller falls back to the key file when
/// this fails.
pub fn store_key(key: &[u8; 32]) -> Result<(), String> {
    let encoded = B64.encode(key);
    bounded(STORE_CALL_TIMEOUT, move || {
        entry().and_then(|e| e.set_password(&encoded))
    })
    .map_err(|e| e.to_string())
}

/// The keyring's key: `Ok(None)` when it has no entry (or one that is not a
/// key), `Err` when the keyring did not answer - a locked wallet, no daemon or
/// one that stalls, which may pass, so the caller must not treat it as "no key".
pub fn load_key() -> Result<Option<[u8; 32]>, String> {
    load_key_within(STORE_CALL_TIMEOUT, || {
        entry().and_then(|e| e.get_password())
    })
}

fn load_key_within(
    timeout: Duration,
    read: impl FnOnce() -> Result<String, KeyringError> + Send + 'static,
) -> Result<Option<[u8; 32]>, String> {
    match bounded(timeout, read) {
        Ok(encoded) => Ok(decode_key(&encoded)),
        Err(KeyringError::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn decode_key(encoded: &str) -> Option<[u8; 32]> {
    let bytes = B64.decode(encoded.trim()).ok()?;
    <[u8; 32]>::try_from(bytes.as_slice()).ok()
}

/// The key file's key, `Ok(None)` when there is no file. An unreadable file is
/// an error rather than "no key", for the same reason as [`load_key`].
pub fn read_key_file(path: &Path) -> Result<Option<[u8; 32]>, String> {
    match std::fs::read_to_string(path) {
        Ok(encoded) => Ok(decode_key(&encoded)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("reading {}: {e}", path.display())),
    }
}

/// Write the key file, readable by the user only.
pub fn write_key_file(path: &Path, key: &[u8; 32]) -> Result<(), String> {
    atomic_file::write(
        path,
        B64.encode(key).as_bytes(),
        atomic_file::Access::Private,
    )
    .map_err(|e| format!("writing the key file: {e}"))?;
    wfm_trading::platform::chown_to_real_user(path);
    Ok(())
}

pub fn remove_key_file(path: &Path) {
    if let Err(e) = std::fs::remove_file(path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            eprintln!("tennoworth: removing the sign-in key file failed: {e}");
        }
    }
}

/// Drop the keyring entry. Called on logout, when the key moves to the file,
/// and when no saved key opens the sign-in file any more.
pub fn forget_key() {
    match bounded(STORE_CALL_TIMEOUT, || {
        entry().and_then(|e| e.delete_credential())
    }) {
        Ok(()) | Err(KeyringError::NoEntry) => {}
        Err(e) => eprintln!("tennoworth: keyring delete failed: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// A daemon that takes the call and never replies: the read must come back
    /// as "did not answer" (so the session reports `keyring_unavailable` and
    /// keeps the sign-in), not hang and not read as "no key".
    #[test]
    fn a_stalled_keyring_read_times_out_as_unavailable() {
        let (release, stalled) = mpsc::channel::<()>();
        let started = Instant::now();
        let read = load_key_within(Duration::from_millis(100), move || {
            let _ = stalled.recv_timeout(Duration::from_secs(10));
            Ok(B64.encode([1u8; 32]))
        });
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the read waited {:?} for a stalled keyring",
            started.elapsed()
        );
        assert!(read.is_err(), "a stalled keyring read as {read:?}");
        drop(release);
    }

    #[test]
    fn an_answering_keyring_is_read_through_the_bound() {
        let key = [3u8; 32];
        assert_eq!(
            load_key_within(Duration::from_secs(5), move || Ok(B64.encode(key))),
            Ok(Some(key))
        );
        assert_eq!(
            load_key_within(Duration::from_secs(5), || Err(KeyringError::NoEntry)),
            Ok(None)
        );
    }
}

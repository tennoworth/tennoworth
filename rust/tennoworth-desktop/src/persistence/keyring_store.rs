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
use std::sync::{mpsc, Arc, Condvar, Mutex, PoisonError};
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
    entry_in(SERVICE)
}

fn entry_in(service: &str) -> Result<Entry, KeyringError> {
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
    Entry::new_in_store(&store, service, ACCOUNT)
}

/// How long one keyring call may take before it counts as "did not answer".
/// The zbus store sets no D-Bus call timeout, so a Secret Service daemon that
/// takes a call and never replies would otherwise block the caller forever,
/// with the sign-in file's lock held. The same call can be waiting on an
/// unlock prompt the user is typing into, which is far more common than a
/// stall, so the bound is long enough not to cut a prompt off. Unlock and
/// logout both run off the window's thread, so a long wait cannot freeze it.
const STORE_CALL_TIMEOUT: Duration = Duration::from_secs(60);

/// Keyring operations reach the daemon one at a time, in the order they were
/// issued. A call that timed out is abandoned, not cancelled: its thread still
/// performs the write or delete once the daemon (or an unlock prompt) answers.
/// Without an order, a logout's late delete could land after the next
/// sign-in's write and remove the new key, signing the player out at the next
/// start. With it, a wedged daemon reads as a timeout to every later caller.
struct CallQueue {
    /// (next ticket to hand out, ticket whose turn it is)
    tickets: Mutex<(u64, u64)>,
    turn: Condvar,
}

impl CallQueue {
    const fn new() -> Self {
        Self {
            tickets: Mutex::new((0, 0)),
            turn: Condvar::new(),
        }
    }

    fn take_ticket(&self) -> u64 {
        let mut t = self.tickets.lock().unwrap_or_else(PoisonError::into_inner);
        t.0 += 1;
        t.0 - 1
    }

    fn wait_for(&self, ticket: u64) {
        let t = self.tickets.lock().unwrap_or_else(PoisonError::into_inner);
        drop(
            self.turn
                .wait_while(t, |t| t.1 != ticket)
                .unwrap_or_else(PoisonError::into_inner),
        );
    }

    fn done(&self) {
        self.tickets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .1 += 1;
        self.turn.notify_all();
    }
}

static KEYRING_CALLS: CallQueue = CallQueue::new();

/// Run one keyring operation on its own thread and give up after `timeout`.
/// A call that has not answered by then is an `Err`, never "no key". The
/// thread it ran on stays blocked until the daemon replies or the process
/// exits, and later calls wait their turn behind it; it holds no lock of the
/// caller's, and its late result is discarded.
fn bounded<T: Send + 'static>(
    timeout: Duration,
    op: impl FnOnce() -> Result<T, KeyringError> + Send + 'static,
) -> Result<T, KeyringError> {
    bounded_in(&KEYRING_CALLS, timeout, op)
}

fn bounded_in<T: Send + 'static>(
    queue: &'static CallQueue,
    timeout: Duration,
    op: impl FnOnce() -> Result<T, KeyringError> + Send + 'static,
) -> Result<T, KeyringError> {
    struct Turn(&'static CallQueue);
    impl Drop for Turn {
        fn drop(&mut self) {
            self.0.done();
        }
    }

    let ticket = queue.take_ticket();
    let (tx, rx) = mpsc::sync_channel(1);
    let spawned = std::thread::Builder::new()
        .name("keyring-call".into())
        .spawn(move || {
            queue.wait_for(ticket);
            let _turn = Turn(queue);
            let _ = tx.send(op());
        });
    if let Err(e) = spawned {
        // The ticket was issued, so its turn must still pass.
        queue.wait_for(ticket);
        queue.done();
        return Err(KeyringError::PlatformFailure(Box::new(e)));
    }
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
    load_key_from(SERVICE)
}

fn load_key_from(service: &'static str) -> Result<Option<[u8; 32]>, String> {
    load_key_within(STORE_CALL_TIMEOUT, move || {
        entry_in(service).and_then(|e| e.get_password())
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

/// Write the key file, readable by the user only. Sign-in saves the key before
/// the sign-in file, so the settings folder may not exist yet.
pub fn write_key_file(path: &Path, key: &[u8; 32]) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
        wfm_trading::platform::restrict_dir_perms(dir);
        wfm_trading::platform::chown_to_real_user(dir);
    }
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
            tracing::warn!("removing the sign-in key file failed: {e}");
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
        Err(e) => tracing::warn!("keyring delete failed: {e}"),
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

    /// A call abandoned after its timeout still runs to completion later. A
    /// call issued after it must reach the keyring only once it has, so a
    /// late delete can never land on top of a newer key.
    #[test]
    fn a_call_issued_after_an_abandoned_one_runs_after_it() {
        let queue: &'static CallQueue = Box::leak(Box::new(CallQueue::new()));
        let log = Arc::new(Mutex::new(Vec::new()));
        let (release, stalled) = mpsc::channel::<()>();

        let first_log = Arc::clone(&log);
        let first = bounded_in(queue, Duration::from_millis(50), move || {
            let _ = stalled.recv_timeout(Duration::from_secs(10));
            first_log.lock().unwrap().push("delete old key");
            Ok(())
        });
        assert!(first.is_err(), "the stalled call answered: {first:?}");

        let second_log = Arc::clone(&log);
        let second = bounded_in(queue, Duration::from_millis(50), move || {
            second_log.lock().unwrap().push("store new key");
            Ok(())
        });
        assert!(
            second.is_err(),
            "the newer call reached the keyring while an older one was still pending"
        );

        drop(release);
        let third_log = Arc::clone(&log);
        bounded_in(queue, Duration::from_secs(5), move || {
            third_log.lock().unwrap().push("read");
            Ok(())
        })
        .expect("the queue drains once the stalled call answers");
        assert_eq!(
            *log.lock().unwrap(),
            ["delete old key", "store new key", "read"]
        );
    }

    /// Every saved Windows sign-in key was written by keyring 3: a generic
    /// credential named `{user}.{service}`, persisted enterprise-wide, holding
    /// the base64 key as UTF-16LE. A store bump that stops finding that entry
    /// signs every Windows player out, so the entry is written here the way
    /// keyring 3 wrote it and read back through the production path.
    #[cfg(windows)]
    #[test]
    fn a_key_saved_by_keyring_3_is_still_read_on_windows() {
        use windows::core::{HSTRING, PCWSTR, PWSTR};
        use windows::Win32::Security::Credentials::{
            CredDeleteW, CredWriteW, CREDENTIALW, CRED_PERSIST_ENTERPRISE, CRED_TYPE_GENERIC,
        };

        const TEST_SERVICE: &str = "tennoworth-keyring3-compat-test";
        let target = HSTRING::from(format!("{ACCOUNT}.{TEST_SERVICE}"));
        let user = HSTRING::from(ACCOUNT);
        let key = [7u8; 32];
        let mut blob: Vec<u8> = B64
            .encode(key)
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();

        struct Delete(HSTRING);
        impl Drop for Delete {
            fn drop(&mut self) {
                // SAFETY: the target is a valid, NUL-terminated wide string.
                let _ = unsafe { CredDeleteW(PCWSTR(self.0.as_ptr()), CRED_TYPE_GENERIC, None) };
            }
        }

        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_ptr() as *mut u16),
            UserName: PWSTR(user.as_ptr() as *mut u16),
            CredentialBlobSize: u32::try_from(blob.len()).unwrap(),
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_ENTERPRISE,
            ..Default::default()
        };
        // SAFETY: every pointer in `credential` outlives the call, and
        // CredWriteW copies what it stores.
        unsafe { CredWriteW(&credential, 0) }.expect("writing the keyring 3 credential");
        let _cleanup = Delete(target.clone());

        assert_eq!(load_key_from(TEST_SERVICE), Ok(Some(key)));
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

    #[test]
    fn the_key_file_is_written_into_a_settings_folder_that_does_not_exist_yet() {
        // Sign-in writes the key before the sign-in file, whose save is what
        // used to create the folder.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wfminv").join("wfm-jwt.key");
        let key = [7u8; 32];
        write_key_file(&path, &key).unwrap();
        assert_eq!(read_key_file(&path).unwrap(), Some(key));
    }
}

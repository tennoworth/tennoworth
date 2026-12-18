//! Desktop warframe.market session - the in-memory decrypted-JWT credential
//! lifecycle.
//!
//! The JWT is saved encrypted under a random key the device keeps (the OS
//! keyring, else a file only the user can read; see `keyring_store`). There is
//! no passphrase, so unlocking needs nothing from the user: `unlock` opens the
//! file with the saved key. The plaintext JWT lives ONLY inside this process's
//! memory for the session - never on disk unencrypted, never in a log line, and
//! never in a value handed back to the SPA. `CmdError` carries a `code` + a
//! human message and nothing else.
//!
//! A listing command with no unlocked session does not unlock on its own. It
//! returns a typed `needs_login` (no sign-in file on this machine) or
//! `needs_unlock` (a sign-in file is present, the session is not open yet), and
//! the SPA calls `unlock_jwt` or opens the sign-in dialog.
use crate::poison::guard;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wfm_trading::auth::{
    decrypt_jwt_with_key, encrypt_jwt, new_jwt_key, validate_platform, EncryptedJwt, JWT_FORMAT_V1,
};
use wfm_trading::orders::listing::{warm_unlocked, Unlocked};
use wfm_trading::orders::pending::{journal_state, JournalState};
use wfm_trading::orders::plan::PlanGuard;
use wfm_trading::paths::{config_dir_for, default_jwt_path};
use wfm_trading::platform::{chown_to_real_user, restrict_dir_perms};
use zeroize::Zeroize;

use crate::contracts::command_error::CmdError;
use crate::services::diagnostics::{ComponentState, Fault, Problem, ProblemCode};

static KEYRING: Fault = Fault::new();
static SIGN_IN: Fault = Fault::new();

pub fn sign_in_state() -> ComponentState {
    SIGN_IN.state().or_worse(KEYRING.state())
}

/// The session slot: the signed-in session plus the generation of the slot
/// it belongs to. `generation` advances on every logout, so an installer that
/// began before the logout can recognise its own result as stale. It lives inside
/// the same mutex as the session on purpose - a separate atomic could be read
/// outside the lock, which is exactly the check/publication split this prevents.
#[derive(Default)]
struct SessionState {
    generation: u64,
    signed_in: Option<SignedIn>,
}

/// One sign-in: its credentials and what the app has read of the account
/// since. Both go with the slot, so a sign-out or another sign-in ends the
/// reads with the credentials.
#[derive(Clone)]
pub(crate) struct SignedIn {
    pub(crate) unlocked: Arc<Unlocked>,
    pub(crate) reads: Arc<crate::services::trading::AccountReads>,
}

impl SignedIn {
    fn new(unlocked: Unlocked) -> Self {
        Self {
            unlocked: Arc::new(unlocked),
            reads: Arc::default(),
        }
    }
}

/// Test-only stand-in for the catalog warm. The fixture performs the slow work
/// itself and returns the prepared session, so a test can place a logout between
/// authentication and the publication the real installer still performs.
#[cfg(test)]
type WarmHook = fn(&WfmSession, String, String) -> Result<Unlocked, CmdError>;

/// Which persisted trace a device-key change would leave: the key saved (in the
/// keyring, else the key file), or every saved copy removed.
#[derive(Clone, Copy)]
enum KeyringIntent<'a> {
    Remember(&'a [u8; 32]),
    Forget,
}

/// The saved keys that might open the sign-in file, and why a store gave none.
struct KeyRead {
    keys: Vec<[u8; 32]>,
    unavailable: Option<String>,
    /// The password store failed, not only the key file: the player's fix
    /// differs (start the store, or sign in again to replace the file).
    store_failed: bool,
}

/// One device-key decision, recorded instead of performed so a test can observe
/// the ordering rule without a Secret Service daemon.
#[cfg(test)]
type KeyringHook = fn(KeyringIntent<'_>, bool);

/// Stands in for reading the saved keys, so a test can change what they hold
/// between two reads.
#[cfg(test)]
type KeyReadHook = fn() -> Option<[u8; 32]>;

/// Runs inside login's credential section, just before the login file is
/// written, so a test can start a logout at exactly that boundary.
#[cfg(test)]
type PersistHook = fn(&WfmSession);

/// The desktop WFM credential session. One instance is managed by Tauri; every
/// listing command borrows it via `State`.
pub struct WfmSession {
    /// Encrypted-JWT path. `TENNOWORTH_JWT_PATH` overrides it (a test/probe seam
    /// so a hermetic run controls whether a login file "exists"), and a dev
    /// build carries its own (scripts/dev-desktop.ts).
    jwt_path: PathBuf,
    /// Pending-plan path. `TENNOWORTH_PENDING_PATH` overrides it so a probe
    /// doesn't touch the real `~/.config/wfminv/pending_plan.json`.
    pending_path: PathBuf,
    /// The unlocked credentials, or `None` when locked/unavailable, with the
    /// generation of the slot. The plaintext JWT lives ONLY inside this
    /// `Arc<Unlocked>` for the session's lifetime.
    inner: Mutex<SessionState>,
    /// Held across login's generation check and its write of the login file,
    /// and across logout's removal of that file and its generation advance.
    /// Either section then wholly precedes the other: a login writes before the
    /// logout removes, or sees the logout's generation and writes nothing.
    /// Without it a logout landing between the check and the write had its
    /// removal undone. Taken before `inner`, never while holding it.
    credential_file: Mutex<()>,
    /// Serializes plan execution: a second concurrent `execute_plan` /
    /// `resume_pending_plan` gets `busy` instead of racing on the pending file.
    plan_running: AtomicBool,
    plan_requests: Arc<Mutex<PlanRequests>>,
    /// The key file, used when no keyring answers. Beside the sign-in file, so
    /// a relocated sign-in (the probe/test seam) relocates its key too.
    key_path: PathBuf,
    /// The OS keyring is used only for the REAL sign-in file: any override
    /// (the probe/test seam, or a dev build's own path) keeps the key in
    /// the key file, so hermetic runs can never pollute - or unlock via - the
    /// user's actual keyring entry.
    use_keyring: bool,
    /// Replaces the network warm in tests only. A release build has no such
    /// field, so no shipping path can bypass authentication.
    #[cfg(test)]
    warm_hook: Option<WarmHook>,
    /// Reports each keyring intent to a test instead of performing it. The
    /// decision itself is real code; only the OS call is replaced.
    #[cfg(test)]
    keyring_hook: Option<KeyringHook>,
    #[cfg(test)]
    key_read_hook: Option<KeyReadHook>,
    #[cfg(test)]
    persist_hook: Option<PersistHook>,
}

#[derive(Default)]
struct PlanRequests {
    pending: std::collections::HashMap<String, (Arc<AtomicBool>, bool)>,
    completed: std::collections::VecDeque<String>,
}

pub struct PlanRequestScope {
    requests: Arc<Mutex<PlanRequests>>,
    id: String,
    cancelled: Arc<AtomicBool>,
}
impl PlanRequestScope {
    pub fn context(&self) -> wfm_client::governor::Context {
        wfm_client::governor::Context {
            cancelled: Some(self.cancelled.clone()),
            ..Default::default()
        }
    }
}
impl Drop for PlanRequestScope {
    fn drop(&mut self) {
        let mut requests = guard(&self.requests);
        requests.pending.remove(&self.id);
        if requests.completed.len() >= wfm_client::governor::MAX_QUEUE {
            requests.completed.pop_front();
        }
        requests.completed.push_back(self.id.clone());
    }
}

impl WfmSession {
    pub fn new() -> Self {
        // scripts/dev-desktop.ts bakes the dev identity's own path into a dev
        // build, so launching that binary directly never signs in as, or
        // resumes the pending plan of, the installed app.
        let overridden = std::env::var_os("TENNOWORTH_JWT_PATH")
            .or_else(|| option_env!("TENNOWORTH_DEV_JWT_PATH").map(Into::into));
        let use_keyring = overridden.is_none();
        let jwt_path = overridden
            .map(PathBuf::from)
            .unwrap_or_else(default_jwt_path);
        // Relocating credentials also relocates recovery state unless the
        // probe explicitly overrides the pending-plan path.
        let key_dir = config_dir_for(&jwt_path);
        let pending_path = std::env::var_os("TENNOWORTH_PENDING_PATH")
            .map(PathBuf::from)
            .unwrap_or_else(|| key_dir.join("pending_plan.json"));
        Self {
            key_path: jwt_path.with_extension("key"),
            jwt_path,
            pending_path,
            inner: Mutex::new(SessionState::default()),
            credential_file: Mutex::new(()),
            plan_running: AtomicBool::new(false),
            plan_requests: Arc::new(Mutex::new(PlanRequests::default())),
            use_keyring,
            #[cfg(test)]
            warm_hook: None,
            #[cfg(test)]
            keyring_hook: None,
            #[cfg(test)]
            key_read_hook: None,
            #[cfg(test)]
            persist_hook: None,
        }
    }

    /// A session rooted at explicit paths, with the OS keyring off.
    ///
    /// [`Self::new`] reads `TENNOWORTH_JWT_PATH` and friends from the
    /// environment, so two tests constructing a session concurrently could
    /// observe each other's overrides. Production keeps using `new`.
    #[cfg(test)]
    pub(crate) fn for_test(jwt_path: PathBuf) -> Self {
        let key_dir = config_dir_for(&jwt_path);
        Self {
            key_path: jwt_path.with_extension("key"),
            jwt_path,
            pending_path: key_dir.join("pending_plan.json"),
            inner: Mutex::new(SessionState::default()),
            credential_file: Mutex::new(()),
            plan_running: AtomicBool::new(false),
            plan_requests: Arc::new(Mutex::new(PlanRequests::default())),
            use_keyring: false,
            warm_hook: None,
            keyring_hook: None,
            key_read_hook: None,
            persist_hook: None,
        }
    }

    pub fn pending_path(&self) -> &Path {
        &self.pending_path
    }

    pub fn is_unlocked(&self) -> bool {
        guard(&self.inner).signed_in.is_some()
    }

    /// The generation any installer must capture before it starts reading
    /// credentials or authenticating, and present again to publish.
    pub(crate) fn session_generation(&self) -> u64 {
        guard(&self.inner).generation
    }

    /// Publish a prepared session, unless a logout superseded the work that
    /// produced it. Checking and publishing inside one critical section is what
    /// makes "logout wins" hold: a logout either ran first (this sees a newer
    /// generation and discards) or runs after (and takes the session away again).
    fn install_unlocked(&self, generation: u64, mut unlocked: Unlocked) -> Result<(), CmdError> {
        let mut state = guard(&self.inner);
        if state.generation != generation {
            drop(state);
            unlocked.jwt.zeroize();
            return Err(CmdError::of(
                "session_changed",
                "The session changed while signing in. Sign in again.",
            ));
        }
        state.signed_in = Some(SignedIn::new(unlocked));
        Ok(())
    }

    /// `(logged_in, unlocked)` for the desktop UI's login affordance:
    /// `logged_in` = a login file exists on disk; `unlocked` = this session
    /// holds the decrypted JWT.
    pub fn auth_status(&self) -> (bool, bool) {
        (self.jwt_path.exists(), self.is_unlocked())
    }

    /// Apply a device-key change that belongs to the session `generation`,
    /// unless a logout has superseded it. Returns whether the key is now saved
    /// (for `Remember`) or the change was made (for `Forget`).
    ///
    /// The saved key is the persisted half of a session. Sign-in and the
    /// conversion of a passphrase-era file call this inside the credential
    /// section, so a logout either removed everything first (and this sees its
    /// generation) or runs after and removes what this saved. A logout advances
    /// the generation, so a mismatched generation means the decision is void.
    fn apply_device_key(&self, generation: u64, intent: KeyringIntent) -> bool {
        // The hook stands in for the OS calls below, not for this decision: it
        // receives the intent even when the decision refuses it, so a test
        // observes what would have been attempted.
        #[cfg(test)]
        let hook = self.keyring_hook;
        if self.session_generation() != generation {
            #[cfg(test)]
            if let Some(hook) = hook {
                hook(intent, false);
            }
            return false;
        }
        #[cfg(test)]
        if let Some(hook) = hook {
            hook(intent, true);
            return true;
        }
        use crate::persistence::keyring_store as store;
        match intent {
            KeyringIntent::Remember(key) => {
                if self.use_keyring {
                    match store::store_key(key) {
                        Ok(()) => {
                            store::remove_key_file(&self.key_path);
                            return true;
                        }
                        Err(e) => tracing::info!(
                            "keyring unavailable, keeping the sign-in key in a file: {e}"
                        ),
                    }
                }
                match store::write_key_file(&self.key_path, key) {
                    Ok(()) => {
                        // An older keyring entry would be tried first and fail;
                        // it is harmless, but it is also no longer anyone's key.
                        if self.use_keyring {
                            store::forget_key();
                        }
                        true
                    }
                    Err(e) => {
                        tracing::warn!("saving the sign-in key failed: {e}");
                        false
                    }
                }
            }
            KeyringIntent::Forget => {
                if self.use_keyring {
                    store::forget_key();
                }
                store::remove_key_file(&self.key_path);
                true
            }
        }
    }

    /// Every saved key that might open the sign-in file, keyring first, and
    /// whether a store failed to answer. A store that did not answer is not
    /// "no key": the caller must not discard a sign-in over a locked wallet.
    fn load_keys(&self) -> KeyRead {
        #[cfg(test)]
        if let Some(hook) = self.key_read_hook {
            return KeyRead {
                keys: hook().into_iter().collect(),
                unavailable: None,
                store_failed: false,
            };
        }
        use crate::persistence::keyring_store as store;
        let mut read = KeyRead {
            keys: Vec::new(),
            unavailable: None,
            store_failed: false,
        };
        if self.use_keyring {
            match store::load_key() {
                Ok(key) => read.keys.extend(key),
                Err(e) => {
                    read.unavailable = Some(e);
                    read.store_failed = true;
                }
            }
        }
        match store::read_key_file(&self.key_path) {
            Ok(key) => read.keys.extend(key),
            // A store that also failed keeps its own detail: that is the
            // one the player is told about.
            Err(e) => {
                read.unavailable.get_or_insert(e);
            }
        }
        read
    }

    /// Log out, scrub the in-memory JWT, and remove the encrypted login saved on
    /// this device. Best-effort scrub: if a listing call is in flight it holds a
    /// clone of the Arc, so we can't be the sole owner; dropping still frees the
    /// plaintext, just without an explicit overwrite first. Also forgets the
    /// remembered device key - an explicit logout that silently re-unlocked
    /// itself wouldn't be one.
    ///
    /// A saved listing batch refuses the logout instead of being deleted with
    /// it: the journal may be the only record of listings whose outcome on the
    /// market is unknown, so it is resumed or explicitly discarded first. The
    /// check runs under the plan guard, so no batch can be journaled between
    /// it and the logout.
    pub fn logout(&self) -> Result<(), CmdError> {
        let _logout_guard = self.begin_plan().ok_or_else(|| {
            CmdError::of(
                "busy",
                "Wait for the active listing batch to finish before signing out.",
            )
        })?;
        match journal_state(&self.pending_path) {
            JournalState::Absent => {}
            JournalState::Unfinished | JournalState::Finished => {
                return Err(CmdError::of(
                    "pending_plan",
                    "A listing batch is still saved on this device. Resume or discard it before signing out.",
                ))
            }
            JournalState::Unreadable(detail) => {
                return Err(CmdError::of(
                    "pending_plan",
                    format!("A saved listing batch could not be read. Discard it before signing out. {detail}"),
                ))
            }
        }
        let credential = guard(&self.credential_file);
        if let Err(error) = fs::remove_file(&self.jwt_path) {
            if error.kind() != std::io::ErrorKind::NotFound {
                return Err(CmdError::internal(format!(
                    "could not remove the saved warframe.market login at {}: {error}",
                    self.jwt_path.display()
                )));
            }
        }
        wfm_client::transport::invalidate_reads();
        // Advance the generation and take the session inside one critical
        // section, so an unlock still authenticating cannot publish into the slot
        // it started from. Advanced even when the slot is already empty: that is
        // exactly the startup case where a silent unlock is in flight.
        let (taken, generation) = {
            let mut state = guard(&self.inner);
            state.generation = state.generation.checked_add(1).ok_or_else(|| {
                CmdError::internal("Session generation exhausted; restart the application.")
            })?;
            (state.signed_in.take(), state.generation)
        };
        drop(credential);
        if let Some(SignedIn { unlocked: arc, .. }) = taken {
            if let Ok(mut unlocked) = Arc::try_unwrap(arc) {
                unlocked.jwt.zeroize();
            }
        }
        // The generation this logout established, so the forget is keyed to the
        // session state it created rather than the one it replaced.
        self.apply_device_key(generation, KeyringIntent::Forget);
        Ok(())
    }

    /// The unlocked credentials, or a typed error WITHOUT attempting an unlock -
    /// the unlock warms the catalog over the network, which a listing call
    /// site should not start on its own, so the SPA drives `unlock_jwt` first.
    /// `needs_login` vs `needs_unlock` is decided by whether a sign-in file
    /// exists.
    pub fn require_unlocked(&self) -> Result<Arc<Unlocked>, CmdError> {
        self.require_signed_in()
            .map(|signed_in| Arc::clone(&signed_in.unlocked))
    }

    /// [`Self::require_unlocked`] with the reads kept for this sign-in.
    pub(crate) fn require_signed_in(&self) -> Result<SignedIn, CmdError> {
        if let Some(signed_in) = guard(&self.inner).signed_in.as_ref() {
            return Ok(signed_in.clone());
        }
        if self.jwt_path.exists() {
            Err(CmdError::needs_unlock())
        } else {
            Err(CmdError::needs_login())
        }
    }

    pub fn begin_plan(&self) -> Option<PlanGuard<'_>> {
        PlanGuard::acquire(&self.plan_running)
    }

    fn request_token(&self, id: &str, claim: bool) -> Result<Option<Arc<AtomicBool>>, CmdError> {
        if id.is_empty()
            || id.len() > 64
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        {
            return Err(CmdError::of("wfm", "Invalid listing request identity."));
        }
        let mut requests = guard(&self.plan_requests);
        if requests.completed.iter().any(|completed| completed == id) {
            return Ok(None);
        }
        if requests.pending.len() >= wfm_client::governor::MAX_QUEUE
            && !requests.pending.contains_key(id)
        {
            return Err(CmdError::of(
                "busy",
                "Too many listing requests are waiting.",
            ));
        }
        let entry = requests
            .pending
            .entry(id.into())
            .or_insert_with(|| (Arc::new(AtomicBool::new(false)), false));
        if claim {
            if entry.1 {
                return Err(CmdError::of(
                    "busy",
                    "This listing request is already running.",
                ));
            }
            entry.1 = true;
        }
        Ok(Some(entry.0.clone()))
    }
    pub fn claim_plan_request(&self, id: String) -> Result<PlanRequestScope, CmdError> {
        let cancelled = self
            .request_token(&id, true)?
            .ok_or_else(|| CmdError::of("busy", "This listing request already finished."))?;
        Ok(PlanRequestScope {
            requests: self.plan_requests.clone(),
            id,
            cancelled,
        })
    }
    pub fn cancel_plan(&self, id: &str) -> Result<(), CmdError> {
        if let Some(token) = self.request_token(id, false)? {
            token.store(true, std::sync::atomic::Ordering::Release);
            wfm_client::governor::process().notify_cancelled();
        }
        Ok(())
    }

    /// Read + parse the on-disk envelope (missing file → `needs_login`).
    fn read_blob(&self) -> Result<EncryptedJwt, CmdError> {
        let bytes = match fs::read(&self.jwt_path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err(CmdError::needs_login())
            }
            Err(e) => {
                return Err(CmdError::internal(format!(
                    "reading login file {}: {e}",
                    self.jwt_path.display()
                )))
            }
        };
        serde_json::from_slice(&bytes)
            .map_err(|e| CmdError::internal(format!("login file is unreadable: {e}")))
    }

    /// Open the sign-in file with a saved key, inside the credential section so
    /// a concurrent sign-in or logout cannot change the file or its key between
    /// the read and a decision about them. Returns `(jwt, platform)`.
    ///
    /// No saved key opens it - none left, or only one from an earlier sign-in -
    /// means the file can never be opened again, so it is removed with its keys
    /// and the caller hears `needs_login`. A key store that did not answer is
    /// different: the file and keys stay, and the caller hears
    /// `keyring_unavailable` (or `key_file_unreadable` when only the key file
    /// failed), which a retry can clear.
    fn open_saved_login(&self, generation: u64) -> Result<(String, String), CmdError> {
        let _credential = guard(&self.credential_file);
        if self.session_generation() != generation {
            return Err(CmdError::of(
                "session_changed",
                "The session changed while signing in. Sign in again.",
            ));
        }
        let blob = self.read_blob()?;
        let read = self.load_keys();
        let opened = read
            .keys
            .iter()
            .find_map(|key| decrypt_jwt_with_key(&blob, key).ok());
        let Some(jwt) = opened else {
            // A store that did not answer may hold the key that opens the file.
            if let Some(detail) = read.unavailable {
                KEYRING.failed(Problem::new(ProblemCode::KeyringUnavailable));
                return Err(if read.store_failed {
                    CmdError::keyring_unavailable(&detail)
                } else {
                    CmdError::key_file_unreadable(&detail)
                });
            }
            self.discard_unopenable_login(generation)?;
            return Err(CmdError::needs_login());
        };
        KEYRING.worked();
        if blob.format == JWT_FORMAT_V1 {
            self.convert_passphrase_era_login(generation, &jwt, &blob.platform);
        }
        Ok((jwt, blob.platform))
    }

    /// A sign-in file no saved key opens. Called inside the credential section.
    fn discard_unopenable_login(&self, generation: u64) -> Result<(), CmdError> {
        if let Err(error) = fs::remove_file(&self.jwt_path) {
            if error.kind() != std::io::ErrorKind::NotFound {
                return Err(CmdError::internal(format!(
                    "could not remove the saved warframe.market login at {}: {error}",
                    self.jwt_path.display()
                )));
            }
        }
        self.apply_device_key(generation, KeyringIntent::Forget);
        Ok(())
    }

    /// Rewrite a passphrase-era file under a fresh key. Its old key is the
    /// derived one "remember on this device" kept; once the new file is written
    /// the old key opens nothing. Best-effort: on failure the old file and key
    /// stay, and still open the next time. Called inside the credential section.
    fn convert_passphrase_era_login(&self, generation: u64, jwt: &str, platform: &str) {
        let converted = new_jwt_key().and_then(|key| Ok((key, encrypt_jwt(jwt, &key, platform)?)));
        let (key, encrypted) = match converted {
            Ok(pair) => pair,
            Err(e) => {
                tracing::warn!("converting the saved sign-in failed: {e}");
                return;
            }
        };
        let old = self.load_keys().keys;
        if !self.apply_device_key(generation, KeyringIntent::Remember(&key)) {
            return;
        }
        if let Err(e) = self.persist(&encrypted) {
            tracing::warn!("converting the saved sign-in failed: {}", e.message);
            // The old file is still on disk; put back the key that opens it.
            if let Some(old) = old.first() {
                self.apply_device_key(generation, KeyringIntent::Remember(old));
            }
        }
    }

    /// The pre-publication work every installer shares: warm the WFM catalog with
    /// the JWT it already holds. Split out so a test can interleave a logout
    /// between authentication and publication without touching the network.
    fn warm_session(&self, jwt: String, platform: String) -> Result<Unlocked, CmdError> {
        #[cfg(test)]
        if let Some(hook) = self.warm_hook {
            return hook(self, jwt, platform);
        }
        warm(jwt, platform)
    }

    /// Open the saved sign-in with the device's key and warm the WFM catalog,
    /// populating the session. Network: `/v2/items` + `/v2/me`. Missing or
    /// unopenable file → `needs_login`; key store not answering →
    /// `keyring_unavailable`; unreadable key file → `key_file_unreadable`;
    /// catalog/me failure → `wfm` (retryable).
    pub fn unlock(&self) -> Result<(), CmdError> {
        if self.is_unlocked() {
            return Ok(());
        }
        let generation = self.session_generation();
        let (jwt, platform) = self.open_saved_login(generation)?;
        let unlocked = self.warm_session(jwt, platform)?;
        wfm_client::transport::invalidate_reads();
        self.install_unlocked(generation, unlocked)
    }

    pub fn validate_login(platform: &str) -> Result<(), CmdError> {
        validate_platform(platform).map_err(CmdError::internal)
    }

    /// Persist the JWT from a completed warframe.market sign-in under a fresh
    /// key and populate the session with it. The key is saved before the file
    /// is written, both inside the credential section: a file whose key could
    /// not be saved would be a sign-in that silently ends at the next launch.
    pub fn login(&self, generation: u64, jwt: String, platform: &str) -> Result<(), CmdError> {
        Self::validate_login(platform)?;
        let key = new_jwt_key().map_err(CmdError::internal)?;
        let encrypted = encrypt_jwt(&jwt, &key, platform).map_err(CmdError::internal)?;
        // A logout that completed while this login was authenticating removed the
        // saved credential; recreating it here would hand the next launch a login
        // the user just discarded. The credential section makes the check and the
        // write one step against logout's removal.
        {
            let _credential = guard(&self.credential_file);
            if self.session_generation() != generation {
                return Err(CmdError::of(
                    "session_changed",
                    "The session changed while signing in. Sign in again.",
                ));
            }
            #[cfg(test)]
            if let Some(hook) = self.persist_hook {
                hook(self);
            }
            if !self.apply_device_key(generation, KeyringIntent::Remember(&key)) {
                return Err(CmdError::of(
                    "key_unsaved",
                    "TennoWorth could not save this sign-in on this device: neither the system keyring nor its settings folder accepted the key.",
                ));
            }
            self.persist(&encrypted)?;
        }

        // Warm the session with the in-hand JWT (no redundant decrypt). If the
        // catalog warm fails the sign-in is already saved, so a later listing
        // action unlocks with the saved key - surface the network error either way.
        let unlocked = self.warm_session(jwt, platform.to_string())?;
        wfm_client::transport::invalidate_reads();
        self.install_unlocked(generation, unlocked)
    }

    fn persist(&self, encrypted: &EncryptedJwt) -> Result<(), CmdError> {
        if let Some(parent) = self.jwt_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| CmdError::internal(format!("creating config dir: {e}")))?;
            restrict_dir_perms(parent);
            chown_to_real_user(parent);
        }
        let serialized = serde_json::to_vec_pretty(encrypted).map_err(CmdError::internal)?;
        // Replaced in one step: a write cut short must not cost the sign-in.
        atomic_file::write(&self.jwt_path, &serialized, atomic_file::Access::Private)
            .map_err(CmdError::internal)?;
        chown_to_real_user(&self.jwt_path);
        Ok(())
    }

    /// Seed an unlocked session with an already-built bundle, skipping the WFM
    /// network warm. Lets a hermetic run flip `is_unlocked` and exercise the
    /// listing command path without a live warframe.market. Reachable in a
    /// release build only through the `debug_seed_unlocked` command, which is
    /// itself runtime-gated behind `TENNOWORTH_PROBE=1`.
    pub fn debug_set_unlocked(&self, unlocked: Unlocked) {
        wfm_client::transport::invalidate_reads();
        // Seeds a fixture through the same slot a real install uses; a logout
        // still takes it away again, so the probe cannot pin a session past one.
        guard(&self.inner).signed_in = Some(SignedIn::new(unlocked));
    }

    /// Probe-only companion to `debug_set_unlocked`: write a real encrypted
    /// envelope and save its key (the same `encrypt_jwt`, key and `persist`
    /// production code) at the session's paths, so a hermetic run can exercise
    /// the needs_unlock branch against a genuine AES-GCM blob, no WFM login.
    pub fn debug_write_login(&self) -> Result<(), CmdError> {
        let key = new_jwt_key().map_err(CmdError::internal)?;
        let encrypted = encrypt_jwt("probe.jwt.value", &key, "pc").map_err(CmdError::internal)?;
        if !self.apply_device_key(self.session_generation(), KeyringIntent::Remember(&key)) {
            return Err(CmdError::internal("could not save the probe sign-in key"));
        }
        self.persist(&encrypted)
    }
}

impl Default for WfmSession {
    fn default() -> Self {
        Self::new()
    }
}

/// Build the `Unlocked` bundle (catalog + username) for an already-decrypted
/// JWT. Shared by `unlock` (decrypt path) and `login` (fresh-JWT path). This is
/// the only network in the session module - everything above is offline.
///
/// The warm itself lives in wfm-trading; this wrapper exists for the error
/// mapping, which is the only thing that ever differed from serve's copy.
/// wfm-trading returns anyhow so it owes nothing to either shell, and the network
/// failures a user sees here are WFM's.
fn warm(jwt: String, platform: String) -> Result<Unlocked, CmdError> {
    match warm_unlocked(jwt, platform) {
        Ok(unlocked) => {
            SIGN_IN.worked();
            Ok(unlocked)
        }
        Err(e) => {
            if e.is::<wfm_trading::auth::SignInRejected>() {
                SIGN_IN.failed(Problem::new(ProblemCode::AuthRejected));
            }
            Err(CmdError::wfm(e))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicU32, Ordering};

    // Unique temp paths per test so a parallel test run never collides on the
    // shared jwt/pending files.
    fn tmp_path(tag: &str) -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let mut p = std::env::temp_dir();
        p.push(format!(
            "wfmsession-{}-{}-{}.enc",
            std::process::id(),
            tag,
            N.fetch_add(1, Ordering::SeqCst)
        ));
        p
    }

    fn session_with(jwt_path: PathBuf) -> WfmSession {
        let pending = jwt_path.with_extension("pending.json");
        WfmSession {
            key_path: jwt_path.with_extension("key"),
            jwt_path,
            pending_path: pending,
            inner: Mutex::new(SessionState::default()),
            credential_file: Mutex::new(()),
            plan_running: AtomicBool::new(false),
            plan_requests: Arc::new(Mutex::new(PlanRequests::default())),
            // Tests must never read or write the developer's real OS keyring;
            // the key goes to the key file beside the test's sign-in file.
            use_keyring: false,
            warm_hook: None,
            keyring_hook: None,
            key_read_hook: None,
            persist_hook: None,
        }
    }

    fn dummy_unlocked() -> Unlocked {
        Unlocked {
            jwt: "jwt.header.body.sig".into(),
            username: "tester".into(),
            ingame_name: None,
            platform: "pc".into(),
            catalog: Arc::new(BTreeMap::new()),
            id_to_item: Arc::new(BTreeMap::new()),
        }
    }

    // The keyring is the persisted half of a session. These drive the real
    // install path and record the intent instead of calling the OS, so the
    // ordering rule is observable on a build host with no Secret Service.

    static KEYRING_LOG: Mutex<Vec<(bool, bool)>> = Mutex::new(Vec::new());

    /// Serialises the tests that share `KEYRING_LOG`; each takes it for its whole
    /// body so another test cannot append between a reset and its assertion.
    static KEYRING_TESTS: Mutex<()> = Mutex::new(());

    /// Applies the decision in place of the OS call. `permitted` is computed by
    /// `apply_keyring` from the generation it was given, so a test can drive an
    /// interleaving and then ask what that decision would have done.
    fn record_keyring(intent: KeyringIntent<'_>, permitted: bool) {
        KEYRING_LOG
            .lock()
            .expect("keyring log")
            .push((matches!(intent, KeyringIntent::Remember(_)), permitted));
    }

    fn reset_keyring_log() {
        KEYRING_LOG.lock().expect("keyring log").clear();
    }

    fn keyring_log() -> Vec<(bool, bool)> {
        KEYRING_LOG.lock().expect("keyring log").clone()
    }

    /// A session with a real encrypted login on disk under `KEY`, and its
    /// key decisions recorded instead of performed.
    fn keyring_session(tag: &str) -> WfmSession {
        let path = tmp_path(tag);
        write_login(&path, &KEY, "jwt.header.body.sig");
        let mut s = session_with(path);
        s.keyring_hook = Some(record_keyring);
        s
    }

    const KEY: [u8; 32] = [7; 32];

    fn write_login(path: &Path, key: &[u8; 32], jwt: &str) {
        fs::write(
            path,
            serde_json::to_vec(&encrypt_jwt(jwt, key, "pc").expect("encrypt")).expect("serialize"),
        )
        .expect("write login file");
    }

    /// A passphrase-era file: the same envelope under the v1 tag, with the
    /// `kdf` block those files carry.
    fn write_v1_login(path: &Path, key: &[u8; 32], jwt: &str) {
        let mut v1 = serde_json::to_value(encrypt_jwt(jwt, key, "pc").expect("encrypt")).unwrap();
        v1["format"] = JWT_FORMAT_V1.into();
        v1["kdf"] = serde_json::json!({
            "name": "PBKDF2", "hash": "SHA-256", "iterations": 600000, "salt": "c2FsdHNhbHRzYWx0c2FsdA==",
        });
        fs::write(path, serde_json::to_vec(&v1).unwrap()).expect("write v1 login file");
    }

    fn successful_warm(
        _session: &WfmSession,
        jwt: String,
        platform: String,
    ) -> Result<Unlocked, CmdError> {
        let mut prepared = dummy_unlocked();
        prepared.jwt = jwt;
        prepared.platform = platform;
        Ok(prepared)
    }

    fn cleanup(s: &WfmSession) {
        let _ = fs::remove_file(&s.jwt_path);
        let _ = fs::remove_file(&s.key_path);
    }

    /// A logout that lands before a straggling key save must win: the save
    /// belongs to the session the logout discarded.
    #[test]
    fn a_logout_before_a_key_save_stops_the_key_being_restored() {
        let _serial = KEYRING_TESTS.lock().expect("keyring tests");
        reset_keyring_log();
        let s = keyring_session("keyring-logout-at-decision");

        let read_generation = s.session_generation();
        s.logout().expect("logout lands first");
        assert!(!s.apply_device_key(read_generation, KeyringIntent::Remember(&[9_u8; 32])));

        // The logout's own forget is permitted; the straggler's save is not.
        assert_eq!(keyring_log(), vec![(false, true), (true, false)]);
        cleanup(&s);
    }

    /// The positive control: a sign-in with no logout in the way saves its key.
    /// Without this the guard above could pass by refusing every save.
    #[test]
    fn a_sign_in_saves_its_key_before_its_file() {
        let _serial = KEYRING_TESTS.lock().expect("keyring tests");
        reset_keyring_log();
        let mut s = keyring_session("keyring-sign-in");
        fs::remove_file(&s.jwt_path).unwrap();
        s.warm_hook = Some(successful_warm);

        s.login(s.session_generation(), "jwt.new.sig".into(), "pc")
            .expect("sign-in publishes");

        assert_eq!(keyring_log(), vec![(true, true)]);
        assert!(s.jwt_path.exists());
        cleanup(&s);
    }

    /// A forget decided before a logout belongs to the session the logout
    /// discarded, so it is void.
    #[test]
    fn a_forget_decided_before_a_logout_is_void() {
        let _serial = KEYRING_TESTS.lock().expect("keyring tests");
        reset_keyring_log();
        let s = keyring_session("keyring-stale-forget");
        let read_generation = s.session_generation();
        s.logout().expect("logout");

        s.apply_device_key(read_generation, KeyringIntent::Forget);

        assert_eq!(keyring_log().last(), Some(&(false, false)));
        cleanup(&s);
    }

    /// Key reads served to `unlock`, in order.
    static KEY_READS: Mutex<Vec<[u8; 32]>> = Mutex::new(Vec::new());

    fn next_key_read() -> Option<[u8; 32]> {
        let mut reads = KEY_READS.lock().expect("key reads");
        (!reads.is_empty()).then(|| reads.remove(0))
    }

    /// The real key files, no hooks: what a device with no keyring does.
    #[test]
    fn a_sign_in_without_a_keyring_unlocks_from_its_key_file_next_launch() {
        let path = tmp_path("file-key");
        let mut s = session_with(path.clone());
        s.warm_hook = Some(successful_warm);
        s.login(s.session_generation(), "jwt.saved.sig".into(), "ps4")
            .expect("sign-in");
        assert!(
            s.key_path.exists(),
            "no keyring: the key goes to the key file"
        );

        // The next launch: a fresh session over the same files.
        let mut next = session_with(path);
        next.warm_hook = Some(successful_warm);
        assert_eq!(next.auth_status(), (true, false));
        next.unlock().expect("the saved key opens the file");
        let creds = next.require_unlocked().unwrap();
        assert_eq!(creds.jwt, "jwt.saved.sig");
        assert_eq!(creds.platform, "ps4");
        cleanup(&next);
    }

    /// No saved key at all: the file can never open, so it goes, and the user
    /// is sent to sign in instead of being asked for something that cannot work.
    #[test]
    fn an_unlock_with_no_saved_key_discards_the_file_and_needs_login() {
        let path = tmp_path("no-key");
        write_login(&path, &KEY, "jwt.lost.sig");
        let s = session_with(path.clone());

        assert_eq!(s.unlock().unwrap_err().code, "needs_login");
        assert!(!path.exists());
        assert_eq!(s.auth_status(), (false, false));
    }

    /// A saved key from an earlier sign-in opens nothing current; the same.
    #[test]
    fn an_unlock_whose_key_no_longer_opens_the_file_needs_login() {
        let path = tmp_path("stale-key");
        write_login(&path, &KEY, "jwt.current.sig");
        let s = session_with(path.clone());
        crate::persistence::keyring_store::write_key_file(&s.key_path, &[1; 32]).unwrap();

        assert_eq!(s.unlock().unwrap_err().code, "needs_login");
        assert!(!path.exists());
        assert!(!s.key_path.exists(), "the stale key goes with it");
    }

    /// A key store that does not answer may hold the right key: the sign-in
    /// stays, and the error says so, so a retry can still open it.
    #[test]
    fn an_unreadable_key_store_keeps_the_sign_in() {
        let path = tmp_path("unreadable-key");
        write_login(&path, &KEY, "jwt.kept.sig");
        let s = session_with(path.clone());
        fs::create_dir(&s.key_path).unwrap();

        crate::services::diagnostics::take_recorded();
        KEYRING.worked();
        // Only the file failed, so the player hears about the file, not a store.
        assert_eq!(s.unlock().unwrap_err().code, "key_file_unreadable");
        assert_eq!(
            crate::services::diagnostics::take_recorded(),
            [Problem::new(ProblemCode::KeyringUnavailable)]
        );
        assert!(path.exists());
        fs::remove_dir(&s.key_path).unwrap();
        cleanup(&s);
    }

    /// A passphrase-era file whose remembered key is still saved opens, and is
    /// rewritten under a fresh key, so the user stays signed in.
    #[test]
    fn a_passphrase_era_login_opens_with_its_remembered_key_and_is_converted() {
        let path = tmp_path("v1");
        write_v1_login(&path, &KEY, "jwt.old.sig");
        let mut s = session_with(path.clone());
        crate::persistence::keyring_store::write_key_file(&s.key_path, &KEY).unwrap();
        s.warm_hook = Some(successful_warm);

        s.unlock().expect("the remembered key opens the old file");
        assert_eq!(s.require_unlocked().unwrap().jwt, "jwt.old.sig");

        let blob: EncryptedJwt = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(blob.format, wfm_trading::auth::JWT_FORMAT);
        let saved = crate::persistence::keyring_store::read_key_file(&s.key_path)
            .unwrap()
            .expect("the new key is saved");
        assert_ne!(saved, KEY, "a fresh key, not the derived one");
        assert_eq!(decrypt_jwt_with_key(&blob, &saved).unwrap(), "jwt.old.sig");
        cleanup(&s);
    }

    /// A passphrase-era file without a remembered key: its passphrase is the
    /// only way in, and there is no longer anywhere to type it. Sign in again.
    #[test]
    fn a_passphrase_era_login_without_its_key_needs_login() {
        let path = tmp_path("v1-no-key");
        write_v1_login(&path, &KEY, "jwt.old.sig");
        let s = session_with(path.clone());

        assert_eq!(s.unlock().unwrap_err().code, "needs_login");
        assert!(!path.exists());
    }

    /// A sign-in that finishes while an unlock reads the keys replaces the file
    /// and its key. The unlock must never discard the new sign-in: the
    /// credential section makes it read the file and keys together.
    #[test]
    fn an_unlock_never_discards_a_sign_in_that_landed_meanwhile() {
        let _serial = KEYRING_TESTS.lock().expect("keyring tests");
        *KEY_READS.lock().expect("key reads") = vec![[2; 32]];
        let path = tmp_path("unlock-vs-sign-in");
        write_login(&path, &[2; 32], "jwt.newest.sig");
        let mut s = session_with(path.clone());
        s.key_read_hook = Some(next_key_read);
        s.warm_hook = Some(successful_warm);

        s.unlock().expect("the file and key read together match");
        assert!(path.exists());
        cleanup(&s);
    }

    #[test]
    fn require_unlocked_with_no_login_file_is_needs_login() {
        let path = tmp_path("no-login");
        let _ = fs::remove_file(&path);
        let s = session_with(path);
        let err = s.require_unlocked().err().expect("expected a typed error");
        assert_eq!(err.code, "needs_login");
    }

    #[test]
    fn require_unlocked_with_login_file_but_locked_is_needs_unlock() {
        let path = tmp_path("locked");
        // Any file at the path counts as "a login exists" for the classification.
        write_login(&path, &KEY, "j");
        let s = session_with(path.clone());
        let err = s.require_unlocked().err().expect("expected a typed error");
        assert_eq!(err.code, "needs_unlock");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn require_unlocked_returns_creds_when_session_is_unlocked() {
        // Unlocked takes priority over the on-disk check - even with no file.
        let path = tmp_path("unlocked");
        let _ = fs::remove_file(&path);
        let s = session_with(path);
        s.debug_set_unlocked(dummy_unlocked());
        let creds = s.require_unlocked().expect("unlocked session yields creds");
        assert_eq!(creds.username, "tester");
        assert!(s.is_unlocked());
    }

    #[test]
    fn unlock_with_no_login_file_is_needs_login() {
        let path = tmp_path("unlock-missing");
        let _ = fs::remove_file(&path);
        let s = session_with(path);
        assert_eq!(s.unlock().unwrap_err().code, "needs_login");
    }

    #[test]
    fn unlock_with_a_corrupt_file_is_internal() {
        // Garbage is a bug to report, not a missing sign-in.
        let path = tmp_path("unlock-corrupt");
        fs::write(&path, b"{not valid json at all").unwrap();
        let s = session_with(path.clone());
        assert_eq!(s.unlock().unwrap_err().code, "internal");
        let _ = fs::remove_file(&path);
    }

    static LOGOUT_KEYRING_THREAD: Mutex<Option<std::thread::ThreadId>> = Mutex::new(None);

    fn record_logout_keyring_thread(_intent: KeyringIntent<'_>, _permitted: bool) {
        *LOGOUT_KEYRING_THREAD.lock().expect("thread slot") = Some(std::thread::current().id());
    }

    /// The logout command waits on the sign-in file's lock and then on the
    /// keyring, either of which can stall; neither may run on the thread that
    /// invoked the command, which for a sync Tauri command is the window's.
    #[test]
    fn the_logout_command_reaches_the_keyring_off_the_calling_thread() {
        let path = tmp_path("logout-thread");
        fs::write(&path, b"encrypted login placeholder").unwrap();
        let mut s = session_with(path);
        s.keyring_hook = Some(record_logout_keyring_thread);
        let s = Arc::new(s);
        tauri::async_runtime::block_on(crate::commands::auth::logout_off_thread(Arc::clone(&s)))
            .expect("logout");
        let keyring_thread = LOGOUT_KEYRING_THREAD
            .lock()
            .expect("thread slot")
            .expect("the logout forgets the device key");
        assert_ne!(
            keyring_thread,
            std::thread::current().id(),
            "the logout ran its keyring call on the invoking thread"
        );
        assert!(!s.jwt_path.exists());
        cleanup(&s);
    }

    #[test]
    fn logout_clears_the_session_and_saved_login() {
        let path = tmp_path("logout");
        fs::write(&path, b"encrypted login placeholder").unwrap();
        let s = session_with(path.clone());
        crate::persistence::keyring_store::write_key_file(&s.key_path, &KEY).unwrap();
        s.debug_set_unlocked(dummy_unlocked());
        assert!(s.is_unlocked());
        s.logout().unwrap();
        assert!(!s.is_unlocked());
        assert!(!path.exists());
        assert!(!s.key_path.exists(), "logout takes the saved key too");
        assert_eq!(s.auth_status(), (false, false));
        assert_eq!(
            s.require_unlocked()
                .err()
                .expect("expected a typed error")
                .code,
            "needs_login"
        );
    }

    #[test]
    fn logout_reports_when_the_saved_login_cannot_be_removed() {
        let path = tmp_path("logout-remove-error");
        fs::create_dir(&path).unwrap();
        let s = session_with(path.clone());
        s.debug_set_unlocked(dummy_unlocked());

        let error = s.logout().unwrap_err();

        assert_eq!(error.code, "internal");
        assert!(error
            .message
            .contains("could not remove the saved warframe.market login"));
        assert!(s.is_unlocked());
        assert!(path.exists());
        fs::remove_dir(&path).unwrap();
    }

    fn saved_batch(statuses: &[&str]) -> Vec<u8> {
        let items: Vec<_> = statuses
            .iter()
            .map(|status| {
                serde_json::json!({
                    "slug": "fixture_prime_part", "platinum": 10, "quantity": 1,
                    "order_type": "sell", "visible": false, "rank": null, "status": status,
                })
            })
            .collect();
        serde_json::to_vec(&serde_json::json!({
            "plan_id": "plan", "started_at": "2026-01-01T00:00:00Z", "items": items,
        }))
        .unwrap()
    }

    /// Whatever the journal still holds - unsent items, an unknown outcome, a
    /// finished batch whose history was never recorded, or bytes that do not
    /// parse - logout leaves it and the login in place for resume or discard.
    #[test]
    fn logout_refuses_while_a_listing_batch_is_saved() {
        let journals: [(&str, Vec<u8>); 4] = [
            ("pending", saved_batch(&["ok", "pending"])),
            ("uncertain", saved_batch(&["uncertain_mutation"])),
            ("finished", saved_batch(&["ok", "error"])),
            ("unreadable", b"{ not a batch".to_vec()),
        ];
        for (tag, journal) in journals {
            let path = tmp_path(&format!("logout-saved-{tag}"));
            let pending = path.with_extension("pending.json");
            fs::write(&path, b"encrypted login placeholder").unwrap();
            fs::write(&pending, &journal).unwrap();
            let s = session_with(path.clone());
            s.debug_set_unlocked(dummy_unlocked());

            let error = s.logout().unwrap_err();

            assert_eq!(error.code, "pending_plan", "{tag}");
            assert!(error.message.contains("before signing out"), "{tag}");
            assert!(s.is_unlocked(), "{tag}");
            assert!(path.exists(), "{tag}");
            assert_eq!(fs::read(&pending).unwrap(), journal, "{tag}");
            fs::remove_file(&pending).unwrap();
            s.logout().unwrap();
            assert!(!path.exists(), "{tag}");
        }
    }

    #[test]
    fn logout_refuses_to_interrupt_an_active_listing_batch() {
        let path = tmp_path("logout-busy");
        fs::write(&path, b"encrypted login placeholder").unwrap();
        let s = session_with(path.clone());
        s.debug_set_unlocked(dummy_unlocked());
        let _plan = s.begin_plan().expect("listing batch should start");

        let error = s.logout().unwrap_err();

        assert_eq!(error.code, "busy");
        assert!(s.is_unlocked());
        assert!(path.exists());
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn login_rejects_unknown_platform_before_any_network() {
        assert!(WfmSession::validate_login("playstation").is_err());
        let path = tmp_path("login-plat");
        let s = session_with(path.clone());
        let generation = s.session_generation();
        let err = s
            .login(generation, "header.payload.sig".into(), "playstation")
            .unwrap_err();
        assert_eq!(err.code, "internal");
        assert!(!path.exists());
        assert!(!s.key_path.exists());
    }

    #[test]
    fn early_cancellation_is_retained_and_does_not_poison_explicit_resume() {
        let session = session_with(tmp_path("cancel"));
        session.cancel_plan("first").unwrap();
        let first = session.claim_plan_request("first".into()).unwrap();
        let running = session.begin_plan().unwrap();
        assert!(matches!(
            wfm_client::governor::process()
                .check(wfm_client::governor::Kind::Mutation, &first.context()),
            Err(wfm_client::governor::AccessError::Cancelled)
        ));
        assert!(session.claim_plan_request("first".into()).is_err());
        drop(running);
        drop(first);
        session.cancel_plan("first").unwrap();
        assert!(guard(&session.plan_requests).pending.is_empty());
        let resumed = session.claim_plan_request("resume".into()).unwrap();
        let _running = session.begin_plan().unwrap();
        assert!(wfm_client::governor::process()
            .check(wfm_client::governor::Kind::Mutation, &resumed.context())
            .is_ok());
    }

    #[test]
    fn begin_plan_serializes_and_guard_releases_on_drop() {
        let s = session_with(tmp_path("busy"));
        let guard = s.begin_plan().expect("first plan starts");
        // A concurrent plan while one is running → busy (caller maps to the
        // `busy` code).
        assert!(s.begin_plan().is_none());
        drop(guard);
        // Guard drop (incl. early return / panic paths) releases the flag.
        assert!(s.begin_plan().is_some());
    }

    #[test]
    fn debug_write_login_roundtrips_through_the_real_unlock() {
        let path = tmp_path("probe-login");
        let _ = fs::remove_file(&path);
        let mut s = session_with(path.clone());
        s.debug_write_login().unwrap();
        assert_eq!(s.auth_status(), (true, false));
        s.warm_hook = Some(successful_warm);
        s.unlock().unwrap();
        let creds = s.require_unlocked().unwrap();
        assert_eq!(creds.jwt, "probe.jwt.value");
        assert_eq!(creds.platform, "pc");
        cleanup(&s);
    }

    #[test]
    fn unlock_reports_success_when_already_unlocked() {
        let s = session_with(tmp_path("unlock-already"));
        s.debug_set_unlocked(dummy_unlocked());
        assert!(s.unlock().is_ok());
    }

    #[test]
    fn auth_status_reflects_file_and_unlock_state() {
        let path = tmp_path("auth-status");
        let _ = fs::remove_file(&path);
        let s = session_with(path.clone());
        assert_eq!(s.auth_status(), (false, false));
        write_login(&path, &KEY, "j");
        assert_eq!(s.auth_status(), (true, false));
        s.debug_set_unlocked(dummy_unlocked());
        assert_eq!(s.auth_status(), (true, true));
        let _ = fs::remove_file(&path);
    }

    /// The hook stands in for the network warm and logs out at exactly the point
    /// where an unlock is authenticated but not yet published, so the interleaving
    /// is deterministic rather than a race. A logout that completed during the
    /// unlock must not be undone by the unlock publishing afterwards.
    #[test]
    fn logout_during_unlock_leaves_no_authorized_session() {
        fn logout_during_warm(
            session: &WfmSession,
            jwt: String,
            platform: String,
        ) -> Result<Unlocked, CmdError> {
            let mut prepared = dummy_unlocked();
            prepared.jwt = jwt;
            prepared.platform = platform;
            session.logout().expect("logout succeeds");
            Ok(prepared)
        }

        let path = tmp_path("logout-during-unlock");
        let mut session = session_with(path.clone());
        session.warm_hook = Some(logout_during_warm);
        session.debug_write_login().expect("login is written");

        let _ = session.unlock();

        assert_eq!(
            session.auth_status(),
            (false, false),
            "a logout that completed during the unlock must win"
        );
        assert!(
            session.require_unlocked().is_err(),
            "no usable credentials remain"
        );
        let _ = fs::remove_file(&path);
    }

    /// Positive control: the guard must reject only a superseded session, never
    /// every unlock, or the test above would pass for the wrong reason.
    #[test]
    fn unlock_without_a_logout_publishes_the_session() {
        fn successful_warm(
            _session: &WfmSession,
            jwt: String,
            platform: String,
        ) -> Result<Unlocked, CmdError> {
            let mut prepared = dummy_unlocked();
            prepared.jwt = jwt;
            prepared.platform = platform;
            Ok(prepared)
        }

        let path = tmp_path("unlock-without-logout");
        let mut session = session_with(path.clone());
        session.warm_hook = Some(successful_warm);
        session.debug_write_login().expect("login is written");

        let result = session.unlock();

        assert!(result.is_ok(), "an uninterrupted unlock still succeeds");
        assert_eq!(session.auth_status(), (true, true));
        assert!(session.require_unlocked().is_ok(), "the session is usable");
        let _ = fs::remove_file(&path);
    }

    /// A logout that starts after login's generation check but before its write
    /// must not end with the login file back on disk. The hook starts the logout
    /// on another thread at that boundary and gives it time to finish; without
    /// the credential section it does, and the write then re-creates the file.
    #[test]
    fn logout_at_the_login_write_boundary_leaves_no_saved_login() {
        use std::sync::OnceLock;
        use std::thread::JoinHandle;
        static SESSION: OnceLock<Arc<WfmSession>> = OnceLock::new();
        static LOGOUT: Mutex<Option<JoinHandle<Result<(), CmdError>>>> = Mutex::new(None);
        fn logout_at_write(_: &WfmSession) {
            let session = Arc::clone(SESSION.get().expect("session is registered"));
            *guard(&LOGOUT) = Some(std::thread::spawn(move || session.logout()));
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        fn successful_warm(
            _: &WfmSession,
            jwt: String,
            platform: String,
        ) -> Result<Unlocked, CmdError> {
            let mut prepared = dummy_unlocked();
            prepared.jwt = jwt;
            prepared.platform = platform;
            Ok(prepared)
        }

        let path = tmp_path("logout-at-login-write");
        let mut session = session_with(path.clone());
        session.warm_hook = Some(successful_warm);
        session.persist_hook = Some(logout_at_write);
        let session = SESSION.get_or_init(|| Arc::new(session));
        let generation = session.session_generation();

        let _ = session.login(generation, "header.payload.sig".into(), "pc");
        let logout = guard(&LOGOUT).take().expect("the hook started a logout");
        logout
            .join()
            .expect("logout thread")
            .expect("logout succeeds");

        assert!(
            !path.exists(),
            "the logout's removal must not be undone by the login"
        );
        assert_eq!(session.auth_status(), (false, false));
    }

    fn ignore_keyring(_intent: KeyringIntent<'_>, _permitted: bool) {}

    fn one_listing() -> market_domain::orders::OwnSellBook {
        market_domain::orders::OwnSellBook {
            orders: vec![market_domain::orders::OwnSellOrder {
                id: "order".into(),
                slug: "arcane_energize".into(),
                rank: Some(5),
                subtype: None,
                quantity: 1,
                platinum: 40,
                per_trade: 1,
                visible: true,
                created_at: None,
            }],
            left_out: Vec::new(),
        }
    }

    const ANY_AGE: std::time::Duration = std::time::Duration::from_secs(3600);

    fn kept(s: &WfmSession) -> Option<Arc<market_domain::orders::OwnSellBook>> {
        s.require_signed_in().ok()?.reads.orders(ANY_AGE)
    }

    #[test]
    fn signing_out_and_in_again_ends_the_reads_kept_for_the_session() {
        let path = tmp_path("logout-orders");
        fs::write(&path, b"encrypted login placeholder").unwrap();
        let mut s = session_with(path);
        s.keyring_hook = Some(ignore_keyring);
        s.warm_hook = Some(successful_warm);
        s.debug_set_unlocked(dummy_unlocked());
        let before = s.require_signed_in().expect("signed in");
        before.reads.start_read().keep(one_listing());
        assert_eq!(kept(&s).as_deref(), Some(&one_listing()));

        let s = Arc::new(s);
        tauri::async_runtime::block_on(crate::commands::auth::logout_off_thread(Arc::clone(&s)))
            .expect("logout");
        assert!(kept(&s).is_none());

        s.login(s.session_generation(), "jwt.new.sig".into(), "pc")
            .expect("sign-in publishes");
        assert_eq!(s.require_unlocked().unwrap().username, "tester");
        assert!(kept(&s).is_none(), "the same account, but a new sign-in");

        // A read that started before the sign-out finishes now.
        before.reads.start_read().keep(one_listing());
        assert!(kept(&s).is_none());

        let after = s.require_signed_in().expect("signed in");
        after.reads.start_read().keep(one_listing());
        assert_eq!(kept(&s).as_deref(), Some(&one_listing()));
        cleanup(&s);
    }

    #[test]
    fn signing_in_over_a_session_ends_the_reads_kept_for_it() {
        let mut s = session_with(tmp_path("login-orders"));
        s.keyring_hook = Some(ignore_keyring);
        s.warm_hook = Some(successful_warm);
        s.debug_set_unlocked(Unlocked {
            username: "orders-login-a".into(),
            ..dummy_unlocked()
        });
        let before = s.require_signed_in().expect("signed in");
        before.reads.start_read().keep(one_listing());

        s.login(s.session_generation(), "jwt.new.sig".into(), "pc")
            .expect("sign-in publishes");

        assert!(kept(&s).is_none());
        before.reads.start_read().keep(one_listing());
        assert!(kept(&s).is_none(), "a late read for the replaced session");
        cleanup(&s);
    }
}

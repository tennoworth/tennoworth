//! warframe.market auth + JWT-at-rest.
//!
//! Sign-in happens on warframe.market itself, in a desktop webview the user
//! drives. Since 2026-09 Cloudflare puts every warframe.market page behind an
//! interactive bot challenge, so the old scripted flow - scrape the signin
//! page's CSRF meta tag, then POST `/v1/auth/signin` - fails at its first GET
//! and cannot be repaired from an HTTP client. The API host is not challenged:
//! once the user signs in, the site's `JWT` cookie (cookie-style, which the v2
//! endpoints require) is the credential this module stores. The site also sets
//! an anonymous `JWT` cookie before sign-in; [`jwt_is_signed_in`] tells the
//! two apart.
//!
//! At rest the JWT is AES-256-GCM encrypted under a random per-sign-in key that
//! the caller keeps (the desktop: the OS keyring, else a file only the user can
//! read). There is no passphrase: one guarded a token whose site cookie already
//! sits unencrypted in the user's browser, and it made sign-in unusable on a
//! controller. **The on-disk envelope shape and its default path
//! (`~/.config/wfminv/wfm-jwt.enc`) are a compatibility contract** - do not
//! change field names or format tags without a migration; files already on
//! users' machines must keep decrypting.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use anyhow::{anyhow, bail, Context, Result};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rand::{rngs::SysRng, TryRng};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use wfm_client::governor::Kind;
use wfm_client::transport::GovernedRequest;

use crate::time::chrono_now_iso;

/// The current envelope: the JWT under a random key the device keeps.
pub const JWT_FORMAT: &str = "wfminv-jwt-v2";
/// The passphrase-era envelope: the key was PBKDF2-derived from a passphrase,
/// and the only copy the app can still use is the derived key "remember on
/// this device" put in the keyring. It decrypts with that key exactly as a
/// current file does; the desktop rewrites it as [`JWT_FORMAT`] once opened.
pub const JWT_FORMAT_V1: &str = "wfminv-jwt-v1";
/// AES-GCM's nonce size; a stored IV of any other length is a damaged file.
const JWT_IV_BYTES: usize = 12;

/// The on-disk encrypted-JWT envelope. Field names + shape are a compat
/// contract - see the module docs. A v1 file also carries a `kdf` block,
/// which nothing reads any more; serde skips it.
#[derive(Serialize, Deserialize)]
pub struct EncryptedJwt {
    pub format: String,
    pub created: String,
    pub platform: String,
    pub cipher: CipherParams,
    pub ciphertext: String,
}

#[derive(Serialize, Deserialize)]
pub struct CipherParams {
    pub name: String,
    pub iv: String,
}

/// Reject a mistyped platform up front - an unknown value would otherwise be
/// baked into the encrypted JWT and silently authenticate against the wrong
/// (or a non-existent) WFM market on every later session. Thin wrapper over
/// wfm-client's canonical validator, kept anyhow-flavored for this crate's
/// existing callers.
pub fn validate_platform(platform: &str) -> Result<()> {
    wfm_client::validate_platform(platform).map_err(|e| anyhow!(e))
}

fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    SysRng
        .try_fill_bytes(&mut bytes)
        .map_err(|e| anyhow!("system randomness unavailable: {e}"))?;
    Ok(bytes)
}

/// A fresh AES-256 key for one sign-in. Every sign-in gets its own, so a key
/// left behind by an earlier one cannot open the current file.
pub fn new_jwt_key() -> Result<[u8; 32]> {
    random_bytes()
}

pub fn encrypt_jwt(jwt: &str, key: &[u8; 32], platform: &str) -> Result<EncryptedJwt> {
    let iv: [u8; JWT_IV_BYTES] = random_bytes()?;
    let cipher = Aes256Gcm::new(&Key::<Aes256Gcm>::from(*key));
    let ciphertext = cipher
        .encrypt(&Nonce::from(iv), jwt.as_bytes())
        .map_err(|e| anyhow!("AES-GCM encrypt failed: {e}"))?;
    Ok(EncryptedJwt {
        format: JWT_FORMAT.into(),
        created: chrono_now_iso(),
        platform: platform.into(),
        cipher: CipherParams {
            name: "AES-GCM".into(),
            iv: B64.encode(iv),
        },
        ciphertext: B64.encode(&ciphertext),
    })
}

pub fn decrypt_jwt_with_key(blob: &EncryptedJwt, key_bytes: &[u8; 32]) -> Result<String> {
    if blob.format != JWT_FORMAT && blob.format != JWT_FORMAT_V1 {
        bail!("Unknown JWT blob format: {}", blob.format);
    }
    let iv = B64.decode(&blob.cipher.iv).context("decoding IV")?;
    let ciphertext = B64
        .decode(&blob.ciphertext)
        .context("decoding ciphertext")?;

    let nonce = Nonce::try_from(iv.as_slice()).map_err(|_| {
        anyhow!(
            "The saved WFM sign-in file is damaged (IV length {}).",
            iv.len()
        )
    })?;
    let cipher = Aes256Gcm::new(&Key::<Aes256Gcm>::from(*key_bytes));
    let plaintext = cipher
        .decrypt(&nonce, ciphertext.as_ref())
        .map_err(|_| anyhow!("The saved key does not open this sign-in file."))?;
    String::from_utf8(plaintext).context("JWT plaintext was not valid UTF-8")
}

/// Whether `jwt` belongs to a signed-in account. warframe.market issues an
/// anonymous `JWT` cookie to every visitor, so a cookie's presence proves
/// nothing; `/v2/me` answering 401 is the "not signed in yet" answer. Any other
/// failure is an error, so a caller polling during sign-in can retry it instead
/// of discarding a real credential over a network blip.
pub fn jwt_is_signed_in(jwt: &str, platform: &str) -> Result<bool> {
    let client = crate::http::browser_client(30)?;
    let resp = wfm_client::wfm_authed_headers(
        client.get("https://api.warframe.market/v2/me"),
        platform,
        jwt,
    )
    .send_governed(Kind::Read)
    .context("/v2/me request failed")?;
    signed_in_from_status(resp.status())
}

fn signed_in_from_status(status: reqwest::StatusCode) -> Result<bool> {
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Ok(false);
    }
    if !status.is_success() {
        bail!("/v2/me returned {status}");
    }
    Ok(true)
}

/// Who a sign-in belongs to, from `/v2/me`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WfmMe {
    /// The name the market's own routes take (`data.slug`).
    pub username: String,
    /// The account's in-game name (`data.ingameName`), when the answer has one.
    pub ingame_name: Option<String>,
}

/// Resolve who a decrypted JWT belongs to. Used when warming listing
/// credentials.
pub fn fetch_wfm_me(client: &Client, jwt: &str, platform: &str) -> Result<WfmMe> {
    let resp = wfm_client::wfm_authed_headers(
        client.get("https://api.warframe.market/v2/me"),
        platform,
        jwt,
    )
    .send_governed(Kind::Read)
    .context("/v2/me request failed")?;
    let status = resp.status();
    let body = resp.text().context("reading /v2/me")?;
    username_from_me(status, &body)
}

/// warframe.market answered that the sign-in is not valid. Only a 401 says so:
/// a 403 can come from Cloudflare.
#[derive(Debug)]
pub struct SignInRejected;

impl std::fmt::Display for SignInRejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "/v2/me returned {}", reqwest::StatusCode::UNAUTHORIZED)
    }
}

impl std::error::Error for SignInRejected {}

/// The account in a `/v2/me` answer. The status decides first: an error
/// page (Cloudflare serves HTML) is a failed request, not a JSON parse
/// failure. The body is never echoed into the error - on success it is the
/// user's profile, and errors reach logs.
fn username_from_me(status: reqwest::StatusCode, body: &str) -> Result<WfmMe> {
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(anyhow!(SignInRejected));
    }
    if !status.is_success() {
        bail!("/v2/me returned {status}");
    }
    let body: serde_json::Value = serde_json::from_str(body).context("parsing /v2/me")?;
    let text = |pointer| {
        body.pointer(pointer)
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    let ingame_name = text("/data/ingameName");
    let username = text("/data/slug")
        .or_else(|| ingame_name.clone())
        .ok_or_else(|| anyhow!("/v2/me response has no data.slug or data.ingameName"))?;
    Ok(WfmMe {
        username,
        ingame_name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_401_says_the_sign_in_is_rejected() {
        let error = |code| {
            let status = reqwest::StatusCode::from_u16(code).unwrap();
            username_from_me(status, "").unwrap_err()
        };
        assert!(error(401).is::<SignInRejected>());
        assert_eq!(error(401).to_string(), "/v2/me returned 401 Unauthorized");
        assert!(!error(403).is::<SignInRejected>());
        assert!(!error(500).is::<SignInRejected>());
    }

    const KEY: [u8; 32] = [7; 32];

    /// A sign-in file written by aes-gcm 0.10 under [`KEY`]. Files already on
    /// users' machines must keep opening across crate upgrades.
    const STORED_ENVELOPE: &str = r#"{"format":"wfminv-jwt-v2","created":"2026-11-29T00:00:00Z","platform":"pc","cipher":{"name":"AES-GCM","iv":"CQkJCQkJCQkJCQkJ"},"ciphertext":"T+Dl8NuC7xHBG6dXh46NrL3XDZJAm4WloXbhPP2KzyIN6LGZu+HfjQ=="}"#;

    #[test]
    fn a_stored_sign_in_file_still_decrypts() {
        let blob: EncryptedJwt = serde_json::from_str(STORED_ENVELOPE).unwrap();
        assert_eq!(
            decrypt_jwt_with_key(&blob, &KEY).unwrap(),
            "header.payload.signature"
        );
    }

    /// The account key the desktop stores beside scanned snapshots and trade
    /// allowances; a different digest would orphan every stored row.
    #[test]
    fn the_local_fingerprint_is_stable() {
        assert_eq!(
            crate::identity::local_fingerprint(
                "tennoworth-account-v1",
                b"0123456789abcdef01234567"
            ),
            "7fdf13ff5bf9bce4699a979d1d80cd2bac0ab8ccc4a7c68ff38e8908c8cfbcb7"
        );
    }

    #[test]
    fn a_damaged_envelope_is_refused_instead_of_aborting() {
        for iv in ["", "AAAA", "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"] {
            let mut blob = encrypt_jwt("header.payload.sig", &KEY, "pc").unwrap();
            blob.cipher.iv = iv.into();
            let err = decrypt_jwt_with_key(&blob, &KEY).unwrap_err().to_string();
            assert!(err.contains("damaged"), "{iv:?}: {err}");
        }
    }

    #[test]
    fn a_me_error_page_reports_its_status_not_a_parse_failure() {
        let html = "<html><title>Just a moment...</title></html>";
        let err = username_from_me(reqwest::StatusCode::SERVICE_UNAVAILABLE, html).unwrap_err();
        assert_eq!(err.to_string(), "/v2/me returned 503 Service Unavailable");
    }

    #[test]
    fn a_me_answer_yields_the_slug_and_never_echoes_the_profile() {
        let ok = r#"{"data":{"slug":"tenno_one","ingameName":"Tenno-One"}}"#;
        assert_eq!(
            username_from_me(reqwest::StatusCode::OK, ok).unwrap(),
            WfmMe {
                username: "tenno_one".into(),
                ingame_name: Some("Tenno-One".into()),
            }
        );
        let named = r#"{"data":{"ingameName":"Tenno One"}}"#;
        assert_eq!(
            username_from_me(reqwest::StatusCode::OK, named).unwrap(),
            WfmMe {
                username: "Tenno One".into(),
                ingame_name: Some("Tenno One".into()),
            }
        );
        let slug_only = r#"{"data":{"slug":"tenno_one"}}"#;
        assert_eq!(
            username_from_me(reqwest::StatusCode::OK, slug_only)
                .unwrap()
                .ingame_name,
            None
        );
        let odd = r#"{"data":{"email":"someone@example.invalid"}}"#;
        let err = username_from_me(reqwest::StatusCode::OK, odd).unwrap_err();
        assert!(!err.to_string().contains("example.invalid"), "{err}");
    }

    #[test]
    fn encrypt_then_decrypt_roundtrips_the_jwt() {
        let blob = encrypt_jwt("jwt.abc.123", &KEY, "pc").unwrap();
        assert_eq!(blob.format, JWT_FORMAT);
        assert_eq!(blob.platform, "pc");
        assert_eq!(decrypt_jwt_with_key(&blob, &KEY).unwrap(), "jwt.abc.123");
    }

    #[test]
    fn a_key_from_another_sign_in_does_not_open_the_file() {
        let blob = encrypt_jwt("jwt.abc.123", &new_jwt_key().unwrap(), "pc").unwrap();
        assert!(decrypt_jwt_with_key(&blob, &new_jwt_key().unwrap()).is_err());
    }

    /// A passphrase-era file, exactly as one sits on disk (its `kdf` block
    /// included), still opens with the derived key the keyring kept for it.
    #[test]
    fn a_passphrase_era_file_opens_with_its_remembered_key() {
        let current = encrypt_jwt("jwt.abc.123", &KEY, "ps4").unwrap();
        let mut v1 = serde_json::to_value(&current).unwrap();
        v1["format"] = JWT_FORMAT_V1.into();
        v1["kdf"] = serde_json::json!({
            "name": "PBKDF2", "hash": "SHA-256", "iterations": 600000, "salt": "c2FsdHNhbHRzYWx0c2FsdA==",
        });
        let blob: EncryptedJwt = serde_json::from_value(v1).unwrap();
        assert_eq!(blob.format, JWT_FORMAT_V1);
        assert_eq!(blob.platform, "ps4");
        assert_eq!(decrypt_jwt_with_key(&blob, &KEY).unwrap(), "jwt.abc.123");
    }

    #[test]
    fn an_unknown_format_is_refused() {
        let mut blob = encrypt_jwt("jwt.abc.123", &KEY, "pc").unwrap();
        blob.format = "wfminv-jwt-v9".into();
        assert!(decrypt_jwt_with_key(&blob, &KEY)
            .unwrap_err()
            .to_string()
            .contains("Unknown JWT blob format"));
    }

    #[test]
    fn only_unauthorized_means_not_signed_in() {
        use reqwest::StatusCode;
        assert!(!signed_in_from_status(StatusCode::UNAUTHORIZED).unwrap());
        assert!(signed_in_from_status(StatusCode::OK).unwrap());
        // A throttled or failing check must not read as "anonymous": the
        // poller would then never look at that cookie again.
        assert!(signed_in_from_status(StatusCode::TOO_MANY_REQUESTS).is_err());
        assert!(signed_in_from_status(StatusCode::FORBIDDEN).is_err());
    }

    #[test]
    fn validate_platform_accepts_known_rejects_unknown() {
        assert!(validate_platform("pc").is_ok());
        assert!(validate_platform("switch").is_ok());
        assert!(validate_platform("PC").is_err());
        assert!(validate_platform("playstation").is_err());
    }
}

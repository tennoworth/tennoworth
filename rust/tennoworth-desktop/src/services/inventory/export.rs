//! Encrypted inventory export/import envelope (`wfminv-encrypted-v1`).
//!
//! The format is shipped data: PBKDF2-HMAC-SHA256 (600,000 iterations) turns
//! the passphrase and a 16-byte salt into the key, then AES-256-GCM encrypts
//! the snapshot payload JSON with a 12-byte IV. The ciphertext carries its
//! 16-byte tag appended, as WebCrypto writes it. Files already exported were
//! produced by the webview's WebCrypto implementation, so the envelope stays
//! byte-compatible with them (`tests/fixtures/encrypted-export/old-export.json`).

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use rand::rngs::SysRng;
use rand::TryRng;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::contracts::command_error::CmdError;

pub(crate) const FORMAT: &str = "wfminv-encrypted-v1";
/// PBKDF2-HMAC-SHA256 iterations; a format constant pinned by
/// `tests/fixtures/export-kdf.json` (changing it makes old files unreadable).
pub(crate) const ITERATIONS: u32 = 600_000;
const KDF_NAME: &str = "PBKDF2";
const KDF_HASH: &str = "SHA-256";
const CIPHER_NAME: &str = "AES-GCM";
const SALT_BYTES: usize = 16;
const IV_BYTES: usize = 12;
const KEY_BYTES: usize = 32;
const TAG_BYTES: usize = 16;
pub(crate) const MIN_PASSPHRASE_SCALARS: usize = 12;
/// Snapshots are ~50 KB; these bound allocation and work on a malicious or
/// truncated input before base64 decoding or PBKDF2.
pub(crate) const MAX_PAYLOAD_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const MAX_ENVELOPE_BYTES: usize = 16 * 1024 * 1024;
pub(crate) const MAX_CIPHERTEXT_B64_LEN: usize = 12 * 1024 * 1024;
const MAX_PARAM_B64_LEN: usize = 64;

/// The serialized envelope both sides exchange. Field names and nesting are
/// the shipped `wfminv-encrypted-v1` shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
pub struct EncryptedBlob {
    pub format: String,
    pub created: String,
    pub kdf: KdfParams,
    pub cipher: CipherParams,
    pub ciphertext: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
pub struct KdfParams {
    pub name: String,
    pub hash: String,
    pub iterations: u32,
    pub salt: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
pub struct CipherParams {
    pub name: String,
    pub iv: String,
}

fn error(code: &'static str, message: &str) -> CmdError {
    CmdError::of(code, message)
}

fn passphrase_too_short() -> CmdError {
    error(
        "passphrase_too_short",
        "Passphrase must be at least 12 characters.",
    )
}

fn malformed_envelope() -> CmdError {
    error(
        "malformed_envelope",
        "That doesn't look like an encrypted wfminv snapshot.",
    )
}

fn unsupported_parameters() -> CmdError {
    error(
        "unsupported_parameters",
        "Unsupported encryption parameters in snapshot.",
    )
}

fn wrong_passphrase_or_modified() -> CmdError {
    error(
        "wrong_passphrase_or_modified",
        "Wrong passphrase, or the file was modified.",
    )
}

fn invalid_payload() -> CmdError {
    error("invalid_payload", "Decrypted contents are not valid JSON.")
}

fn payload_too_large() -> CmdError {
    error(
        "payload_too_large",
        "The snapshot payload is too large to export.",
    )
}

fn envelope_too_large() -> CmdError {
    error("envelope_too_large", "The backup file is too large.")
}

fn ciphertext_too_large() -> CmdError {
    error(
        "ciphertext_too_large",
        "The backup file's encrypted data is too large.",
    )
}

/// Whether a passphrase meets the floor, counted in Unicode scalar values (an
/// astral character counts once).
pub(crate) fn passphrase_ok(passphrase: &str) -> bool {
    passphrase.chars().count() >= MIN_PASSPHRASE_SCALARS
}

fn derive_key(passphrase: &str, salt: &[u8; SALT_BYTES]) -> Zeroizing<[u8; KEY_BYTES]> {
    let mut key = Zeroizing::new([0u8; KEY_BYTES]);
    pbkdf2::pbkdf2_hmac::<sha2::Sha256>(passphrase.as_bytes(), salt, ITERATIONS, &mut *key);
    key
}

fn random_bytes<const N: usize>() -> Result<[u8; N], CmdError> {
    let mut bytes = [0u8; N];
    SysRng.try_fill_bytes(&mut bytes).map_err(|e| {
        error(
            "random_unavailable",
            &format!("System randomness is unavailable: {e}"),
        )
    })?;
    Ok(bytes)
}

/// JS `Date.prototype.toISOString()` shape: UTC with three millisecond digits.
fn iso_millis(at: jiff::Timestamp) -> String {
    let millis = at.subsec_nanosecond() / 1_000_000;
    format!("{}.{millis:03}Z", at.strftime("%Y-%m-%dT%H:%M:%S"))
}

/// Pure writer: the fixed-input form tests compare byte-for-byte with the old
/// WebCrypto output.
pub(crate) fn seal(
    payload: &[u8],
    passphrase: &str,
    salt: [u8; SALT_BYTES],
    iv: [u8; IV_BYTES],
    created: &str,
) -> Result<EncryptedBlob, CmdError> {
    if payload.len() > MAX_PAYLOAD_BYTES {
        return Err(payload_too_large());
    }
    if !passphrase_ok(passphrase) {
        return Err(passphrase_too_short());
    }
    let key = derive_key(passphrase, &salt);
    let cipher = Aes256Gcm::new(&Key::<Aes256Gcm>::from(*key));
    let ciphertext = cipher.encrypt(&Nonce::from(iv), payload).map_err(|_| {
        error(
            "backup_encrypt_failed",
            "The snapshot could not be encrypted.",
        )
    })?;
    Ok(EncryptedBlob {
        format: FORMAT.to_string(),
        created: created.to_string(),
        kdf: KdfParams {
            name: KDF_NAME.to_string(),
            hash: KDF_HASH.to_string(),
            iterations: ITERATIONS,
            salt: B64.encode(salt),
        },
        cipher: CipherParams {
            name: CIPHER_NAME.to_string(),
            iv: B64.encode(iv),
        },
        ciphertext: B64.encode(ciphertext),
    })
}

fn decode_param(encoded: &str, expected: usize) -> Result<Vec<u8>, CmdError> {
    if encoded.len() > MAX_PARAM_B64_LEN {
        return Err(malformed_envelope());
    }
    let bytes = B64.decode(encoded).map_err(|_| malformed_envelope())?;
    if bytes.len() != expected {
        return Err(unsupported_parameters());
    }
    Ok(bytes)
}

fn validate_envelope(blob: &EncryptedBlob) -> Result<(), CmdError> {
    if blob.format != FORMAT {
        return Err(malformed_envelope());
    }
    if blob.kdf.name != KDF_NAME
        || blob.kdf.hash != KDF_HASH
        || blob.kdf.iterations != ITERATIONS
        || blob.cipher.name != CIPHER_NAME
    {
        return Err(unsupported_parameters());
    }
    Ok(())
}

/// Pure reader: strict envelope validation, then decrypt and require the
/// plaintext to be JSON. Returns the plaintext JSON text.
pub(crate) fn open(blob_json: &str, passphrase: &str) -> Result<String, CmdError> {
    if blob_json.len() > MAX_ENVELOPE_BYTES {
        return Err(envelope_too_large());
    }
    if !passphrase_ok(passphrase) {
        return Err(passphrase_too_short());
    }
    let blob: EncryptedBlob = serde_json::from_str(blob_json).map_err(|_| malformed_envelope())?;
    validate_envelope(&blob)?;

    let salt_vec = decode_param(&blob.kdf.salt, SALT_BYTES)?;
    let salt: [u8; SALT_BYTES] = salt_vec.try_into().map_err(|_| unsupported_parameters())?;
    let iv_vec = decode_param(&blob.cipher.iv, IV_BYTES)?;
    let iv: [u8; IV_BYTES] = iv_vec.try_into().map_err(|_| unsupported_parameters())?;

    if blob.ciphertext.len() > MAX_CIPHERTEXT_B64_LEN {
        return Err(ciphertext_too_large());
    }
    let ciphertext = B64
        .decode(&blob.ciphertext)
        .map_err(|_| wrong_passphrase_or_modified())?;
    if ciphertext.len() > MAX_PAYLOAD_BYTES + TAG_BYTES {
        return Err(ciphertext_too_large());
    }
    if ciphertext.len() < TAG_BYTES {
        return Err(wrong_passphrase_or_modified());
    }

    let key = derive_key(passphrase, &salt);
    let cipher = Aes256Gcm::new(&Key::<Aes256Gcm>::from(*key));
    let plaintext = cipher
        .decrypt(&Nonce::from(iv), ciphertext.as_slice())
        .map_err(|_| wrong_passphrase_or_modified())?;
    let text = String::from_utf8(plaintext).map_err(|_| invalid_payload())?;
    serde_json::from_str::<serde_json::Value>(&text).map_err(|_| invalid_payload())?;
    Ok(text)
}

/// Encrypt a payload JSON string with a fresh salt, IV and UTC timestamp.
pub(crate) fn encrypt(payload_json: &str, passphrase: String) -> Result<EncryptedBlob, CmdError> {
    if payload_json.len() > MAX_PAYLOAD_BYTES {
        return Err(payload_too_large());
    }
    let passphrase = Zeroizing::new(passphrase);
    let salt = random_bytes::<SALT_BYTES>()?;
    let iv = random_bytes::<IV_BYTES>()?;
    let created = iso_millis(jiff::Timestamp::now());
    seal(payload_json.as_bytes(), &passphrase, salt, iv, &created)
}

/// Decrypt an envelope JSON string with the given passphrase.
pub(crate) fn decrypt(blob_json: &str, passphrase: String) -> Result<String, CmdError> {
    let passphrase = Zeroizing::new(passphrase);
    open(blob_json, &passphrase)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(blob_json: &str, passphrase: &str) -> Result<String, CmdError> {
        open(blob_json, passphrase)
    }

    #[test]
    fn passphrase_floor_matches_the_shared_fixture() {
        #[derive(serde::Deserialize)]
        struct Case {
            name: String,
            passphrase: String,
            accepted: bool,
        }
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/passphrase-floor.json"
        ))
        .unwrap();
        assert!(!cases.is_empty());
        for case in cases {
            assert_eq!(
                passphrase_ok(&case.passphrase),
                case.accepted,
                "{}",
                case.name
            );
        }
    }

    #[test]
    fn kdf_iterations_match_the_format_fixture() {
        #[derive(serde::Deserialize)]
        struct Fixture {
            iterations: u32,
        }
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/export-kdf.json"
        ))
        .unwrap();
        assert_eq!(fixture.iterations, ITERATIONS);
    }

    #[test]
    fn timestamp_matches_javascript_to_iso_string() {
        let at: jiff::Timestamp = "2026-08-28T12:00:00.000Z".parse().unwrap();
        assert_eq!(iso_millis(at), "2026-08-28T12:00:00.000Z");
        let millis: jiff::Timestamp = "2026-12-14T16:04:05.123Z".parse().unwrap();
        assert_eq!(iso_millis(millis), "2026-12-14T16:04:05.123Z");
    }

    #[test]
    fn opens_and_reproduces_the_webview_export() {
        #[derive(serde::Deserialize)]
        struct Fixture {
            passphrase: String,
            plaintext: String,
            salt: String,
            iv: String,
            blob: EncryptedBlob,
        }
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/encrypted-export/old-export.json"
        ))
        .unwrap();
        let blob_json = serde_json::to_string(&fixture.blob).unwrap();
        assert_eq!(
            decode(&blob_json, &fixture.passphrase).unwrap(),
            fixture.plaintext
        );
        let salt: [u8; SALT_BYTES] = B64.decode(&fixture.salt).unwrap().try_into().unwrap();
        let iv: [u8; IV_BYTES] = B64.decode(&fixture.iv).unwrap().try_into().unwrap();
        let resealed = seal(
            fixture.plaintext.as_bytes(),
            &fixture.passphrase,
            salt,
            iv,
            &fixture.blob.created,
        )
        .unwrap();
        assert_eq!(resealed, fixture.blob);
    }

    #[test]
    fn roundtrip_and_error_cases() {
        let passphrase = "correct horse battery staple";
        let salt = [7u8; SALT_BYTES];
        let iv = [9u8; IV_BYTES];
        let payload = r#"{"invName":"Test","ts":1,"owned":[],"rivens":[]}"#;
        let blob = seal(
            payload.as_bytes(),
            passphrase,
            salt,
            iv,
            "2026-08-28T12:00:00.000Z",
        )
        .unwrap();
        let blob_json = serde_json::to_string(&blob).unwrap();
        assert_eq!(decode(&blob_json, passphrase).unwrap(), payload);

        let wrong = decode(&blob_json, "another passphrase").unwrap_err();
        assert_eq!(wrong.code, "wrong_passphrase_or_modified");
        let short = decode(&blob_json, "short").unwrap_err();
        assert_eq!(short.code, "passphrase_too_short");

        let mut tampered = blob.clone();
        let mut bytes = B64.decode(&tampered.ciphertext).unwrap();
        bytes[0] ^= 0xff;
        tampered.ciphertext = B64.encode(&bytes);
        assert_eq!(
            decode(&serde_json::to_string(&tampered).unwrap(), passphrase)
                .unwrap_err()
                .code,
            "wrong_passphrase_or_modified"
        );

        let mut truncated = blob.clone();
        let bytes = B64.decode(&truncated.ciphertext).unwrap();
        truncated.ciphertext = B64.encode(&bytes[..bytes.len() - 4]);
        assert_eq!(
            decode(&serde_json::to_string(&truncated).unwrap(), passphrase)
                .unwrap_err()
                .code,
            "wrong_passphrase_or_modified"
        );

        assert_eq!(
            decode("not json", passphrase).unwrap_err().code,
            "malformed_envelope"
        );
        assert_eq!(
            decode(r#"{"format":"wfminv-encrypted-v1"}"#, passphrase)
                .unwrap_err()
                .code,
            "malformed_envelope"
        );

        let mut wrong_format = blob.clone();
        wrong_format.format = "something-else".into();
        assert_eq!(
            decode(&serde_json::to_string(&wrong_format).unwrap(), passphrase)
                .unwrap_err()
                .code,
            "malformed_envelope"
        );

        for mutate in [
            (|b: &mut EncryptedBlob| b.kdf.iterations = 1_000) as fn(&mut EncryptedBlob),
            |b: &mut EncryptedBlob| b.kdf.hash = "SHA-1".into(),
            |b: &mut EncryptedBlob| b.kdf.name = "scrypt".into(),
            |b: &mut EncryptedBlob| b.cipher.name = "XChaCha20".into(),
            |b: &mut EncryptedBlob| b.cipher.iv = B64.encode([0u8; 16]),
        ] {
            let mut bad = blob.clone();
            mutate(&mut bad);
            assert_eq!(
                decode(&serde_json::to_string(&bad).unwrap(), passphrase)
                    .unwrap_err()
                    .code,
                "unsupported_parameters"
            );
        }

        let mut huge_cipher = blob.clone();
        huge_cipher.ciphertext = "A".repeat(MAX_CIPHERTEXT_B64_LEN + 1);
        assert_eq!(
            decode(&serde_json::to_string(&huge_cipher).unwrap(), passphrase)
                .unwrap_err()
                .code,
            "ciphertext_too_large"
        );

        let huge_envelope = "x".repeat(MAX_ENVELOPE_BYTES + 1);
        assert_eq!(
            decode(&huge_envelope, passphrase).unwrap_err().code,
            "envelope_too_large"
        );

        let huge_payload = vec![b' '; MAX_PAYLOAD_BYTES + 1];
        assert_eq!(
            seal(
                &huge_payload,
                passphrase,
                salt,
                iv,
                "2026-08-28T12:00:00.000Z"
            )
            .unwrap_err()
            .code,
            "payload_too_large"
        );
        assert_eq!(
            encrypt(&"x".repeat(MAX_PAYLOAD_BYTES + 1), passphrase.to_string())
                .unwrap_err()
                .code,
            "payload_too_large"
        );

        let non_json = seal(
            b"not json",
            passphrase,
            salt,
            iv,
            "2026-08-28T12:00:00.000Z",
        )
        .unwrap();
        assert_eq!(
            decode(&serde_json::to_string(&non_json).unwrap(), passphrase)
                .unwrap_err()
                .code,
            "invalid_payload"
        );
    }

    #[test]
    fn fresh_exports_use_a_random_envelope_and_roundtrip() {
        let first = encrypt(r#"{"a":1}"#, "correct horse battery staple".to_string()).unwrap();
        let second = encrypt(r#"{"a":1}"#, "correct horse battery staple".to_string()).unwrap();
        assert_eq!(first.format, FORMAT);
        assert_eq!(first.kdf.iterations, ITERATIONS);
        assert!(first.created.ends_with('Z'));
        assert_ne!(first.ciphertext, second.ciphertext);
        assert_ne!(first.kdf.salt, second.kdf.salt);
        let plaintext = decrypt(
            &serde_json::to_string(&first).unwrap(),
            "correct horse battery staple".to_string(),
        )
        .unwrap();
        assert_eq!(plaintext, r#"{"a":1}"#);
    }
}

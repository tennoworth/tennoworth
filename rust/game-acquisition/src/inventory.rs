use anyhow::{anyhow, Context, Result};
use reqwest::blocking::{Client, ClientBuilder};
use std::sync::Mutex;
use std::time::Duration;

use crate::error::{Classified, ScanError, ScanFailure};
use crate::scan::{find_wf_pid, scan_session, CredSource, SessionInfo};

const INVENTORY_URL: &str = "https://api.warframe.com/api/inventory.php";

/// Uses ONLY the in-memory session creds (accountId + nonce), never the
/// encrypted JWT, so the inventory path needs no login.
pub fn fetch_inventory_bytes(
    pid: Option<u32>,
    platform_tag: Option<String>,
) -> Result<(Vec<u8>, SessionInfo)> {
    let pid = match pid {
        Some(p) => p,
        None => find_wf_pid().ok_or_else(|| anyhow!(NOT_RUNNING))?,
    };
    let info = scan_session(pid).context("memory scan failed")?;
    let ct = platform_tag.unwrap_or_else(|| info.ct.clone());
    let bytes = get_inventory(INVENTORY_URL, &info, &ct)?;
    Ok((bytes, info))
}

/// Lets a refused grant show at once, while a scan waits for the game to load
/// the inventory before it walks.
pub fn check_access(pid: u32) -> std::result::Result<(), ScanError> {
    crate::scan::check_access(pid)
        .context("memory scan failed")
        .map_err(ScanError::Failed)
}

#[allow(
    clippy::disallowed_methods,
    reason = "the one sanctioned construction: the provider is installed first"
)]
fn client_builder() -> ClientBuilder {
    let _ = rustls::crypto::ring::default_provider().install_default();
    Client::builder()
}

fn get_inventory(url: &str, info: &SessionInfo, ct: &str) -> Result<Vec<u8>> {
    let mut params: Vec<(&str, &str)> = vec![
        ("accountId", &info.account_id),
        ("nonce", &info.nonce),
        ("ct", ct),
    ];
    if let Some(b) = &info.build {
        params.push(("appVersion", b.as_str()));
    }
    // Deliberately presents itself as the game instead of the descriptive project
    // user agent; whether it should stay is open, see game-acquisition/AGENTS.md.
    let client = client_builder()
        .user_agent(format!(
            "Warframe/{}",
            info.build.as_deref().unwrap_or("unknown")
        ))
        .timeout(Duration::from_secs(60))
        .build()
        .context("building HTTP client")?;
    let resp = client
        .get(url)
        .query(&params)
        .send()
        .map_err(without_url)
        .context("inventory request failed")?;
    let status = resp.status();
    let bytes = resp
        .bytes()
        .map_err(without_url)
        .context("reading inventory response")?;
    if !status.is_success() || bytes.len() < 1024 {
        return Err(anyhow!(Classified {
            failure: ScanFailure::EndpointRejected(status.as_u16()),
            message: short_response_message(status, bytes.len(), info.source),
        }));
    }
    Ok(bytes.to_vec())
}

/// The request URL carries the live `accountId` and `nonce`, and `reqwest`
/// embeds it in its errors.
fn without_url(e: reqwest::Error) -> anyhow::Error {
    anyhow::Error::from(e.without_url())
}

pub(super) const NOT_RUNNING: &str = "Warframe doesn't appear to be running.\n\
     Start the game, log past the title screen, then retry.";

/// It carries no excerpt of the body on purpose: an upstream error page can
/// echo the request, credentials included.
///
/// A session read from the login data rather than a request URL is named
/// when the endpoint refuses it with a 4xx, because that refusal means the
/// game keeps a different account id there than its own requests carry.
pub(super) fn short_response_message(
    status: reqwest::StatusCode,
    len: usize,
    source: CredSource,
) -> String {
    let mut message = format!(
        "Inventory endpoint returned HTTP {status} ({len} bytes).\n\n\
         If the response was small or 4xx, DE may have rotated something."
    );
    if !status.is_client_error() {
        return message;
    }
    let field = match source {
        CredSource::RequestUrl => return message,
        CredSource::LoginId => "id",
        CredSource::LoginCrossSave => "CrossSaveOriginalAccountId",
    };
    message.push_str(&format!(
        "\nThe session was read from the game's login data (its {field}), not from a \
         request the game sent, and the inventory endpoint did not accept it."
    ));
    message
}

#[derive(Default)]
pub struct InventoryScanner {
    scan_lock: Mutex<()>,
}

impl InventoryScanner {
    pub fn new() -> Self {
        InventoryScanner {
            scan_lock: Mutex::new(()),
        }
    }

    pub fn scan(
        &self,
        pid: Option<u32>,
        platform_tag: Option<String>,
    ) -> std::result::Result<(Vec<u8>, SessionInfo), ScanError> {
        let _guard = match self.scan_lock.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::WouldBlock) => return Err(ScanError::Busy),
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
        };
        fetch_inventory_bytes(pid, platform_tag).map_err(ScanError::Failed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    fn refused_outside_descendants() -> bool {
        let scope = std::fs::read_to_string("/proc/sys/kernel/yama/ptrace_scope")
            .is_ok_and(|scope| matches!(scope.trim(), "1" | "2"));
        let privileged = std::fs::read_to_string("/proc/self/status").is_ok_and(|status| {
            status.lines().any(|line| {
                line.starts_with("Uid:") && line.split_whitespace().nth(2) == Some("0")
                    || line.strip_prefix("CapEff:").is_some_and(|caps| {
                        u64::from_str_radix(caps.trim(), 16).is_ok_and(|caps| caps & (1 << 19) != 0)
                    })
            })
        });
        scope && !privileged
    }

    #[cfg(windows)]
    #[test]
    fn the_access_check_opens_this_process_and_no_exited_one() {
        assert!(check_access(std::process::id()).is_ok());
        let gone = check_access(u32::MAX).unwrap_err();
        assert_eq!(gone.failure(), None, "a process that exited is no refusal");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_access_check_opens_memory_it_may_read_and_names_a_refusal() {
        assert!(check_access(std::process::id()).is_ok());
        let gone = check_access(u32::MAX).unwrap_err();
        assert_eq!(gone.failure(), None, "a process that exited is no refusal");
        if !refused_outside_descendants() {
            return;
        }
        let out = std::process::Command::new("sh")
            .args(["-c", "sleep 30 >/dev/null 2>&1 & echo $!"])
            .output()
            .unwrap();
        let pid: u32 = String::from_utf8(out.stdout)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let refused = check_access(pid).unwrap_err();
        let _ = std::process::Command::new("kill")
            .arg(pid.to_string())
            .status();
        assert_eq!(refused.failure(), Some(ScanFailure::PermissionDenied));
        assert!(refused.into_message().starts_with("memory scan failed: "));
    }

    const SENTINEL_AID: &str = "0123456789abcdef01234567";
    const SENTINEL_NONCE: &str = "918273645";

    fn send_failure_with_session_creds() -> reqwest::Error {
        let client = client_builder().build().expect("build client");
        client
            .get("http://127.0.0.1:1/api/inventory.php")
            .query(&[("accountId", SENTINEL_AID), ("nonce", SENTINEL_NONCE)])
            .send()
            .expect_err("port 1 refuses the connection")
    }

    #[test]
    fn a_send_failure_never_exposes_the_session_credentials() {
        let err: anyhow::Error = send_failure_with_session_creds().into();
        let msg = ScanError::Failed(err.context("inventory request failed")).into_message();
        assert!(
            !msg.contains(SENTINEL_AID),
            "accountId leaked into the scan error: {msg}"
        );
        assert!(
            !msg.contains(SENTINEL_NONCE),
            "nonce leaked into the scan error: {msg}"
        );
    }

    fn session() -> SessionInfo {
        SessionInfo {
            account_id: SENTINEL_AID.to_string(),
            nonce: SENTINEL_NONCE.to_string(),
            build: Some("38.1.2".to_string()),
            ct: "STM".to_string(),
            cred_hits: 1,
            distinct_creds: 1,
            source: CredSource::RequestUrl,
        }
    }

    #[test]
    fn the_acquisition_boundary_drops_the_credential_query_string() {
        let err = get_inventory("http://127.0.0.1:1/api/inventory.php", &session(), "STM")
            .expect_err("port 1 refuses the connection");
        let msg = format!("{err:#}");
        assert!(
            !msg.contains(SENTINEL_AID),
            "accountId survived the acquisition boundary: {msg}"
        );
        assert!(
            !msg.contains(SENTINEL_NONCE),
            "nonce survived the acquisition boundary: {msg}"
        );
    }

    fn refusing_endpoint(status: &'static str) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("loopback bind");
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = stream.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buf[..n]);
            }
            let reply =
                format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            stream.write_all(reply.as_bytes()).unwrap();
        });
        format!("http://{addr}/api/inventory.php")
    }

    #[test]
    fn a_refused_login_session_fails_the_scan_and_names_where_it_came_from() {
        let info = SessionInfo {
            source: CredSource::LoginId,
            ..session()
        };
        let err = get_inventory(&refusing_endpoint("403 Forbidden"), &info, "STM")
            .expect_err("a refused session is no inventory");
        let err = ScanError::Failed(err);
        assert_eq!(err.failure(), Some(ScanFailure::EndpointRejected(403)));
        let msg = err.into_message();
        assert!(
            msg.starts_with("Inventory endpoint returned HTTP 403"),
            "{msg}"
        );
        assert!(msg.contains("login data (its id)"), "{msg}");
        assert!(!msg.contains(SENTINEL_AID), "{msg}");
        assert!(!msg.contains(SENTINEL_NONCE), "{msg}");

        let outage = short_response_message(
            reqwest::StatusCode::SERVICE_UNAVAILABLE,
            0,
            CredSource::LoginId,
        );
        assert!(
            !outage.contains("login data"),
            "an outage is no refusal: {outage}"
        );
    }
}

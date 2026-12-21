pub(crate) mod announcements;
pub(crate) mod browser;
pub(crate) mod clipboard;
pub(crate) mod diagnostics;
pub(crate) mod game_log;
pub(crate) mod inventory;
pub(crate) mod market;
pub(crate) mod notifications;
pub(crate) mod report;
pub(crate) mod telemetry;
pub(crate) mod trading;
pub(crate) mod watches;
pub(crate) mod wfm;

/// A person is using this, rather than a probe or the OCR test build.
pub(crate) fn is_user_session() -> bool {
    option_env!("TENNOWORTH_OCR_TEST_BUILD") != Some("1")
        && std::env::var_os("TENNOWORTH_PROBE").is_none()
        && std::env::var_os("TENNOWORTH_PROBE_BOOT").is_none()
        && std::env::var_os("TENNOWORTH_OCR_BOOT_PROBE").is_none()
}

pub(crate) fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn unix_now_tracks_epoch_seconds() {
        let before = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let now = super::unix_now();
        let after = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        assert!((before..=after).contains(&now));
    }
}

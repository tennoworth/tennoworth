/// Serialized again, so the launcher receives exactly what was checked.
fn allowed_external_url(raw: &str) -> Option<String> {
    let url = reqwest::Url::parse(raw).ok()?;
    if url.scheme() != "https" {
        return None;
    }
    let allowed = matches!(
        url.host_str(),
        Some("warframe.market" | "github.com" | "ko-fi.com" | "discord.gg")
    ) || crate::services::announcements::source_allowed(url.as_str());
    allowed.then(|| url.into())
}

#[tauri::command]
pub async fn open_external_url(app: tauri::AppHandle, url: String) -> Result<bool, String> {
    let Some(url) = allowed_external_url(&url) else {
        return Err("external URL is not on TennoWorth's allowlist".into());
    };
    match crate::services::browser::open(app, url).await {
        Ok(()) => Ok(true),
        Err(e) => {
            tracing::warn!("could not open external URL: {e}");
            Ok(false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_links_are_https_and_host_allowlisted() {
        assert!(allowed_external_url("https://warframe.market/items/kogake_prime_set").is_some());
        assert!(allowed_external_url("https://github.com/tennoworth/tennoworth").is_some());
        assert!(allowed_external_url("https://ko-fi.com/prowly").is_some());
        assert!(allowed_external_url("https://discord.gg/rTEsjdk8hy").is_some());
        assert!(allowed_external_url("https://discord.gg.evil.example/x").is_none());
        assert!(allowed_external_url("http://warframe.market/items/foo").is_none());
        assert!(allowed_external_url("https://warframe.market.evil.example/items/foo").is_none());
        assert!(allowed_external_url("javascript:alert(1)").is_none());
    }

    #[test]
    fn the_launcher_receives_the_checked_spelling() {
        assert_eq!(
            allowed_external_url(" https://warframe.market\\items/foo bar").as_deref(),
            Some("https://warframe.market/items/foo%20bar")
        );
    }

    #[test]
    fn every_valid_announcement_source_can_open_in_the_system_browser() {
        let cases: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/announcements/cases.json"
        ))
        .unwrap();
        for case in cases.as_array().unwrap() {
            if let Some(feed) = crate::services::announcements::parse(&case["feed"].to_string()) {
                for message in feed.messages {
                    assert!(
                        allowed_external_url(&message.source_url).is_some(),
                        "{}",
                        message.source_url
                    );
                }
            }
        }
    }
}

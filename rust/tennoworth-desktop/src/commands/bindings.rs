use market_domain::bindings::TypeScript;

#[test]
fn desktop_bindings_match_rust() {
    let mut types = TypeScript::default();
    types.add::<wfm_client::governor::AccessStatus>();
    types.add::<crate::contracts::command_error::ErrorCategory>();
    types.add::<crate::contracts::command_error::CmdError>();
    types.add::<crate::services::watches::poll::WatchOutcome>();
    types.add::<crate::services::watches::offer::WatchOffer>();
    types.add::<crate::overlay::notice::GameNotice>();
    types.add::<crate::services::inventory::auto_scan::AutoScanSettings>();
    types.add::<crate::services::inventory::auto_scan::FailureDetail>();
    types.add::<crate::services::inventory::auto_scan::AutoScanStatus>();
    types.add::<crate::services::inventory::export::EncryptedBlob>();
    types.add::<crate::services::wfm::presence::PresenceChoice>();
    types.add::<crate::services::wfm::presence::PresenceSettings>();
    types.add::<crate::services::wfm::presence::PresenceProblem>();
    types.add::<crate::services::wfm::presence::PresenceStatus>();
    types.add::<super::listing::OwnOrders>();
    types.add::<super::listing::AccountOrders>();
    types.add::<crate::services::trading::protection::ProtectionPlan>();
    types.add::<crate::services::trading::protection::KeepSettings>();
    types.add::<crate::services::trading::verdicts::OrderVerdicts>();
    types.add::<crate::services::trading::outcomes::ListingOutcomes>();
    types.add::<market_domain::ledger::LedgerSummary>();
    types.add::<crate::contracts::notification::NotificationContent>();
    types.add::<crate::services::announcements::AnnouncementFeed>();
    types.add::<crate::shell::app_icon::AppIconOutcome>();
    types.add::<crate::services::market::item_text::ItemText>();
    types.add::<crate::services::diagnostics::ComponentStates>();
    types.add::<crate::services::diagnostics::FrontendFailure>();
    types.add::<crate::services::diagnostics::ProblemHistory>();
    types.add::<crate::services::telemetry::sharing::SharingStatus>();
    types.add::<market_domain::holdings::HoldingsInput>();
    types.add::<market_domain::holdings::Holdings>();
    types.add::<market_domain::trade_session::SessionCopies>();
    let mut expected = types.finish().expect("unique wire types");
    expected.push_str(&format!(
        "\nexport const WATCH_FIRED_EVENT = {:?} as const;\n",
        crate::services::watches::poll::EVENT_WATCH_FIRED
    ));
    expected.push_str(&format!(
        "\nexport const WFM_ACCESS_EVENT = {:?} as const;\n",
        crate::commands::auth::WFM_ACCESS_EVENT
    ));
    expected.push_str(&format!(
        "\nexport const INVENTORY_SCANNED_EVENT = {:?} as const;\n",
        crate::services::inventory::acquisition::EVENT_INVENTORY_SCANNED
    ));
    // Every other Rust-emitted event name the webview listens for: a name typed
    // on each side compiled while the listener never fired.
    for (name, value) in [
        (
            "TRADE_DETECTED_EVENT",
            crate::services::trading::trades::EVENT_TRADE_DETECTED,
        ),
        (
            "LEDGER_CHANGED_EVENT",
            crate::services::trading::trades::EVENT_LEDGER_CHANGED,
        ),
        (
            "RECORDING_CHANGED_EVENT",
            crate::services::trading::trades::EVENT_RECORDING_CHANGED,
        ),
        (
            "INVENTORY_CHANGED_EVENT",
            crate::services::game_log::reactions::EVENT_INVENTORY_CHANGED,
        ),
        (
            "ALLOWANCE_CHANGED_EVENT",
            crate::services::game_log::allowance::EVENT_ALLOWANCE_CHANGED,
        ),
        ("NOTIFICATIONS_EVENT", crate::services::notifications::EVENT),
        (
            "MARKET_REFRESHED_EVENT",
            crate::services::notifications::reminders::MARKET_EVENT,
        ),
        (
            "HISTORY_REFRESHED_EVENT",
            crate::services::notifications::reminders::HISTORY_EVENT,
        ),
        (
            "ANNOUNCEMENTS_CHANGED_EVENT",
            crate::services::announcements::EVENT,
        ),
        (
            "LIVE_TOP_PROGRESS_EVENT",
            super::market::EVENT_LIVE_TOP_PROGRESS,
        ),
        ("TRAY_HINT_EVENT", crate::shell::tray::EVENT_TRAY_HINT),
        (
            "UPDATE_AVAILABLE_EVENT",
            crate::shell::update::EVENT_UPDATE_AVAILABLE,
        ),
        (
            "UPDATE_PROGRESS_EVENT",
            crate::shell::update::EVENT_UPDATE_PROGRESS,
        ),
        ("RELIC_OVERLAY_UPDATE_EVENT", crate::overlay::EVENT_UPDATE),
        ("RELIC_OVERLAY_HIDE_EVENT", crate::overlay::EVENT_HIDE),
        (
            "WATCH_OFFER_EVENT",
            crate::services::watches::offer::EVENT_WATCH_OFFER,
        ),
        (
            "PRESENCE_CHANGED_EVENT",
            crate::services::wfm::presence::EVENT_PRESENCE_CHANGED,
        ),
    ] {
        expected.push_str(&format!("\nexport const {name} = {value:?} as const;\n"));
    }
    expected.push_str(&format!(
        "\nexport const RELIC_RECOMMENDATION_CONFIDENCE = {:?} as const;\n",
        crate::overlay::RECOMMENDATION_CONFIDENCE
    ));
    // The overlay card-scale slider's bounds; Rust clamps a saved scale to them.
    expected.push_str(&format!(
        "\nexport const OVERLAY_CARD_SCALE_MIN = {:?} as const;\n",
        crate::overlay::CARD_SCALE_MIN
    ));
    expected.push_str(&format!(
        "\nexport const OVERLAY_CARD_SCALE_MAX = {:?} as const;\n",
        crate::overlay::CARD_SCALE_MAX
    ));
    // How long the banner keeps a watch offer; it hides at the same moment Rust
    // stops returning it.
    expected.push_str(&format!(
        "\nexport const WATCH_OFFER_FRESH_SECS = {:?} as const;\n",
        crate::services::watches::offer::OFFER_FRESH_SECS
    ));
    // Which notification categories offer "Show in game".
    expected.push_str(&format!(
        "\nexport const IN_GAME_CATEGORIES = {:?} as const;\n",
        crate::contracts::notification::IN_GAME_CATEGORIES
    ));
    // The cadences the setting offers live in Rust; the selector reads them here
    // rather than repeating the list.
    expected.push_str(&format!(
        "\nexport const AUTO_SCAN_CADENCE_CHOICES = {:?} as const;\n",
        crate::services::inventory::auto_scan::CADENCE_CHOICES
    ));
    // How many price watches the app keeps; the panel shows "n of" this.
    expected.push_str(&format!(
        "\nexport const MAX_WATCHES = {:?} as const;\n",
        crate::services::watches::poll::MAX_WATCHES
    ));
    // warframe.market's "keep status for" choices, in minutes.
    expected.push_str(&format!(
        "\nexport const PRESENCE_KEEP_FOR_CHOICES = {:?} as const;\n",
        crate::services::wfm::presence::KEEP_FOR_CHOICES
    ));
    // The colours set_app_icon accepts; the setting resolves its choice to one.
    expected.push_str(&format!(
        "\nexport const APP_ICON_COLOURS = {:?} as const;\n",
        crate::shell::app_icon::COLOURS
    ));
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../frontend/src/contracts/generated/desktop.ts");
    if std::env::var_os("TENNOWORTH_UPDATE_BINDINGS").is_some() {
        std::fs::create_dir_all(file.parent().expect("parent")).expect("binding directory");
        std::fs::write(&file, &expected).expect("write bindings");
    }
    let actual = std::fs::read_to_string(&file).expect("export bindings with TENNOWORTH_UPDATE_BINDINGS=1 cargo test -p tennoworth-desktop desktop_bindings_match_rust");
    assert_eq!(
        actual, expected,
        "Rust wire contracts changed; regenerate TypeScript bindings"
    );
}

#[test]
fn auth_error_serialization_keeps_the_frontend_contract() {
    let error = crate::contracts::command_error::CmdError::needs_login();
    let json = serde_json::to_value(error).expect("error json");
    assert_eq!(json["code"], "needs_login");
    assert!(json["message"].is_string());
    assert_eq!(json.as_object().expect("error object").len(), 2);
}

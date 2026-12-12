use crate::overlay;
use crate::shell::window_size;
use std::io::Write;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::ShortcutState;

use crate::game_events::{GameEvent, GameEvents};
use crate::persistence::{Db, OpenError};
use crate::services::diagnostics::{self, Problem, ProblemCode};
use crate::services::market::cache::MarketCache;
use crate::services::wfm::session::WfmSession;

#[derive(serde::Serialize)]
struct Health {
    ok: bool,
    /// OS family the shell was built for (`linux` / `windows` / `macos`).
    platform: String,
    app_version: String,
    core_version: String,
    /// Running under gamescope (Steam Gaming Mode): the SPA opens its
    /// controller layout.
    gaming_mode: bool,
}

/// IPC liveness + build info. Proves the SPA can reach the native crates over the
/// Tauri boundary.
#[tauri::command]
fn health() -> Health {
    Health {
        ok: true,
        platform: std::env::consts::OS.to_string(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        core_version: wfm_trading::version().to_string(),
        gaming_mode: crate::gamescope::active(),
    }
}

/// Scan definitions also carry the overlay's reward-screen markers. Definitions
/// only fetches and parses them; the overlay owns their rules, so a refusal is
/// its verdict, reported with the scan's own.
fn install_definitions(
    dir: &std::path::Path,
) -> crate::services::market::definitions::DefinitionsOutcome {
    let mut out = crate::services::market::definitions::refresh_and_install(dir);
    if let Err(reason) = overlay::install_reward_markers(&out.reward_log_markers) {
        tracing::warn!("definitions rejected reward_log_markers: {reason}");
        out.rejected.push(format!("reward_log_markers: {reason}"));
        crate::services::market::definitions::markers_rejected();
    }
    out
}

/// Longer than the exit work, whose longest wait is the goodbye to
/// warframe.market.
#[cfg(target_os = "linux")]
const SIGNAL_EXIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(8);

/// Logging out or shutting down can end the app with a signal. By default that
/// skips `RunEvent::Exit`, so it would look like a crash and leave the user's
/// warframe.market status up.
#[cfg(target_os = "linux")]
fn exit_on_signals(app: &tauri::AppHandle) {
    use tokio::signal::unix::{signal, SignalKind};
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let (Ok(mut terminate), Ok(mut hangup)) = (
            signal(SignalKind::terminate()),
            signal(SignalKind::hangup()),
        ) else {
            tracing::error!("could not listen for termination signals");
            return;
        };
        tokio::select! {
            _ = terminate.recv() => {}
            _ = hangup.recv() => {}
        }
        // First, in case the event loop is stuck and never reaches `Exit`.
        diagnostics::end_session();
        app.exit(0);
        tokio::time::sleep(SIGNAL_EXIT_LIMIT).await;
        #[expect(
            clippy::exit,
            reason = "a stuck event loop must not make the app ignore the signal"
        )]
        std::process::exit(0);
    });
}

/// GTK's messages for a closed Wayland connection. Not its protocol errors:
/// those can be this app's fault, so they still count as an abnormal exit.
#[cfg(target_os = "linux")]
fn is_display_gone(message: &str) -> bool {
    let closed = [libc::EPIPE, libc::ECONNRESET].map(|code| {
        let text = std::io::Error::from_raw_os_error(code).to_string();
        text.split(" (os error")
            .next()
            .unwrap_or_default()
            .to_owned()
    });
    message == "Lost connection to Wayland compositor."
        || [
            "Error reading events from display: ",
            "Error flushing display: ",
        ]
        .iter()
        .filter_map(|prefix| message.strip_prefix(prefix))
        .any(|reason| closed.iter().any(|text| text == reason))
}

/// The compositor can go before the app is told to stop, as when logging out.
/// GTK then logs a message and calls `_exit`, so this is the only chance to
/// say that it was not a crash. On X11 it exits without a message.
#[cfg(target_os = "linux")]
fn end_session_with_display() {
    // GTK uses structured logging, which skips handlers set for a domain. A
    // writer can be set only once per process.
    gtk::glib::log_set_writer_func(|level, fields| {
        let field = |key| fields.iter().find(|field| field.key() == key)?.value_str();
        if field("GLIB_DOMAIN") == Some("Gdk") && field("MESSAGE").is_some_and(is_display_gone) {
            diagnostics::end_session();
        }
        gtk::glib::log_writer_default(level, fields)
    });
}

/// How long a closing app may wait for the problem history to be written.
const DIAGNOSTICS_FLUSH: std::time::Duration = std::time::Duration::from_millis(500);

fn storage_problem(error: &OpenError) -> Problem {
    match error {
        OpenError::NewerSchema { .. } => Problem::new(ProblemCode::NewerSchema),
        OpenError::Backup { .. } => Problem::new(ProblemCode::BackupFailed),
        OpenError::Sqlite(_) => Problem::new(ProblemCode::OpenFailed),
    }
}

/// Startup aborts when the store cannot open, and a release build on Windows
/// has no console, so the reason also goes out as a desktop notification: it
/// is the one surface that exists before any window does and outlives the
/// process. Returns the setup error.
fn store_unavailable(app: &tauri::AppHandle, path: &std::path::Path, error: &OpenError) -> String {
    use tauri_plugin_notification::NotificationExt;
    diagnostics::record(storage_problem(error));
    diagnostics::flush(DIAGNOSTICS_FLUSH);
    diagnostics::expect_startup_failure();
    let (title, body) = match error {
        OpenError::NewerSchema { .. } => (
            "Update TennoWorth to open your data",
            "Your TennoWorth data was saved by a newer version of TennoWorth. \
             Install the latest version to open it. Your data has not been changed."
                .to_string(),
        ),
        OpenError::Backup { path, .. } => (
            "TennoWorth could not start",
            format!(
                "It could not back up your data before upgrading it, so it left \
                 the data unchanged. Check the free space and permissions of {}.",
                path.parent().unwrap_or(path).display()
            ),
        ),
        OpenError::Sqlite(e) => (
            "TennoWorth could not start",
            format!("It could not open its data: {e}"),
        ),
    };
    let message = format!("opening state DB {}: {error}", path.display());
    tracing::error!("{message}");
    match app.notification().builder().title(title).body(body).show() {
        // The plugin delivers on a background task with no completion signal,
        // and the abort that follows would end the process before it runs.
        Ok(()) => std::thread::sleep(std::time::Duration::from_secs(2)),
        Err(e) => tracing::warn!("could not show the startup failure notification: {e}"),
    }
    message
}

/// Checks crash records in a release build. Only a build compiled with
/// `TENNOWORTH_CRASH_TEST_BUILD=1` can be made to crash, so no released one can.
/// The message stands in for a secret: none of the app's files may hold it.
#[expect(clippy::panic, reason = "crashing is what the test build is for")]
fn crash_if_testing() {
    const MESSAGE: &str = "eyJhbGciOi.fake.token";
    if option_env!("TENNOWORTH_CRASH_TEST_BUILD") != Some("1") {
        return;
    }
    match std::env::var("TENNOWORTH_CRASH_TEST").as_deref() {
        Ok("main") => panic!("{MESSAGE}"),
        Ok("worker") => {
            let _ = std::thread::spawn(|| panic!("{MESSAGE}")).join();
        }
        _ => {}
    }
}

pub(crate) fn run(publish_access_changes: fn(tauri::AppHandle)) {
    diagnostics::install_panic_hook();
    // Before any network call: every WFM request identifies as this app +
    // version (WFM's rules require a descriptive User-Agent).
    wfm_trading::set_app_identity("tennoworth-desktop", env!("CARGO_PKG_VERSION"));
    // No WebKit env shims for AppImage runs: the historical EGL abort on
    // rolling Mesa was root-caused (2026-08-20) to the bundle carrying
    // ubuntu's libwayland-* - fixed by stripping them at bundle time in
    // release-desktop.yml. A WEBKIT_DISABLE_DMABUF_RENDERER=1 shim was tried
    // here first and measurably did NOT help (same abort with it set), so it
    // does not ship.
    let probe = crate::shell::probe::enabled();
    if probe {
        crate::services::trading::trades::shorten_claim_wait();
    }
    let ocr_boot_probe = std::env::var_os("TENNOWORTH_OCR_BOOT_PROBE").is_some();
    let runtag = std::env::var("TENNOWORTH_RUNTAG").unwrap_or_else(|_| "na".into());

    #[allow(
        clippy::expect_used,
        reason = "a failure at the end of main must terminate with Tauri's diagnostic"
    )]
    #[allow(
        clippy::exit,
        reason = "tauri::generate_context expands to process::exit for invalid build context"
    )]
    tauri::Builder::default()
        // MUST be registered first - the plugin has to claim the single-instance
        // lock before anything else initialises, or a second launch does real
        // work (opening the DB, building a webview) before being told to quit.
        //
        // Closing the window hides to tray rather than exiting, so a relaunch
        // would otherwise start a rival process against the same SQLite file.
        // Re-show the window we already have instead.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            crate::shell::tray::show_main_window(app);
        }))
        .plugin(crate::shell::webview_failures::plugin())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, _shortcut, event| {
                if event.state() == ShortcutState::Pressed {
                    let _ = overlay::trigger_capture(app, "hotkey");
                }
            })
            .build())
        .manage(crate::shell::tray::TrayState::default())
        .manage(crate::overlay::notice::NoticeState::default())
        .manage(crate::services::watches::offer::OfferState::default())
        .manage(crate::shell::update::UpdateState::default())
        .manage(crate::shell::update_notes::MainWindowFocus::default())
        // Registered before any window exists, so the first focus event of the
        // main window is not missed; update notes wait on it.
        .on_window_event(|window, event| {
            if let Some(focus) = window.try_state::<crate::shell::update_notes::MainWindowFocus>() {
                focus.observe(window.label(), event);
            }
        })
        .manage(Arc::new(WfmSession::new()))
        // Item pictures by slug (`art://localhost/<slug>`, or `large/<slug>`
        // for the picture viewer); the lookup may hit
        // the network, so it runs off the webview's thread.
        .register_asynchronous_uri_scheme_protocol("art", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let path = request.uri().path().to_string();
            tauri::async_runtime::spawn_blocking(move || {
                let store = app.try_state::<crate::services::market::art::ArtStore>();
                responder.respond(crate::services::market::art::respond(store.as_deref(), &path));
            });
        })
        .invoke_handler(tauri::generate_handler![
            crate::commands::diagnostics::component_states,
            crate::commands::diagnostics::report_frontend_failure,
            crate::commands::diagnostics::take_crash_notice,
            crate::commands::diagnostics::get_diagnostics,
            crate::commands::diagnostics::set_diagnostics_enabled,
            crate::commands::diagnostics::clear_diagnostics,
            crate::shell::app_icon::set_app_icon,
            crate::shell::update_notes::update_notes,
            crate::shell::update_notes::acknowledge_update_notes,
            crate::shell::update_notes::update_notes_can_present,
            health,
            crate::services::telemetry::usage::get_usage_preferences,
            crate::services::telemetry::usage::set_usage_preferences,
            crate::services::telemetry::reports::get_price_report_preferences,
            crate::services::telemetry::reports::set_price_report_preferences,
            crate::services::telemetry::reports::erase_price_reports,
            crate::services::telemetry::reports::get_roll_votes,
            crate::services::telemetry::reports::include_riven_sales,
            crate::services::telemetry::reports::send_roll_vote,
            crate::services::telemetry::reports::community::community_riven_prices,
            crate::commands::auth::wfm_access_status,
            crate::commands::domain::evaluate_domain,
            crate::commands::inventory::scan_inventory,
            crate::commands::inventory::import_snapshot,
            crate::commands::auto_scan::get_auto_scan_settings,
            crate::commands::auto_scan::update_auto_scan_settings,
            crate::commands::auto_scan::auto_scan_status,
            crate::commands::auto_scan::set_auto_scan_hold,
            crate::commands::presence::presence_status,
            crate::commands::presence::set_presence,
            crate::commands::presence::update_presence_settings,
            crate::commands::presence::follow_game_now,
            crate::commands::settings::get_setting,
            crate::commands::settings::set_setting,
            crate::commands::settings::protection_state,
            crate::commands::settings::save_protection_plan,
            crate::commands::settings::get_keep_copies,
            crate::commands::settings::set_keep_copies,
            crate::commands::settings::list_snapshots,
            crate::commands::market::cached_market,
            crate::commands::market::get_announcements,
            crate::commands::market::refresh_market,
            crate::commands::market::top_sellables,
            crate::commands::market::live_top_prices,
            crate::commands::market::riven_comps,
            crate::commands::market::cached_history,
            crate::commands::market::refresh_history,
            crate::services::notifications::list_notifications,
            crate::services::notifications::mark_notifications_read,
            crate::services::notifications::clear_notifications,
            crate::services::notifications::get_notification_preferences,
            crate::services::notifications::set_notification_preferences,
            crate::services::notifications::test_notification,
            crate::commands::watches::list_watches,
            crate::commands::watches::add_watch,
            crate::commands::watches::delete_watch,
            crate::commands::watches::check_watches_now,
            crate::services::watches::offer::latest_watch_offer,
            crate::services::watches::offer::dismiss_watch_offer,
            crate::services::watches::offer::copy_watch_whisper,
            crate::services::clipboard::copy_text,
            crate::services::watches::offer::recheck_watch_offer,
            crate::commands::trades::list_trades,
            crate::commands::trades::eelog_status,
            crate::commands::trades::set_trade_reading,
            crate::commands::trades::listing_outcomes,
            crate::commands::trades::set_listing_outcomes,
            crate::commands::trades::set_auto_close,
            crate::commands::trades::trade_session_state,
            crate::commands::market::tray_state,
            crate::commands::market::item_text,
            crate::shell::update::check_update,
            crate::shell::update::update_status,
            crate::shell::update::install_update,
            crate::shell::update::restart_app,
            crate::commands::auth::wfm_auth_status,
            crate::commands::auth::wfm_login,
            crate::commands::auth::wfm_login_cancel,
            crate::commands::auth::wfm_login_with_token,
            crate::commands::auth::unlock_jwt,
            crate::commands::auth::wfm_logout,
            crate::commands::listing::submit_plan,
            crate::commands::listing::cancel_plan,
            crate::commands::listing::get_pending_plan,
            crate::commands::listing::discard_pending_plan,
            crate::commands::listing::resume_pending_plan,
            crate::commands::listing::fetch_orders,
            crate::commands::listing::update_order,
            crate::commands::listing::delete_order,
            crate::commands::listing::order_verdicts,
            crate::commands::listing::apply_quantity_fix,
            crate::commands::listing::bulk_visibility,
            crate::commands::reports::open_external_url,
            overlay::get_overlay_settings,
            overlay::update_overlay_settings,
            overlay::overlay_status,
            overlay::current_overlay_result,
            crate::overlay::notice::current_game_notice,
            overlay::preview_relic_overlay,
            overlay::setup_overlay_capture,
            overlay::scan_overlay_now,
            overlay::open_overlay_diagnostics,
            overlay::clear_overlay_diagnostics,
            crate::shell::probe::debug_write_login,
            crate::shell::probe::debug_seed_unlocked,
            crate::shell::probe::debug_post_scan,
            crate::shell::probe::probe_report,
            crate::shell::probe::probe_exit
        ])
        .setup(move |app| {
            // Open the canonical SQLite store in the platform app-data dir and
            // hand it to the command layer as managed state. A failure here is
            // unrecoverable (the store is canonical) - abort startup with a
            // clear message rather than run with silent, ephemeral state.
            let data_dir = app
                .path()
                .app_data_dir()
                .map_err(|e| format!("resolving app data dir: {e}"))?;
            std::fs::create_dir_all(&data_dir)
                .map_err(|e| format!("creating app data dir {}: {e}", data_dir.display()))?;
            // Before anything that can fail, the database included.
            diagnostics::start(&data_dir);
            #[cfg(target_os = "linux")]
            {
                exit_on_signals(app.handle());
                end_session_with_display();
            }
            crash_if_testing();
            if !probe && !ocr_boot_probe {
                if let Err(error) = wfm_client::policy::start(&data_dir, wfm_client::policy::Component::Desktop) {
                    let restrictions = wfm_client::governor::Restrictions { pause_all: true, ..Default::default() };
                    let _ = wfm_client::governor::process().apply_policy(u64::MAX, error.to_string(), restrictions);
                }
            }
            let db_path = data_dir.join("tennoworth.db");
            let profile_existed = db_path.exists();
            let store = Db::open(&db_path).map_err(|e| store_unavailable(app.handle(), &db_path, &e))?;
            app.manage(crate::services::inventory::auto_scan::AutoScanState::from_db(&store));
            app.manage(crate::services::wfm::presence::PresenceState::from_db(&store));
            app.manage(store);
            crate::services::telemetry::usage::start(app.handle().clone());
            crate::services::telemetry::reports::start(app.handle().clone());
            crate::shell::update_notes::initialize(app.handle(), profile_existed);
            publish_access_changes(app.handle().clone());

            let overlay_state =
                overlay::OverlayState::new(&app.handle().clone(), &app.state::<Db>());
            app.manage(overlay_state);
            overlay::register_configured_shortcut(&app.handle().clone());
            overlay::prepare_configured_language(&app.handle().clone());
            let in_game = crate::services::notifications::InGameDelivery::default();
            let notice_app = app.handle().clone();
            in_game.install(move |request| overlay::notice::deliver(&notice_app, request));
            app.manage(in_game);
            let game_events = Arc::new(GameEvents::default());
            let overlay_app = app.handle().clone();
            game_events.subscribe(move |event| match event {
                GameEvent::LogLine(line) => overlay::handle_log_line(&overlay_app, line),
                GameEvent::RecentLog(text) => overlay::handle_log_snapshot(&overlay_app, text),
            });
            // Scans, holds and checks the log calls for the moment it reports them.
            let reaction_app = app.handle().clone();
            game_events.subscribe(move |event| {
                if let GameEvent::LogLine(line) = event {
                    crate::services::game_log::reactions::react(&reaction_app, line);
                }
            });
            // Trade presence follows the game from its login and shutdown lines.
            let presence_app = app.handle().clone();
            game_events.subscribe(move |event| {
                if let GameEvent::LogLine(line) = event {
                    if let Some(presence) = presence_app.try_state::<crate::services::wfm::presence::PresenceState>() {
                        presence.game_line(line);
                    }
                }
            });

            if ocr_boot_probe {
                match overlay::ocr_boot_probe(app.state::<overlay::OverlayState>()) {
                    Ok(()) => {
                        let evidence = format!(
                            "OCR_BOOT_PROBE_OK backend={}\n",
                            crate::vision::capture::capture_backend_name()
                        );
                        if let Some(path) =
                            std::env::var_os("TENNOWORTH_OCR_BOOT_PROBE_OUT")
                        {
                            std::fs::write(path, &evidence)?;
                        }
                        print!("{evidence}");
                        // Finish outside setup so its initialization locks unwind
                        // before the headless probe tears down native resources.
                        return Ok(());
                    }
                    Err(error) => return Err(error.into()),
                }
            }

            // Probe boot mode: verify the Rust boot path - DB, market cache,
            // definitions fetch - then exit BEFORE the webview exists. The
            // GitHub runner's non-interactive session cannot initialize
            // WebView2 (the full probe hangs there on every run), so the
            // runner gate (ui-smoke.yml) verifies everything up to the window
            // this way, and the interactive probe runs locally via
            // scripts/probe-smoke-linux.sh.
            let boot_probe = probe && std::env::var_os("TENNOWORTH_PROBE_BOOT").is_some();

            // The C4 market cache lives next to the DB in the same app-data dir.
            // Unlike the DB, a missing/unreadable cache is never fatal - the
            // bundled snapshot is the floor - so this can't fail startup.
            // C7: scan definitions live in the same dir. Kicked off before the
            // window exists and never awaited - a scan that beats it simply uses
            // the compiled-in patterns, which is the correct fallback and not
            // worth delaying startup for. reqwest::blocking must not run on an
            // async worker, hence spawn_blocking rather than spawn.
            if !boot_probe {
                let defs_dir = data_dir.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    let out = install_definitions(&defs_dir);
                    if out.installed {
                        tracing::info!(
                            "scan definitions installed (fetched={}, rejected={})",
                            out.fetched,
                            out.rejected.len()
                        );
                    }
                });
            }

            if boot_probe {
                let out = install_definitions(&data_dir);
                println!(
                    "PROBE_BOOT_OK defs_installed={} defs_fetched={} defs_rejected={}",
                    out.installed, out.fetched, out.rejected.len()
                );
                std::process::exit(0);
            }

            app.manage(crate::services::market::art::ArtStore::new(data_dir.join("item-art")));
            app.manage(crate::services::market::item_text::TextStore::new(data_dir.join("item-art")));
            app.manage(MarketCache::new(data_dir));

            let (frame_width, frame_height) = window_size::frame();
            let mut b = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                // productName, so a dev or test identity is told apart in the taskbar.
                .title(app.package_info().name.clone())
                .inner_size(window_size::WIDTH + frame_width, window_size::HEIGHT + frame_height)
                .min_inner_size(window_size::MIN_WIDTH + frame_width, window_size::MIN_HEIGHT + frame_height)
                // The status strip is the title bar (WindowControls.svelte), so
                // the window looks the same on Windows and every Linux desktop.
                // On Windows the shadow adds the outline and Windows 11's
                // rounded corners. Linux draws neither for a frameless window,
                // so there the window is transparent and the page insets
                // itself to draw its own shadow and outline (app.css,
                // "Frameless window").
                .decorations(false)
                .shadow(true);
            #[cfg(target_os = "linux")]
            {
                b = b.transparent(true);
            }
            // Without an explicit icon the window (and its taskbar/switcher
            // entry) falls back to a generic WM avatar. The App icon setting's
            // last applied colour, so the window opens in it.
            let icon_colour = crate::shell::app_icon::stored(&app.state::<Db>());
            if let Some(icon) = icon_colour.window_image(app.handle()) {
                b = b.icon(icon)?;
            }
            if probe {
                b = b.initialization_script(crate::shell::probe::build_probe_script(&runtag));
                // CI runs the app under the probe in a non-interactive session
                // where Chromium's GPU process can hang WebView2 init (ui-smoke
                // hung there on every runner run). The probe is the only caller
                // that wants this - shipping it to real users would trade a
                // rare hang for degraded rendering.
                b = b.additional_browser_args("--disable-gpu --no-first-run --disable-extensions");
            }
            let w = b.build()?;
            // gamescope letterboxes a window smaller than its output rather
            // than stretching it, so Gaming Mode gets the whole screen.
            if crate::gamescope::active() {
                let _ = w.set_fullscreen(true);
            } else {
                window_size::fit_to_screen(&w);
            }
            // The builder's icon is the small one; Windows' taskbar needs the big one too.
            #[cfg(windows)]
            crate::shell::app_icon::apply_to_window(&w, icon_colour, app.handle());
            overlay::prewarm_overlay_window(&app.handle().clone());
            #[cfg(feature = "dev-harness")]
            super::devctl::start(app.handle());

            // Desktop window lifecycle: closing the window HIDES it to the tray
            // instead of quitting - only the tray's "Quit" (app.exit) actually
            // exits. Single-instance is assumed, so re-showing is "Open". The
            // first close-with-tray emits a hint so the SPA can show its once-
            // ever "still running in the tray" banner; the AtomicBool caps that
            // to once per session.
            let hint_sent = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let w_for_close = w.clone();
            let app_for_hint = app.handle().clone();
            w.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = w_for_close.hide();
                    if !hint_sent.swap(true, Ordering::Relaxed)
                        && app_for_hint.tray_by_id("main").is_some()
                    {
                        let _ = app_for_hint.emit(crate::shell::tray::EVENT_TRAY_HINT, ());
                    }
                }
            });

            // Tray is best-effort (Linux is de-scoped to best-effort behind
            // libayatana; a forced-failure hook exists for testing). A failure
            // is logged and swallowed - window + notifications carry on.
            if let Err(e) = crate::shell::tray::init_tray(&app.handle().clone()) {
                tracing::warn!("tray unavailable, continuing without it: {e}");
            }

            // EE.log tailer: trade detection → ledger + notification +
            // auto-close of the sold WFM listing (see trades.rs). Read-only on
            // the game's own log. Not in probe runs.
            //
            // The recorder is created before the tailer and handed to it, so a
            // surface that mounts after a pause can still ask what is true.
            let recording = crate::services::game_log::recording::Recorder::new();
            // Managed before the tailer starts: it publishes the path here
            // once it finds the log.
            app.manage(crate::services::game_log::state::EeLogState::new(
                recording.clone(),
            ));
            if !probe {
                crate::services::trading::trades::start_tailer(
                    app.handle().clone(),
                    recording,
                    game_events,
                );
            }

            // Price-watch checker: a background pass every CHECK_INTERVAL
            // over the user's watches (see watches/poll.rs). Not in probe runs -
            // the probe must not make WFM calls on a timer.
            if !probe {
                crate::services::watches::poll::start_checker(app.handle().clone());
                crate::services::notifications::reminders::start(app.handle().clone(), |app| {
                    crate::shell::tray::rebuild_tray(app);
                });
                // Fast path beside the poll: WFM's live order stream fires a
                // matching watch in seconds (see watches/stream.rs).
                crate::services::watches::stream::start_stream(app.handle().clone());
                // Automatic scanning is off by default; the loop only idles
                // until the user turns it on (see auto_scan.rs). Not in probe
                // runs - the probe must not scan on a timer.
                crate::services::inventory::auto_scan::start(
                    app.handle().clone(),
                    crate::shell::tray::post_scan_surfaces,
                );
                // The user's warframe.market status (see presence.rs). Not in
                // probe runs - the probe must not change an account's status.
                crate::services::wfm::presence::start(app.handle().clone(), crate::shell::tray::refresh_presence);
            }

            // C5: launch update check, off the main thread so it can never
            // block startup. No install from here - a found update only stores
            // status + emits `update-available`; the SPA asks the user (or,
            // with automatic updates on, installs it), and only the SPA invokes
            // install_update. Any
            // failure inside check() (offline, bad manifest) already reads as
            // "no update", so this task cannot take the app down.
            let update_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                crate::shell::update::check_and_emit(&update_handle).await;
            });

            if probe {
                let mut so = std::io::stdout();
                match w.url() {
                    Ok(u) => {
                        let _ = writeln!(so, "PROBE_WEBVIEW_URL {u}");
                    }
                    Err(e) => {
                        let _ = writeln!(so, "PROBE_WEBVIEW_URL_ERR {e}");
                    }
                }
                let _ = writeln!(so, "PROBE_ENABLED true");
                let _ = so.flush();
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(move |app, event| {
            // What TennoWorth kept up must not outlive it: say Invisible first.
            if matches!(event, tauri::RunEvent::Exit) {
                diagnostics::end_session();
                if let Some(presence) = app.try_state::<crate::services::wfm::presence::PresenceState>() {
                    presence.shutdown();
                }
                diagnostics::flush(DIAGNOSTICS_FLUSH);
            }
            if ocr_boot_probe && matches!(event, tauri::RunEvent::Ready) {
                app.cleanup_before_exit();
                #[allow(clippy::exit, reason = "the headless OCR probe has no windows; Windows SSH can stall after asynchronous ExitRequested")]
                std::process::exit(0);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn only_a_closed_display_connection_is_an_intended_exit() {
        let reason = |code| {
            let text = std::io::Error::from_raw_os_error(code).to_string();
            text.split(" (os error").next().unwrap().to_owned()
        };
        let reading = |code| format!("Error reading events from display: {}", reason(code));
        assert!(is_display_gone(&reading(libc::ECONNRESET)));
        assert!(is_display_gone(&reading(libc::EPIPE)));
        assert!(is_display_gone(&format!(
            "Error flushing display: {}",
            reason(libc::EPIPE)
        )));
        assert!(is_display_gone("Lost connection to Wayland compositor."));
        assert!(!is_display_gone(&reading(libc::EPROTO)));
        assert!(!is_display_gone(
            "Error 71 (Protocol error) dispatching to Wayland display."
        ));
        assert!(!is_display_gone(&reason(libc::EPIPE)));
    }

    #[test]
    fn a_database_that_cannot_open_maps_to_a_code() {
        let backup = OpenError::Backup {
            path: "/home/someone".into(),
            reason: "disk full".into(),
        };
        let newer = OpenError::NewerSchema {
            found: 2,
            supported: 1,
        };
        let sqlite = OpenError::Sqlite(rusqlite::Error::InvalidQuery);
        for (error, code) in [
            (&backup, ProblemCode::BackupFailed),
            (&newer, ProblemCode::NewerSchema),
            (&sqlite, ProblemCode::OpenFailed),
        ] {
            assert_eq!(storage_problem(error), Problem::new(code));
        }
    }
}

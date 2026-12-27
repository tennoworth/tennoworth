use super::*;
use SharingLevel::{Count, Diagnostics, Nothing, Prices};

struct Install {
    db: Db,
    sharing: Sharing,
    usage: Usage,
    prices: PriceReports,
    problems: Problems,
    dir: Option<tempfile::TempDir>,
}

/// The app after a restart, as [`start`] sets it up.
fn started_in(db: Db, dir: Option<tempfile::TempDir>) -> Install {
    let fallback = match &dir {
        Some(dir) => Fallback(dir.path().join("sharing-lowered.json")),
        None => Fallback(PathBuf::from("/nowhere/sharing-lowered.json")),
    };
    let closed = match &dir {
        Some(dir) => ClosedProperly(dir.path().join("sharing-closed")),
        None => ClosedProperly(PathBuf::from("/nowhere/sharing-closed")),
    };
    let cap = fallback.read();
    let [(_, count), (_, prices), (_, codes)] = allowed_at_start(&db, cap);
    Install {
        db,
        sharing: Sharing {
            state: Mutex::new(RunState {
                unsaved: cap.map(|level| Unsaved {
                    level,
                    survives_restart: true,
                }),
                closing: false,
            }),
            fallback,
            closed,
        },
        usage: Usage::new(true, count),
        prices: PriceReports::new(true, prices),
        problems: Problems::new(true, codes),
        dir,
    }
}

fn started(db: Db) -> Install {
    started_in(db, None)
}

const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn now() -> Timestamp {
    "2026-12-23T12:20:00Z".parse().unwrap()
}

impl Install {
    fn new() -> Self {
        started(Db::open_in_memory().unwrap())
    }
    fn kinds(&self) -> Kinds<'_> {
        Kinds {
            usage: &self.usage,
            prices: &self.prices,
            problems: &self.problems,
        }
    }
    fn choose(&self, level: SharingLevel) -> Result<(), String> {
        choose(&self.db, &self.sharing, &self.kinds(), level, now())
    }
    fn status(&self) -> SharingStatus {
        status(&self.db, &self.sharing, &self.kinds())
    }
    fn on(&self) -> (bool, bool, bool) {
        let status = self.status();
        (status.count, status.prices, status.diagnostics)
    }
    fn setting(&self, key: &str) -> Option<String> {
        self.db.get_setting(key).unwrap()
    }
    fn restart(self) -> Self {
        started_in(self.db, self.dir)
    }
}

const LEVELS: [(SharingLevel, (bool, bool, bool)); 4] = [
    (Nothing, (false, false, false)),
    (Count, (true, false, false)),
    (Prices, (true, true, false)),
    (Diagnostics, (true, true, true)),
];

#[test]
fn a_new_install_shares_nothing_and_has_not_chosen() {
    let status = Install::new().status();
    assert_eq!(status.level, Some(Nothing));
    assert!(!status.chosen && !status.count && !status.prices);
    assert!(!status.rivens && !status.diagnostics);
}

#[test]
fn every_level_shares_exactly_what_it_covers_from_every_other_and_after_a_restart() {
    for (from, _) in LEVELS {
        for (to, shared) in LEVELS {
            let install = Install::new();
            install.choose(from).unwrap();
            install.choose(to).unwrap();
            assert_eq!(install.on(), shared, "{from:?} to {to:?}");
            let install = install.restart();
            assert_eq!(install.on(), shared, "{from:?} to {to:?} restarted");
            assert_eq!(install.status().level, Some(to));
            assert!(install.status().chosen);
            assert_eq!(install.status().rivens, shared.1);
        }
    }
}

/// A write refused at any of the stored choices.
#[test]
fn a_failed_save_never_shares_more_than_before_or_than_chosen() {
    for (from, before) in LEVELS {
        for (to, wanted) in LEVELS {
            if from == to {
                continue;
            }
            for key in [
                "usage.consent-v1",
                "reports.sales-consent-v1",
                "reports.riven-sales-consent-v1",
                "diagnostics.sharing-consent-v1",
                "sharing.chosen-v1",
            ] {
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("state.db");
                let install = started(Db::open(&path).unwrap());
                install.choose(from).unwrap();
                let conn = rusqlite::Connection::open(&path).unwrap();
                conn.execute_batch(&format!(
                    "CREATE TRIGGER refuse BEFORE INSERT ON setting WHEN NEW.key='{key}'
                     BEGIN SELECT RAISE(ABORT,'test'); END;"
                ))
                .unwrap();
                if install.choose(to).is_ok() {
                    // Raising past a kind already on does not store it again.
                    assert_eq!(install.on(), wanted, "{from:?} to {to:?}, {key}");
                    continue;
                }
                let both = (
                    before.0 && wanted.0,
                    before.1 && wanted.1,
                    before.2 && wanted.2,
                );
                assert_eq!(install.on(), both, "{from:?} to {to:?}, {key}");
                // All or nothing: what is stored is still the earlier choice.
                assert_eq!(install.restart().on(), before, "{from:?} to {to:?}, {key}");
            }
        }
    }
}

#[test]
fn prices_without_the_count_stay_that_way_until_a_level_is_chosen() {
    let db = Db::open_in_memory().unwrap();
    for (key, value) in [
        ("reports.sales-consent-v1", "true"),
        ("reports.riven-sales-consent-v1", "true"),
        ("reports.sales-since-v1", "1000"),
        ("reports.key-v1", KEY),
        ("reports.sales-mark-v1", "7"),
    ] {
        db.set_setting(key, value).unwrap();
    }
    let install = started(db);
    assert_eq!(install.status().level, None);
    assert_eq!(install.on(), (false, true, false));
    let install = install.restart();
    assert_eq!(install.on(), (false, true, false));
    assert_eq!(install.setting("usage.consent-v1"), None);

    install.choose(Diagnostics).unwrap();
    assert_eq!(install.on(), (true, true, true));
    // Sales not sent yet are still waiting where they were.
    assert_eq!(install.setting("reports.sales-mark-v1").unwrap(), "7");
    assert_eq!(install.setting("reports.sales-since-v1").unwrap(), "1000");
}

#[test]
fn an_old_price_consent_covers_riven_sales_only_once_the_player_agrees() {
    let db = Db::open_in_memory().unwrap();
    db.set_setting("usage.consent-v1", "true").unwrap();
    db.set_setting("reports.sales-consent-v1", "true").unwrap();
    let install = started(db);
    assert_eq!(install.status().level, Some(Prices));
    assert!(!install.status().rivens);
    let install = install.restart();
    assert!(!install.status().rivens, "a restart is not consent");
    // Settings says they stay unsent until the player includes them.
    install.choose(Diagnostics).unwrap();
    assert!(!install.status().rivens, "nor is a higher level");
    install.choose(Prices).unwrap();
    assert!(!install.status().rivens);
    reports::include_rivens(&install.db, &install.prices, now()).unwrap();
    assert!(install.status().rivens);
    assert_eq!(install.status().level, Some(Prices));
}

#[test]
fn diagnostics_start_after_the_choice_and_again_after_each_new_one() {
    let since = |install: &Install| -> i64 {
        let queue = install.setting("diagnostics.sharing-queue-v1").unwrap();
        serde_json::from_str::<serde_json::Value>(&queue).unwrap()["since"]
            .as_i64()
            .unwrap()
    };
    let one_o_clock = "2026-12-23T13:00:00Z".parse::<Timestamp>().unwrap();
    let install = Install::new();
    install.choose(Diagnostics).unwrap();
    assert_eq!(since(&install) * 3600, one_o_clock.as_second());

    // Choosing it again changes nothing; leaving and coming back starts over.
    let later = "2026-12-24T08:00:00Z".parse::<Timestamp>().unwrap();
    let again = |level| {
        choose(
            &install.db,
            &install.sharing,
            &install.kinds(),
            level,
            later,
        )
    };
    again(Diagnostics).unwrap();
    assert_eq!(since(&install) * 3600, one_o_clock.as_second());
    again(Prices).unwrap();
    assert_eq!(since(&install), i64::MAX);
    again(Diagnostics).unwrap();
    assert_eq!(since(&install) * 3600, later.as_second());
}

#[test]
fn nothing_can_be_turned_on_where_sharing_is_unavailable_but_nothing_can_be_chosen() {
    let mut install = Install::new();
    install.problems = Problems::new(false, false);
    for level in [Count, Prices, Diagnostics] {
        assert!(install.choose(level).is_err());
        assert_eq!(install.on(), (false, false, false));
        assert_eq!(install.setting("usage.consent-v1"), None);
    }
    assert!(!install.status().available && !install.status().chosen);
    install.choose(Nothing).unwrap();
}

/// Settings that refuse every write, with a data directory that takes files or
/// does not.
struct Refusing {
    install: Install,
    conn: rusqlite::Connection,
    _db: tempfile::TempDir,
}

fn refusing(from: SharingLevel, files: bool) -> Refusing {
    let db = tempfile::tempdir().unwrap();
    let path = db.path().join("state.db");
    let dir = files.then(|| tempfile::tempdir().unwrap());
    let install = started_in(Db::open(&path).unwrap(), dir);
    install.choose(from).unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    let this = Refusing {
        install,
        conn,
        _db: db,
    };
    this.refuse(true);
    this
}

impl Refusing {
    fn refuse(&self, refuse: bool) {
        self.conn
            .execute_batch(if refuse {
                "CREATE TRIGGER refuse BEFORE INSERT ON setting BEGIN SELECT RAISE(ABORT,'test'); END;"
            } else {
                "DROP TRIGGER refuse;"
            })
            .unwrap();
    }
    fn restart(mut self) -> Self {
        self.install = self.install.restart();
        self
    }
    fn keep(&self) {
        let install = &self.install;
        keep(&install.db, &install.sharing, &install.kinds(), now());
    }
}

#[test]
fn a_lower_level_the_settings_refuse_stays_lower_after_a_restart() {
    for (to, wanted) in LEVELS.into_iter().take(3) {
        let it = refusing(Diagnostics, true);
        assert!(it.install.choose(to).is_err());
        let kept = Some(Unsaved {
            level: to,
            survives_restart: true,
        });
        assert_eq!(it.install.status().unsaved, kept);
        let it = it.restart();
        assert_eq!(it.install.on(), wanted, "{to:?}");
        assert_eq!(it.install.status().unsaved, kept);
        it.keep();
        assert_eq!(it.install.status().unsaved, kept, "still refused");
        it.refuse(false);
        it.keep();
        assert_eq!(it.install.status().unsaved, None);
        assert!(it.install.status().chosen);
        let it = it.restart();
        assert_eq!(it.install.on(), wanted, "{to:?} stored");
        assert_eq!(it.install.status().unsaved, None);
        it.install.choose(Diagnostics).unwrap();
        assert_eq!(it.restart().install.on(), (true, true, true));
    }
}

#[test]
fn a_lower_level_nowhere_can_keep_says_so_until_one_can() {
    let it = refusing(Diagnostics, false);
    assert!(it.install.choose(Count).is_err());
    let lost = |level| {
        Some(Unsaved {
            level,
            survives_restart: false,
        })
    };
    assert_eq!(it.install.status().unsaved, lost(Count));
    assert!(traceless(&it.install.db, it.install.status().unsaved));
    // A choice that also fails never loosens the one before it.
    assert!(it.install.choose(Nothing).is_err());
    assert!(it.install.choose(Prices).is_err());
    assert_eq!(it.install.status().unsaved, lost(Nothing));
    assert_eq!(it.install.on(), (false, false, false));
    it.keep();
    assert_eq!(it.install.status().unsaved, lost(Nothing));
    it.refuse(false);
    it.keep();
    assert_eq!(it.install.status().unsaved, None);
    assert_eq!(it.restart().install.on(), (false, false, false));
}

const SINCE: &str = "reports.sales-since-v1";

fn at(time: &str) -> Timestamp {
    format!("2026-12-23T{time}:00Z").parse().unwrap()
}

/// One install over several runs, each with its own clock.
struct Runs {
    it: Refusing,
}

impl Runs {
    fn sharing(level: SharingLevel) -> Self {
        let it = refusing(level, true);
        it.refuse(false);
        let runs = Self { it };
        runs.keep("12:20");
        runs
    }
    fn step(&self, step: fn(&Db, &Sharing, &Kinds, Timestamp), time: &str) {
        let install = &self.it.install;
        step(&install.db, &install.sharing, &install.kinds(), at(time));
    }
    fn keep(&self, time: &str) {
        self.step(keep, time);
    }
    fn close(&self, time: &str) {
        self.step(close, time);
    }
    fn next(mut self, time: &str) -> Self {
        self.it = self.it.restart();
        self.it.install.prices.trust(false);
        self.keep(time);
        self
    }
    /// No file can be written, as on a full disk; one can still be removed.
    fn files(&self, writable: bool) {
        let dir = self.it.install.dir.as_ref().unwrap().path();
        for name in ["sharing-lowered.json", "sharing-closed"] {
            let blocker = dir.join(format!(".{name}.tmp"));
            let _ = std::fs::remove_dir_all(&blocker);
            if !writable {
                std::fs::create_dir_all(blocker.join("full")).unwrap();
            }
        }
        assert_eq!(
            write_atomic(&dir.join("sharing-closed"), b"").is_ok(),
            writable
        );
        let _ = std::fs::remove_file(dir.join("sharing-closed"));
    }
    fn since(&self) -> String {
        let since = self.it.install.setting(SINCE).unwrap();
        let since = Timestamp::from_second(since.parse().unwrap()).unwrap();
        since.strftime("%H:%M").to_string()
    }
    fn sends_sales(&self) -> bool {
        let install = &self.it.install;
        install.prices.is_on() && reports::sendable(&install.db, &install.prices)
    }
}

#[test]
fn sales_waiting_or_made_while_closed_are_sent_only_after_a_proper_close() {
    let runs = Runs::sharing(Prices);
    assert_eq!(runs.since(), "12:20");
    runs.close("12:30");
    // The process can take a few seconds to go, and the minute can fall in it.
    runs.keep("12:31");
    let runs = runs.next("14:00");
    assert!(runs.sends_sales());
    assert_eq!(runs.since(), "12:20", "closed properly");
    let runs = runs.next("15:00");
    assert!(runs.sends_sales());
    assert_eq!(runs.since(), "15:00", "it was killed");
}

#[test]
fn a_stop_nothing_could_record_is_never_followed_by_its_sales() {
    let runs = Runs::sharing(Prices);
    runs.close("12:30");
    let runs = runs.next("13:00");
    // The disk is full: neither the settings nor a file takes the lower level.
    runs.files(false);
    runs.it.refuse(true);
    assert!(runs.it.install.choose(Nothing).is_err());
    assert!(!runs.it.install.status().unsaved.unwrap().survives_restart);
    runs.close("13:30");
    // Still full, so the next run cannot store its boundary either.
    let runs = runs.next("14:00");
    assert!(!runs.sends_sales());
    // Space is freed, and it closes before anything else happens.
    runs.it.refuse(false);
    runs.files(true);
    runs.close("14:10");
    let runs = runs.next("15:00");
    assert!(runs.sends_sales());
    assert_eq!(runs.since(), "14:10", "the stopped time stays out");
}

#[test]
fn a_run_whose_boundary_is_never_stored_does_not_vouch_for_the_next() {
    let runs = Runs::sharing(Prices).next("13:00");
    runs.it.refuse(true);
    let runs = runs.next("14:00");
    runs.close("14:10");
    let runs = runs.next("15:00");
    assert!(!runs.sends_sales());
    runs.it.refuse(false);
    runs.keep("15:01");
    assert!(runs.sends_sales());
    assert_eq!(runs.since(), "15:01");
}

#[test]
fn a_stop_while_closing_or_after_a_failed_update_takes_the_file_back() {
    let runs = Runs::sharing(Prices);
    runs.close("12:30");
    runs.files_full_but_closed();
    assert!(runs.it.install.choose(Nothing).is_err());
    runs.it.refuse(false);
    let runs = runs.next("13:00");
    assert_eq!(runs.since(), "13:00");

    runs.close("13:10");
    runs.step(reopen, "13:11");
    assert!(runs.sends_sales());
    assert_eq!(runs.since(), "13:00");
    // Killed later: the close before the update no longer counts.
    assert_eq!(runs.next("14:00").since(), "14:00");
}

/// An empty file can still fit where a level does not.
#[test]
fn a_lost_stop_is_not_vouched_for_and_nothing_is_stored_once_closed() {
    let runs = Runs::sharing(Prices);
    runs.close("12:30");
    runs.files_full_but_closed();
    let runs = runs.next("13:00");
    assert_eq!(runs.since(), "12:20");
    assert!(runs.it.install.choose(Nothing).is_err());
    runs.close("13:30");
    runs.it.refuse(false);
    runs.keep("13:31");
    assert!(runs.it.install.status().unsaved.is_some());
    assert_eq!(runs.next("14:00").since(), "14:00");
}

#[test]
fn a_file_that_could_not_be_deleted_never_vouches_for_a_lost_stop() {
    let runs = Runs::sharing(Prices);
    runs.close("12:30");
    runs.stuck(true);
    let runs = runs.next("13:00");
    assert!(!runs.sends_sales(), "it would vouch for this run too");
    runs.files_full_but_closed();
    assert!(runs.it.install.choose(Nothing).is_err());
    assert!(!runs.it.install.status().unsaved.unwrap().survives_restart);
    runs.stuck(false);
    runs.keep("13:01");
    runs.close("13:30");
    runs.it.refuse(false);
    let runs = runs.next("14:00");
    assert!(runs.sends_sales());
    assert_eq!(runs.since(), "14:00");
}

#[test]
fn a_repair_that_cannot_delete_the_file_says_so() {
    let runs = Runs::sharing(Prices);
    runs.close("12:30");
    runs.stuck(true);
    let runs = runs.next("13:00");
    let install = &runs.it.install;
    let fix = || repair(&install.db, &install.sharing, &install.kinds(), at("13:05"));
    assert!(fix().is_err());
    assert_eq!(install.status().blocked, [Prices]);
    runs.stuck(false);
    fix().unwrap();
    assert!(install.status().blocked.is_empty());
}

impl Runs {
    /// The file the last close left cannot be deleted; a directory in its place
    /// refuses the same way.
    fn stuck(&self, stuck: bool) {
        let file = &self.it.install.sharing.closed.0;
        if stuck {
            std::fs::remove_file(file).unwrap();
            std::fs::create_dir(file).unwrap();
        } else {
            std::fs::remove_dir(file).unwrap();
            std::fs::write(file, b"").unwrap();
        }
    }
    /// As [`Self::files`], but the file the close left stays.
    fn files_full_but_closed(&self) {
        let dir = self.it.install.dir.as_ref().unwrap().path();
        std::fs::create_dir_all(dir.join(".sharing-lowered.json.tmp").join("full")).unwrap();
        assert!(dir.join("sharing-closed").exists());
        self.it.refuse(true);
    }
}

#[test]
fn a_launch_that_never_sends_counts_as_stopped() {
    let since = |runs: &Runs| -> i64 {
        let queue = runs.it.install.setting("diagnostics.sharing-queue-v1");
        serde_json::from_str::<serde_json::Value>(&queue.unwrap()).unwrap()["since"]
            .as_i64()
            .unwrap()
    };
    let mut runs = Runs::sharing(Diagnostics);
    runs.close("12:30");
    runs.it = runs.it.restart();
    sit_out(&runs.it.install.db, &runs.it.install.sharing);
    assert_eq!(since(&runs), i64::MAX);
    let runs = runs.next("15:00");
    assert_eq!(runs.it.install.on(), (true, true, true));
    assert_eq!(runs.since(), "15:00");
    assert_eq!(since(&runs) * 3600, at("15:00").as_second());
    // A later minute does not move it.
    runs.keep("17:00");
    assert_eq!(since(&runs) * 3600, at("15:00").as_second());
}

#[test]
fn a_lost_stop_silences_the_history_only_if_codes_could_be_sent_later() {
    for (from, silent) in [(Prices, false), (Diagnostics, true)] {
        let it = refusing(from, false);
        assert!(it.install.choose(Nothing).is_err());
        let unsaved = it.install.status().unsaved;
        assert!(!unsaved.unwrap().survives_restart);
        assert_eq!(traceless(&it.install.db, unsaved), silent, "{from:?}");
    }
}

#[test]
fn a_repair_starts_over_from_now_and_turns_nothing_on() {
    let install = Install::new();
    install.choose(Prices).unwrap();
    // Prices without the count, as the separate switches allowed.
    install.db.set_setting("usage.consent-v1", "false").unwrap();
    install
        .db
        .set_setting("sharing.chosen-v1", "false")
        .unwrap();
    let install = install.restart();
    install.db.set_setting("reports.key-v1", "{").unwrap();
    assert_eq!(install.status().blocked, [Prices]);
    let repaired = |install: &Install, time: &str| {
        repair(&install.db, &install.sharing, &install.kinds(), at(time)).unwrap();
        assert!(install.status().blocked.is_empty());
    };
    repaired(&install, "16:00");
    assert_eq!(install.on(), (false, true, false));
    assert_eq!(install.status().level, None);
    assert!(!install.status().chosen);
    assert_eq!(
        install.setting(SINCE).unwrap(),
        at("16:00").as_second().to_string()
    );
    // Also when only the boundary could not be stored.
    install.prices.trust(false);
    assert_eq!(install.status().blocked, [Prices]);
    repaired(&install, "17:00");
    assert_eq!(
        install.setting(SINCE).unwrap(),
        at("17:00").as_second().to_string()
    );

    let codes = Install::new();
    codes.choose(Diagnostics).unwrap();
    codes
        .db
        .set_setting("diagnostics.sharing-queue-v1", "{")
        .unwrap();
    repaired(&codes, "16:00");
    assert_eq!(codes.on(), (true, true, true));
    let off = Install::new();
    repaired(&off, "16:00");
    assert_eq!(off.on(), (false, false, false));
}

#[test]
fn an_unreadable_fallback_file_shares_nothing() {
    let install = started_in(
        Db::open_in_memory().unwrap(),
        Some(tempfile::tempdir().unwrap()),
    );
    install.choose(Diagnostics).unwrap();
    std::fs::write(&install.sharing.fallback.0, "{").unwrap();
    assert_eq!(install.restart().on(), (false, false, false));
}

#[test]
fn problem_codes_need_the_count_and_the_prices_too() {
    for (count, prices) in [(false, false), (true, false), (false, true), (true, true)] {
        let db = Db::open_in_memory().unwrap();
        for (key, on) in [
            ("usage.consent-v1", count),
            ("reports.sales-consent-v1", prices),
            ("diagnostics.sharing-consent-v1", true),
        ] {
            db.set_setting(key, &on.to_string()).unwrap();
        }
        assert_eq!(started(db).on(), (count, prices, count && prices));
    }
}

#[test]
fn a_kind_that_cannot_send_says_so_until_the_level_is_chosen_again() {
    let install = Install::new();
    install.choose(Diagnostics).unwrap();
    assert!(install.status().blocked.is_empty());
    for (key, kind) in [
        ("reports.key-v1", Prices),
        ("reports.sales-mark-v1", Prices),
        ("diagnostics.sharing-queue-v1", Diagnostics),
    ] {
        install.db.set_setting(key, "{").unwrap();
        assert_eq!(install.status().blocked, [kind], "{key}");
        install.choose(Diagnostics).unwrap();
        assert!(install.status().blocked.is_empty(), "{key}");
    }
}

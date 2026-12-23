use super::*;
use SharingLevel::{Count, Diagnostics, Nothing, Prices};

struct Install {
    db: Db,
    sharing: Sharing,
    usage: Usage,
    prices: PriceReports,
    problems: Problems,
}

/// The app after a restart: what is on is what was stored.
fn started(db: Db) -> Install {
    let on = |key: &str| db.get_setting(key).unwrap().as_deref() == Some("true");
    let (count, prices, problems) = (
        on("usage.consent-v1"),
        on("reports.sales-consent-v1"),
        on("diagnostics.sharing-consent-v1"),
    );
    Install {
        db,
        sharing: Sharing::default(),
        usage: Usage::new(true, count),
        prices: PriceReports::new(true, prices),
        problems: Problems::new(true, problems),
    }
}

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
        status(&self.db, &self.kinds())
    }
    fn on(&self) -> (bool, bool, bool) {
        let status = self.status();
        (status.count, status.prices, status.diagnostics)
    }
    fn setting(&self, key: &str) -> Option<String> {
        self.db.get_setting(key).unwrap()
    }
    fn restart(self) -> Self {
        started(self.db)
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
    reports::include_rivens(&install.db, &install.prices).unwrap();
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

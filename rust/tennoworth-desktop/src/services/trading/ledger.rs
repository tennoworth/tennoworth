//! The Ledger's figures over every stored trade.

use market_domain::ledger::{
    LedgerSet, LedgerSummary, LedgerSummaryRequest, LedgerTrade, RecordedTrade, TradeKind,
};

use crate::persistence::{Db, TradeRow};

impl From<TradeRow> for RecordedTrade {
    fn from(row: TradeRow) -> Self {
        Self {
            at: row.at as f64,
            trade: LedgerTrade {
                kind: match row.kind.as_str() {
                    "sale" => TradeKind::Sale,
                    "purchase" => TradeKind::Purchase,
                    _ => TradeKind::Trade,
                },
                plat: row.plat as f64,
                items: super::trades::ledger_items(&row.items),
                reading: row.reading,
            },
        }
    }
}

pub fn summary(
    db: &Db,
    sets: Vec<LedgerSet>,
    bounds: Vec<f64>,
    now: i64,
) -> rusqlite::Result<LedgerSummary> {
    let trades = db.list_trades(i64::MAX)?;
    Ok(market_domain::ledger::summary(LedgerSummaryRequest {
        trades: trades.into_iter().map(Into::into).collect(),
        sets,
        bounds,
        now_secs: now as f64,
    }))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::contracts::trading::{LogPosition, TradeEvent, TradeItem};
    use market_domain::ledger::{LedgerSetPart, TradeReading};

    const DAY: i64 = 86_400;

    fn store(db: &Db, n: u64, kind: &str, plat: i64, at: i64) -> i64 {
        let given = kind != "purchase";
        db.insert_trade(
            &TradeEvent {
                partner: "Partner".into(),
                kind: kind.into(),
                plat,
                items: vec![TradeItem {
                    name: "Primed Flow".into(),
                    qty: 1,
                    direction: if given { "given" } else { "received" }.into(),
                }],
                log_stamp: None,
            },
            at,
            &LogPosition {
                session: "log".into(),
                start: n,
                end: n + 1,
                observed_after: 0,
            },
            &[],
        )
        .unwrap()
        .unwrap()
    }

    /// `count` sales of 1p, a minute apart; ids start at 1.
    pub(crate) fn stored(count: u64) -> Db {
        let db = Db::open_in_memory().unwrap();
        for n in 0..count {
            store(&db, n, "sale", 1, n as i64 * 60);
        }
        db
    }

    fn figures(db: &Db, now: i64) -> LedgerSummary {
        summary(db, vec![], vec![0.0, 7.0 * DAY as f64 * 1000.0], now).unwrap()
    }

    #[test]
    fn every_figure_covers_every_stored_trade() {
        for count in [0, 500, 501, 2_001] {
            let got = figures(&stored(count), 2_001 * 60);
            let plat = count as f64;
            assert_eq!(
                (got.all_time.sales, got.all_time.net),
                (count as usize, plat)
            );
            assert_eq!(got.last_7_days, got.all_time, "{count}");
            assert_eq!(got.weeks[0].plat, plat, "{count}");
            assert_eq!(got.sold.iter().map(|s| s.plat).sum::<f64>(), plat);
        }
    }

    #[test]
    fn a_swap_moves_no_plat_and_a_purchase_is_spent() {
        let db = stored(1);
        store(&db, 1, "purchase", 30, 60);
        store(&db, 2, "trade", 0, 120);
        let all = figures(&db, 200).all_time;
        assert_eq!((all.sales, all.purchases), (1, 1));
        assert_eq!((all.plat_in, all.plat_out, all.net), (1.0, 30.0, -29.0));
    }

    #[test]
    fn leaving_out_an_old_trade_and_undoing_it_moves_the_totals() {
        let db = stored(501);
        let read = |hidden| TradeReading {
            hidden,
            ..Default::default()
        };
        db.set_trade_reading(1, Some(&read(true)), 0).unwrap();
        let out = figures(&db, 501 * 60);
        assert_eq!((out.all_time.sales, out.all_time.net), (500, 500.0));
        assert_eq!((out.weeks[0].plat, out.sold[0].plat), (500.0, 500.0));
        db.set_trade_reading(1, None, 0).unwrap();
        assert_eq!(figures(&db, 501 * 60).all_time.net, 501.0);
    }

    #[test]
    fn top_sellers_use_the_sets_the_page_sends() {
        let set = LedgerSet {
            slug: "sample_set".into(),
            name: "Sample Set".into(),
            parts: vec![LedgerSetPart {
                names: vec!["primed flow".into()],
                component: "Part".into(),
                quantity: 1.0,
            }],
        };
        let sold = summary(&stored(2), vec![set], vec![0.0, 1.0], 100)
            .unwrap()
            .sold;
        assert_eq!((sold[0].name.as_str(), sold[0].plat), ("Sample Set", 2.0));
    }

    #[test]
    fn the_last_seven_days_follow_the_clock_given() {
        let db = stored(1);
        assert_eq!(figures(&db, 7 * DAY).last_7_days.sales, 1);
        let later = figures(&db, 7 * DAY + 1);
        assert_eq!((later.last_7_days.sales, later.all_time.sales), (0, 1));
    }
}

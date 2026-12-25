//! Rules the views apply synchronously over snapshot objects, answered by
//! `market-domain-web` (the wasm32 module the site and the desktop webview
//! load before they render). Rules over plain numbers skip this: that crate
//! exports them as functions of numbers.
//!
//! Ops gated on `desktop-views` serve desktop-only views; the hosted site's
//! build leaves them out (and with them their readers), so the module every
//! visitor downloads carries only what the site calls.
#![cfg_attr(not(feature = "desktop-views"), allow(unused_imports))]

use crate::buyers::{self, BuyerCompareRequest, BuyerComparison};
use crate::calendar;
use crate::listing::{
    self, BatchRequest, DriftRequest, DriftRow, HealthReport, HealthRequest, InterruptedBatch,
    PriceRuleRequest,
};
use crate::math::sell_priority::{self, PickCandidate};
use crate::rivens::appraise::{Appraisal, AppraiseRequest, CompsSampleRead, DescribeCompsRequest};
use crate::rivens::{
    self, ExtractRivensRequest, OwnedRiven, ReadRivensRequest, ResolveRivensRequest, RivenRow,
    RivenRowsRequest, RivenSimilarityRequest,
};
use crate::{baro, inventory, ledger, sell_filter, tags, trade_session};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::advisor::{self, Advice, YearView, YearViewsRequest};
use crate::browse::{
    self, BargainLead, BargainsRequest, BrowseIndexRequest, BrowseNames, DispositionRequest,
    HandoffPick, HandoffRequest, Movers, MoversRequest, SearchRequest, VaultedRequest,
};
use crate::meta_drift::{self, MetaDrift, MetaDriftRequest};
use crate::planners::{self, SetVsPartsRequest};

/// One row as the picks rule reads it.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct PickRow {
    pub sellable: f64,
    pub patience: bool,
    /// Timing says the price sits near its 90-day low.
    pub hold: bool,
    pub score: f64,
    /// The calendar advisor's verdict; `null` when it has none.
    #[serde(default)]
    #[ts(optional)]
    pub advice: Option<Advice>,
}

impl From<PickRow> for PickCandidate {
    fn from(r: PickRow) -> Self {
        PickCandidate {
            sellable: r.sellable,
            patience: r.patience,
            hold: r.hold,
            score: r.score,
            advised_hold: r.advice == Some(Advice::Hold),
            sell_now: r.advice == Some(Advice::SellNow),
        }
    }
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct PicksRequest {
    pub rows: Vec<PickRow>,
    /// Defaults to [`sell_priority::MAX_PICKS`].
    #[serde(default)]
    #[ts(optional)]
    pub cap: Option<usize>,
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct BestRequest {
    pub scores: Vec<f64>,
    pub cap: usize,
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct TopTagsRequest {
    /// `[tag, count]`, most common first.
    pub available: Vec<(String, f64)>,
    /// Defaults to [`tags::TOP_TAGS`].
    #[serde(default)]
    #[ts(optional)]
    pub limit: Option<crate::js::JsNumber>,
}

/// The Sell filters over a row set held by [`sell_rows`].
#[cfg(feature = "desktop-views")]
#[derive(Debug, Clone, Deserialize, TS)]
pub struct SellRowsQuery {
    /// An id from `sell_rows_put`.
    pub rows: u32,
    pub filters: sell_filter::SellFilters,
}

/// The Sell table's rows over a held row set, in the order it shows them.
#[cfg(feature = "desktop-views")]
#[derive(Debug, Clone, Deserialize, TS)]
pub struct SellResultsQuery {
    /// An id from `sell_rows_put`.
    pub rows: u32,
    pub filters: sell_filter::SellFilters,
    pub sort: sell_filter::SellSort,
    /// Each row's change in count since the previous scan, by its index in the
    /// set; a missing one is 0.
    pub deltas: Vec<f64>,
}

/// A set's answer outside the Sell table: Set picks and Trade Session send the
/// calendar's verdict and the set's snapshot market entry, which is what the
/// set's Sell row is answered from.
#[cfg(feature = "desktop-views")]
#[derive(Debug, Clone, Deserialize, TS)]
pub struct SetAdviceQuery {
    /// `null` where the calendar has nothing on the set.
    pub verdict: Option<advisor::Verdict>,
    /// `null` where the snapshot has no price for the set.
    pub market: Option<crate::scoring::ScoringMarketEntry>,
}

/// Which of the owned slugs the calendar advisor reads price history for.
#[cfg(feature = "desktop-views")]
#[derive(Debug, Clone, Deserialize, TS)]
pub struct DatedSlugsQuery {
    pub slugs: Vec<String>,
    /// The snapshot's `items` (only its keys are read), `set_to_parts` and
    /// `calendar`.
    #[ts(type = "unknown")]
    pub market: serde_json::Value,
}

/// Sell row sets held between calls. A filter change re-runs the table, the
/// chip counts and the previous scan's summary; re-sending their rows each time
/// spent most of a keystroke reading the same inventory again. The page puts a
/// set once per inventory, market and scores, queries it by id, and drops the
/// ones it no longer holds.
#[cfg(feature = "desktop-views")]
mod sell_rows {
    use crate::sell_filter::SellRowSet;
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static SETS: RefCell<(u32, HashMap<u32, SellRowSet>)> = RefCell::new((0, HashMap::new()));
    }

    pub fn put(set: SellRowSet) -> u32 {
        SETS.with_borrow_mut(|(last, sets)| {
            *last = last.wrapping_add(1);
            sets.insert(*last, set);
            *last
        })
    }

    pub fn remove(id: u32) -> bool {
        SETS.with_borrow_mut(|(_, sets)| sets.remove(&id).is_some())
    }

    pub fn with<T>(id: u32, read: impl FnOnce(&SellRowSet) -> T) -> Result<T, String> {
        SETS.with_borrow(|(_, sets)| {
            sets.get(&id)
                .map(read)
                .ok_or_else(|| format!("Sell row set {id} is not held."))
        })
    }
}

macro_rules! web_operations {
    ($($(#[$gate:meta])* $name:ident: $input:ty => $output:ty = $run:expr),+ $(,)?) => {
        #[derive(TS)]
        #[ts(tag = "op", content = "input", rename_all = "snake_case")]
        pub enum WebRequest { $($(#[$gate])* $name($input)),+ }

        // The derived adjacently tagged form compiles every input's
        // deserializer twice (once to buffer an `input` that arrives before
        // `op`), which doubled the module the views download. Reading `input`
        // raw and parsing it once its op is known compiles each one once.
        impl<'de> Deserialize<'de> for WebRequest {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                #[derive(Deserialize)]
                #[serde(rename_all = "snake_case")]
                enum Op { $($(#[$gate])* $name),+ }
                #[derive(Deserialize)]
                struct Envelope<'a> {
                    op: Op,
                    #[serde(borrow)]
                    input: &'a serde_json::value::RawValue,
                }
                let Envelope { op, input } = Envelope::deserialize(d)?;
                match op { $($(#[$gate])* Op::$name => serde_json::from_str(input.get()).map(Self::$name)),+ }
                    .map_err(serde::de::Error::custom)
            }
        }

        #[derive(Serialize, TS)]
        #[serde(tag = "op", content = "result", rename_all = "snake_case")]
        pub enum WebResponse { $($(#[$gate])* $name($output)),+ }

        impl WebRequest {
            pub fn execute(self) -> Result<WebResponse, String> {
                match self { $($(#[$gate])* Self::$name(input) => ($run)(input).map(WebResponse::$name)),+ }
            }
        }
    };
}

web_operations! {
    #[cfg(feature = "desktop-views")]
    SelectPicks: PicksRequest => Vec<usize> = |input: PicksRequest| Ok::<_, String>(
        sell_priority::select_picks(
            &input.rows.into_iter().map(PickCandidate::from).collect::<Vec<_>>(),
            input.cap.unwrap_or(sell_priority::MAX_PICKS),
        )
    ),
    #[cfg(feature = "desktop-views")]
    BestByScore: BestRequest => Vec<usize> = |input: BestRequest| Ok::<_, String>(
        sell_priority::best_by_score(&input.scores, input.cap)
    ),
    BrowseIndex: BrowseIndexRequest => BrowseNames = |input| Ok::<_, String>(browse::browse_index(input)),
    SlugName: String => String = |slug: String| Ok::<_, String>(browse::slug_name(&slug)),
    SearchItems: SearchRequest => Vec<usize> = |input: SearchRequest| Ok::<_, String>(browse::search(&input)),
    TopMovers: MoversRequest => Movers = |input: MoversRequest| Ok::<_, String>(browse::top_movers(&input)),
    VaultedTop: VaultedRequest => Vec<usize> = |input: VaultedRequest| Ok::<_, String>(browse::vaulted_top(&input)),
    DispositionChanges: DispositionRequest => Vec<usize> = |input: DispositionRequest| browse::disposition_changes(&input),
    HandoffSample: HandoffRequest => Vec<HandoffPick> = |input: HandoffRequest| Ok::<_, String>(browse::handoff_sample(&input)),
    #[cfg(feature = "desktop-views")]
    FindBargains: BargainsRequest => Vec<BargainLead> = |input: BargainsRequest| Ok::<_, String>(browse::find_bargains(&input)),
    MetaDrift: MetaDriftRequest => Option<MetaDrift> = |input: MetaDriftRequest| meta_drift::meta_drift(&input),
    #[cfg(feature = "desktop-views")]
    SurfaceAge: crate::stamp::SurfaceStampRequest => Option<crate::stamp::SurfaceAge> = |input: crate::stamp::SurfaceStampRequest| Ok::<_, String>(
        crate::stamp::surface_age(&input)
    ),
    SetVerdict: SetVsPartsRequest => planners::SetVerdict = |input: SetVsPartsRequest| Ok::<_, String>(
        planners::set_verdict(input.set_price, input.parts_total, input.set_volume)
    ),
    #[cfg(feature = "desktop-views")]
    AllocateSets: planners::AllocateSetsRequest => planners::SetAllocation = |input: planners::AllocateSetsRequest| Ok::<_, String>(
        planners::allocate_sets(&input)
    ),
    YearViews: YearViewsRequest => Vec<YearView> = |input: YearViewsRequest| Ok::<_, String>(advisor::year_views(&input)),
    #[cfg(feature = "desktop-views")]
    RowIdentities: crate::holdings::IdentityRequest => Vec<crate::holdings::Identity> = |input: crate::holdings::IdentityRequest| Ok::<_, String>(
        crate::holdings::row_identities(&input)
    ),
    #[cfg(feature = "desktop-views")]
    MarketTiers: crate::tiers::MarketTierRequest => Vec<crate::tiers::MarketTierAnswer> = |input: crate::tiers::MarketTierRequest| Ok::<_, String>(
        crate::tiers::resolve(input)
    ),
    UntieredHistory: Vec<crate::history::TierFacts> => Vec<bool> = |input: Vec<crate::history::TierFacts>| Ok::<_, String>(
        input.iter().map(crate::history::untiered_history).collect()
    ),
    #[cfg(feature = "desktop-views")]
    PriceFromRule: PriceRuleRequest => Option<f64> = |input: PriceRuleRequest| Ok::<_, String>(
        listing::price_from_rule(input.rule, &input.evidence)
    ),
    #[cfg(feature = "desktop-views")]
    ListingPrice: listing::ListingPriceRequest => f64 = |input: listing::ListingPriceRequest| Ok::<_, String>(
        listing::listing_price(&input)
    ),
    #[cfg(feature = "desktop-views")]
    ReviewVerdicts: crate::review::VerdictRequest => Vec<crate::review::RowVerdict> = |input: crate::review::VerdictRequest| Ok::<_, String>(
        crate::review::review_verdicts(&input)
    ),
    #[cfg(feature = "desktop-views")]
    ReviewPlan: crate::review::PlanRequest => crate::review::ReviewPlan = |input: crate::review::PlanRequest| Ok::<_, String>(
        crate::review::review_plan(&input)
    ),
    #[cfg(feature = "desktop-views")]
    AssessListings: HealthRequest => HealthReport = |input: HealthRequest| input.assess(),
    #[cfg(feature = "desktop-views")]
    SelectDrifted: DriftRequest => Vec<DriftRow> = |input: DriftRequest| Ok::<_, String>(
        listing::select_drifted(&input.orders, input.limit.unwrap_or(listing::DRIFT_LIMIT))
    ),
    #[cfg(feature = "desktop-views")]
    InterruptedBatch: BatchRequest => Option<InterruptedBatch> = |input: BatchRequest| Ok::<_, String>(
        listing::interrupted_batch(&input.statuses)
    ),
    #[cfg(feature = "desktop-views")]
    CompareBuyers: BuyerCompareRequest => BuyerComparison = |input: BuyerCompareRequest| Ok::<_, String>(
        buyers::compare_buyers(&input)
    ),
    CalendarFeed: calendar::CalendarRequest => Vec<calendar::feed::FeedItem> = |input: calendar::CalendarRequest| Ok::<_, String>(
        calendar::feed::build(&input.market, input.owned.as_deref(), input.now)
    ),
    CalendarEvents: calendar::CalendarRequest => Vec<calendar::events::DatedEvent> = |input: calendar::CalendarRequest| Ok::<_, String>(
        calendar::events::build(&input.market, &input.feed, input.owned.as_deref(), input.now)
    ),
    #[cfg(feature = "desktop-views")]
    SellRowsPut: sell_filter::SellRowSet => u32 = |input: sell_filter::SellRowSet| Ok::<_, String>(
        sell_rows::put(input)
    ),
    #[cfg(feature = "desktop-views")]
    SellRowsDrop: u32 => bool = |input: u32| Ok::<_, String>(
        sell_rows::remove(input)
    ),
    #[cfg(feature = "desktop-views")]
    SellResults: SellResultsQuery => Vec<sell_filter::SellResult> = |input: SellResultsQuery|
        sell_rows::with(input.rows, |set| sell_filter::sell_results(set, &input.filters, input.sort, &input.deltas)),
    #[cfg(feature = "desktop-views")]
    SetAdvice: SetAdviceQuery => Option<sell_filter::RowAdvice> = |input: SetAdviceQuery| Ok::<_, String>(
        sell_filter::set_advice(input.verdict.as_ref(), input.market.as_ref())
    ),
    #[cfg(feature = "desktop-views")]
    DatedSlugs: DatedSlugsQuery => std::collections::BTreeSet<String> = |input: DatedSlugsQuery| Ok::<_, String>(
        advisor::dated_slugs(&input.market, &input.slugs)
    ),
    #[cfg(feature = "desktop-views")]
    SellTags: SellRowsQuery => Vec<sell_filter::AvailableTag> = |input: SellRowsQuery|
        sell_rows::with(input.rows, |set| sell_filter::available_tags(set, &input.filters)),
    #[cfg(feature = "desktop-views")]
    SellEmptyReason: SellRowsQuery => sell_filter::EmptyReason = |input: SellRowsQuery|
        sell_rows::with(input.rows, |set| sell_filter::empty_reason(set, &input.filters)),
    #[cfg(feature = "desktop-views")]
    TagGroups: Vec<String> => Vec<tags::TagGroup> = |input: Vec<String>| Ok::<_, String>(
        input.iter().map(|tag| tags::tag_group(tag)).collect()
    ),
    #[cfg(feature = "desktop-views")]
    TopTags: TopTagsRequest => Vec<String> = |input: TopTagsRequest| Ok::<_, String>(
        tags::top_tags(&input.available, input.limit.map_or(tags::TOP_TAGS, |n| n.0))
    ),
    #[cfg(feature = "desktop-views")]
    SplitByTrades: trade_session::TradeSplitRequest => trade_session::TradeSplit = |input: trade_session::TradeSplitRequest| Ok::<_, String>(
        trade_session::split_by_trades(&input)
    ),
    #[cfg(feature = "desktop-views")]
    SelectSession: trade_session::SessionRequest => trade_session::SessionPlan = |input: trade_session::SessionRequest| Ok::<_, String>(
        trade_session::select_session(input)
    ),
    #[cfg(feature = "desktop-views")]
    RefreshCandidates: trade_session::RefreshRequest => Vec<trade_session::SessionCandidate> = |input: trade_session::RefreshRequest| Ok::<_, String>(
        trade_session::refresh_candidates(input)
    ),
    #[cfg(feature = "desktop-views")]
    SessionBudget: trade_session::SessionBudgetRequest => trade_session::SessionBudget = |input: trade_session::SessionBudgetRequest| Ok::<_, String>(
        trade_session::session_budget(&input)
    ),
    #[cfg(feature = "desktop-views")]
    LedgerTotals: Vec<ledger::LedgerTrade> => ledger::LedgerTotals = |input: Vec<ledger::LedgerTrade>| Ok::<_, String>(
        ledger::totals(&input)
    ),
    #[cfg(feature = "desktop-views")]
    LedgerSince: ledger::LedgerSinceRequest => Vec<usize> = |input: ledger::LedgerSinceRequest| Ok::<_, String>(
        ledger::since(&input)
    ),
    #[cfg(feature = "desktop-views")]
    SoldByItem: ledger::LedgerLinesRequest => Vec<ledger::SoldItemTotal> = |input: ledger::LedgerLinesRequest| Ok::<_, String>(
        ledger::sold_by_item(&input)
    ),
    #[cfg(feature = "desktop-views")]
    LedgerSets: ledger::LedgerSetsRequest => Vec<ledger::LedgerSet> = |input: ledger::LedgerSetsRequest| Ok::<_, String>(
        ledger::ledger_sets(&input)
    ),
    #[cfg(feature = "desktop-views")]
    LedgerShares: ledger::LedgerSharesRequest => Vec<ledger::ItemShare> = |input: ledger::LedgerSharesRequest| Ok::<_, String>(
        ledger::ledger_shares(&input)
    ),
    #[cfg(feature = "desktop-views")]
    LedgerLines: ledger::LedgerLinesRequest => Vec<Vec<ledger::LedgerLine>> = |input: ledger::LedgerLinesRequest| Ok::<_, String>(
        ledger::ledger_lines(&input)
    ),
    #[cfg(feature = "desktop-views")]
    TopSellers: ledger::TopSellersRequest => ledger::TopSellers = |input: ledger::TopSellersRequest| Ok::<_, String>(
        ledger::top_sellers(&input)
    ),
    #[cfg(feature = "desktop-views")]
    WeeklySales: ledger::WeeklySalesRequest => Vec<ledger::WeekTotal> = |input: ledger::WeeklySalesRequest| Ok::<_, String>(
        ledger::weekly_sales(&input)
    ),
    #[cfg(feature = "desktop-views")]
    MedianWeek: Vec<ledger::WeekPlat> => Option<f64> = |input: Vec<ledger::WeekPlat>| Ok::<_, String>(
        ledger::median_week(&input)
    ),
    #[cfg(feature = "desktop-views")]
    DucatBasket: baro::BasketRequest => baro::DucatBasket = |input: baro::BasketRequest| Ok::<_, String>(
        baro::ducat_basket(&input)
    ),
    BaroPhase: baro::PhaseRequest => baro::BaroPhase = |input: baro::PhaseRequest| Ok::<_, String>(
        baro::baro_phase(&input)
    ),
    BaroStockRank: baro::StockRankRequest => Vec<baro::RankedStock> = |input: baro::StockRankRequest| Ok::<_, String>(
        baro::stock_rank(&input)
    ),
    #[cfg(feature = "desktop-views")]
    DiffOwned: inventory::DiffOwnedRequest => Vec<(String, f64)> = |input: inventory::DiffOwnedRequest| Ok::<_, String>(
        inventory::diff_owned(&input)
    ),
    #[cfg(feature = "desktop-views")]
    ExtractRivens: ExtractRivensRequest => Vec<OwnedRiven> =
        |input: ExtractRivensRequest| Ok::<_, String>(rivens::extract_rivens(&input.upgrades)),
    #[cfg(feature = "desktop-views")]
    ReadRivens: ReadRivensRequest => Vec<OwnedRiven> =
        |input: ReadRivensRequest| Ok::<_, String>(rivens::read_rivens(&input.rivens)),
    #[cfg(feature = "desktop-views")]
    ResolveRivens: ResolveRivensRequest => Vec<Option<usize>> =
        |input: ResolveRivensRequest| Ok::<_, String>(rivens::resolve_rivens(&input.rivens, &input.game_refs)),
    #[cfg(feature = "desktop-views")]
    RivenRows: RivenRowsRequest => Vec<RivenRow> = |input: RivenRowsRequest| Ok::<_, String>(rivens::riven_rows(&input)),
    #[cfg(feature = "desktop-views")]
    RivenSimilarity: RivenSimilarityRequest => Vec<Option<f64>> =
        |input: RivenSimilarityRequest| Ok::<_, String>(rivens::riven_similarities(&input)),
    #[cfg(feature = "desktop-views")]
    SplicedTraits: () => Vec<&'static str> = |(): ()| Ok::<_, String>(rivens::spliced_traits()),
    #[cfg(feature = "desktop-views")]
    AppraiseRiven: AppraiseRequest => Appraisal = |input: AppraiseRequest| Ok::<_, String>(input.run()),
    #[cfg(feature = "desktop-views")]
    DescribeRivenComps: DescribeCompsRequest => CompsSampleRead = |input: DescribeCompsRequest| {
        Ok::<_, String>(rivens::appraise::describe_comps(&input.comps, input.now_ms))
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn call(request: serde_json::Value) -> serde_json::Value {
        let request: WebRequest = serde_json::from_str(&request.to_string()).unwrap();
        serde_json::to_value(request.execute().unwrap()).unwrap()
    }

    #[cfg(feature = "desktop-views")]
    #[test]
    fn set_picks_gets_the_sell_tables_answer_for_a_set() {
        let answer = |advice: &str, cause: Value, market: Value| {
            call(json!({ "op": "set_advice", "input": {
                "verdict": { "advice": advice, "cause": cause, "reasons": [] }, "market": market } }))["result"]
                .clone()
        };
        let reprint = json!({ "kind": "reprint", "until": "2026-09-01" });
        assert_eq!(
            answer(
                "hold",
                json!({ "kind": "post_vault", "days": 3 }),
                Value::Null
            )["act"],
            "wait"
        );
        assert_eq!(
            answer("neutral", reprint, Value::Null),
            json!({ "act": null, "basis": "calendar", "overruled": false })
        );
        assert_eq!(
            answer("neutral", json!({ "kind": "settled" }), Value::Null),
            Value::Null
        );
        // The page sends the snapshot's entry as is; fields the price position
        // does not read are ignored. A dip near the 90-day low says wait.
        let dip = json!({ "vol": 20, "low_sell": 110, "median_now": 110, "median_90d": 150, "donch_top_90d": 200,
            "donch_bot_90d": 100, "name": "Akbolto Prime Set", "trend": "up" });
        assert_eq!(
            answer("neutral", json!({ "kind": "settled" }), dip),
            json!({ "act": "wait", "basis": "price", "overruled": false })
        );
    }

    #[cfg(feature = "desktop-views")]
    #[test]
    fn a_held_sell_row_set_answers_each_filter_until_dropped() {
        let row = |avg: f64| {
            json!({ "name": "Item", "count": 1, "type": "Mods", "kept_lvl": null, "leveled": 0, "subtype": null,
            "avg": avg, "low_sell": avg, "top_buy": 0, "ratio": 1, "vol": 10, "median_90d": 0, "low5_avg": 0,
            "ducats": null, "tags": [0], "vault": null, "advice": null,
            "fact": { "sellable": 1, "sell_score": avg, "timing": "neutral", "ducats": null,
                "plat_per_100d": null, "delta_90d_pct": null } })
        };
        let filters = |min_price: f64| {
            json!({ "min_price": min_price, "min_owned": 1, "type_filter": "all",
            "hide_at_lvl": 11, "active_tags": [], "vault_only": false, "ducats_only": false, "min_vol": 0,
            "min_median": 0, "types_any": [], "spares_only": false, "advice_only": false })
        };
        let sort = json!({ "key": "sell_score", "descending": true });
        let put = call(
            json!({ "op": "sell_rows_put", "input": { "tags": ["mod"], "rows": [row(5.0), row(50.0)] } }),
        );
        let id = put["result"].clone();
        let indices = |min_price: f64| -> Vec<Value> {
            call(json!({ "op": "sell_results", "input": { "rows": id, "filters": filters(min_price), "sort": sort, "deltas": [] } }))["result"]
                .as_array().unwrap().iter().map(|r| r["index"].clone()).collect()
        };
        assert_eq!(indices(0.0), [json!(1), json!(0)]);
        assert_eq!(indices(10.0), [json!(1)]);
        assert_eq!(
            call(json!({ "op": "sell_tags", "input": { "rows": id, "filters": filters(10.0) } }))
                ["result"][0]["count"],
            json!(1)
        );
        assert_eq!(
            call(json!({ "op": "sell_rows_drop", "input": id })),
            json!({ "op": "sell_rows_drop", "result": true })
        );
        let request: WebRequest = serde_json::from_str(
            &json!({ "op": "sell_results", "input": { "rows": id, "filters": filters(0.0), "sort": sort, "deltas": [] } })
                .to_string(),
        )
        .unwrap();
        assert!(matches!(request.execute(), Err(error) if error.contains("not held")));
    }

    #[test]
    fn picks_leave_out_advisor_holds_and_lead_with_sell_now() {
        // Sell / Wait: two sell-now rows and four the advisor says to hold,
        // which score higher.
        let row = |score: f64, advice: &str| json!({ "sellable": 1, "patience": false, "hold": false, "score": score, "advice": advice });
        let rows = json!([
            row(200.0, "hold"),
            row(30.0, "sell_now"),
            row(150.0, "hold"),
            row(25.0, "sell_now"),
            row(100.0, "neutral"),
            row(80.0, "hold")
        ]);
        assert_eq!(
            call(json!({ "op": "select_picks", "input": { "rows": rows } })),
            json!({ "op": "select_picks", "result": [1, 3, 4] })
        );
    }

    #[test]
    fn picks_rank_by_score_whatever_the_callers_order() {
        let row = |score: f64, hold: bool| json!({ "sellable": 1, "patience": false, "hold": hold, "score": score });
        let rows: Vec<_> = (0..8).map(|i| row(f64::from(90 - i), i == 1)).collect();
        assert_eq!(
            call(json!({ "op": "select_picks", "input": { "rows": rows } })),
            json!({ "op": "select_picks", "result": [0, 2, 3, 4, 5] })
        );
        assert_eq!(
            call(json!({ "op": "select_picks", "input": { "rows": rows, "cap": 2 } })),
            json!({ "op": "select_picks", "result": [0, 2] })
        );
        // The table may hand its rows over sorted by any column; picks are
        // still the best scores.
        let by_name: Vec<_> = rows.iter().rev().cloned().collect();
        assert_eq!(
            call(json!({ "op": "select_picks", "input": { "rows": by_name, "cap": 2 } })),
            json!({ "op": "select_picks", "result": [7, 5] })
        );
    }

    // The webview names rows from the snapshot items it holds. A `ranked`
    // tier at rank 0 prices no ranked copies, as the desktop reads it.
    #[cfg(feature = "desktop-views")]
    #[test]
    fn row_identities_read_the_snapshot_tiers() {
        let items = json!({
            "fish": { "subtypes": ["small", "large"] },
            "plain": { "ranked": { "rank": 0 } },
            "arcane": { "ranked": { "rank": 5 } },
            "lith_a1_relic": {},
        });
        let rows = json!([
            { "slug": "fish", "subtype": "small" },
            { "slug": "fish", "subtype": "medium" },
            { "slug": "plain", "rank": 0 },
            { "slug": "arcane", "rank": 5 },
            { "slug": "arcane", "rank": 3 },
            { "slug": "lith_a1_relic", "subtype": "intact" },
            { "slug": "gone" },
        ]);
        assert_eq!(
            call(json!({ "op": "row_identities", "input": { "rows": rows, "items": items } })),
            json!({ "op": "row_identities", "result": [
                "listable", "unpriced_variant", "unpriced_rank", "listable", "unpriced_rank", "relic", "not_in_market"
            ] })
        );
    }

    #[test]
    fn the_market_lists_answer_through_the_channel() {
        assert_eq!(
            call(
                json!({ "op": "search_items", "input": { "query": "prime", "limit": 5, "names": [["mag prime", 5], ["prime set", 1], ["prime x", null]] } })
            ),
            json!({ "op": "search_items", "result": [1, 2, 0] })
        );
        assert_eq!(
            call(json!({ "op": "slug_name", "input": "lato_prime" })),
            json!({ "op": "slug_name", "result": "Lato Prime" })
        );
        let views = call(
            json!({ "op": "year_views", "input": { "medians": [[10, null, 12]], "min_days": 0, "buckets": 1 } }),
        );
        assert_eq!(views["result"][0]["weekly"], json!([11.0]));
        assert_eq!(views["result"][0]["stats"]["latestIdx"], json!(2));
        let days: Vec<_> = (0..104).map(|d| json!(f64::from(d))).collect();
        let defaults = call(json!({ "op": "year_views", "input": { "medians": [days] } }));
        assert_eq!(
            defaults["result"][0]["weekly"].as_array().unwrap().len(),
            52
        );
        assert_eq!(defaults["result"][0]["stats"]["tradedDays"], json!(104));
        let thin: Vec<_> = (0..19).map(|d| json!(f64::from(d))).collect();
        let thin = call(json!({ "op": "year_views", "input": { "medians": [thin] } }));
        assert_eq!(thin["result"][0]["stats"], Value::Null);
        assert_eq!(
            call(json!({ "op": "meta_drift", "input": { "usage_history": null } })),
            json!({ "op": "meta_drift", "result": null })
        );
    }

    #[test]
    fn web_bindings_match_rust() {
        let mut types = crate::bindings::TypeScript::default();
        types.add::<WebRequest>();
        types.add::<WebResponse>();
        let mut expected = types.finish().expect("unique web types");
        // Values the views check against before a round trip, and the
        // thresholds a view displays against. Generated rather than restated,
        // so a value changed here cannot leave a view on the old one.
        for (name, value) in [
            ("MAX_PLAN_ITEMS", crate::limits::MAX_PLAN_ITEMS.to_string()),
            ("MAX_PER_TRADE", crate::limits::MAX_PER_TRADE.to_string()),
            ("MIN_PLATINUM", crate::limits::MIN_PLATINUM.to_string()),
            ("MAX_PLATINUM", crate::limits::MAX_PLATINUM.to_string()),
            ("MAX_PROTECTED", crate::limits::MAX_PROTECTED.to_string()),
            ("HIDE_RANKED_OFF", sell_filter::HIDE_RANKED_OFF.to_string()),
            (
                "DEFAULT_MIN_PRICE",
                sell_filter::DEFAULT_MIN_PRICE.to_string(),
            ),
            (
                "MIN_PRICE_OFFSET",
                crate::listing::MIN_PRICE_OFFSET.to_string(),
            ),
            (
                "MAX_PRICE_OFFSET",
                crate::listing::MAX_PRICE_OFFSET.to_string(),
            ),
            (
                "MAX_HEALTH_TOLERANCE",
                crate::listing::MAX_HEALTH_TOLERANCE.to_string(),
            ),
            ("LIQUID_VOL", sell_priority::LIQUID_VOL.to_string()),
            ("MIN_PICK_SCORE", sell_priority::MIN_PICK_SCORE.to_string()),
            (
                "REFINE_WORTH_IT",
                crate::planners::REFINE_WORTH_IT.to_string(),
            ),
            (
                "DUCAT_DEAL_PLAT_PER_100D",
                format!("{:?}", crate::scoring::DUCAT_DEAL_PLAT_PER_100D),
            ),
            (
                "TRADEABLE_CATEGORIES",
                serde_json::to_string(crate::inventory::TRADEABLE_CATEGORIES)
                    .expect("category names serialize"),
            ),
        ] {
            expected.push_str(&format!("\nexport const {name} = {value} as const;\n"));
        }
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../frontend/src/contracts/generated/web.ts");
        if std::env::var_os("TENNOWORTH_UPDATE_BINDINGS").is_some() {
            std::fs::write(&file, &expected).expect("write web bindings");
        }
        assert_eq!(
            std::fs::read_to_string(file).expect("run TENNOWORTH_UPDATE_BINDINGS=1 cargo test -p market-domain web_bindings_match_rust"),
            expected
        );
    }
}

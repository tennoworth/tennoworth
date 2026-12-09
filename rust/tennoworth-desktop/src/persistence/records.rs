/// A ledger row, as handed to the SPA.
#[derive(Debug, Clone, serde::Serialize, PartialEq)]
pub struct TradeRow {
    pub id: i64,
    pub at: i64,
    pub partner: String,
    pub kind: String,
    pub plat: i64,
    pub items: Vec<crate::contracts::trading::TradeItem>,
    pub log_stamp: Option<String>,
    /// What became of the listing for each line, by its place in `items`;
    /// `None` for a line received. The SPA reads only whether one was
    /// adjusted, under the name the flag had when it was stored per trade.
    #[serde(rename = "wfm_closed", serialize_with = "serialize_listing_updated")]
    pub line_outcomes: Vec<Option<LineOutcome>>,
    /// The user's correction of how the trade is read, if any.
    pub reading: Option<market_domain::ledger::TradeReading>,
}

impl TradeRow {
    /// What became of the listing for the line at `index`; `None` for a line
    /// received, or one with nothing recorded.
    pub fn outcome(&self, index: usize) -> Option<LineOutcome> {
        self.line_outcomes.get(index).copied().flatten()
    }

    /// Each line with what became of its listing.
    pub fn lines(
        &self,
    ) -> impl Iterator<Item = (&crate::contracts::trading::TradeItem, Option<LineOutcome>)> {
        self.items
            .iter()
            .enumerate()
            .map(|(index, item)| (item, self.outcome(index)))
    }

    /// Whether a listing was reduced or removed for one of its lines.
    pub fn listing_updated(&self) -> bool {
        listing_updated(&self.line_outcomes)
    }
}

fn listing_updated(outcomes: &[Option<LineOutcome>]) -> bool {
    outcomes
        .iter()
        .any(|outcome| matches!(outcome, Some(LineOutcome::Adjusted { .. })))
}

fn serialize_listing_updated<S: serde::Serializer>(
    outcomes: &[Option<LineOutcome>],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_bool(listing_updated(outcomes))
}

/// What became of the sell listing for one line a trade gave. Decided when
/// the trade is recorded and its listings adjusted; a line that waits for the
/// scan is decided by that scan. `rank` is the rank the copy left at when it
/// is known, from the log or the scans before the trade; `None` for an item
/// without ranks, or when nothing says which rank left (and for a trade
/// recorded before outcomes were kept per line, which kept no rank).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum LineOutcome {
    /// Its listing was reduced or removed.
    Adjusted {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rank: Option<u64>,
    },
    /// A ranked item logged without its rank and owned at more than one: the
    /// scan after the sale shows which rank left, and adjusts the listing.
    AwaitsScan,
    /// Its listing may be wrong and the player was asked to review it: the
    /// rank is unknown, or the adjustment could not be made.
    NeedsReview {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rank: Option<u64>,
    },
    /// No listing was changed for it, and none was due from the app: nothing
    /// matched, automatic adjustment was off, it was not sold, or the trade
    /// was read from the log after the fact.
    NotAdjusted {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rank: Option<u64>,
    },
}

impl LineOutcome {
    /// The rank the copy left at, when known.
    pub fn rank(self) -> Option<u64> {
        match self {
            Self::Adjusted { rank } | Self::NeedsReview { rank } | Self::NotAdjusted { rank } => {
                rank
            }
            Self::AwaitsScan => None,
        }
    }
}

/// `outcome` for every line `items` gave, `None` for each received.
pub fn given_lines(
    items: &[crate::contracts::trading::TradeItem],
    outcome: LineOutcome,
) -> Vec<Option<LineOutcome>> {
    items
        .iter()
        .map(|item| (item.direction == "given").then_some(outcome))
        .collect()
}

/// Whether a listing came out of a Trade Session batch, so the two flows can be
/// compared rather than blended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListingOrigin {
    Session,
    Manual,
}

impl ListingOrigin {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Session => "session",
            Self::Manual => "manual",
        }
    }
}

/// One sell listing a TennoWorth batch created or updated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedItem {
    pub plan_id: String,
    pub plan_index: i64,
    pub slug: String,
    pub rank: Option<i64>,
    pub subtype: Option<String>,
    pub platinum: i64,
    pub quantity: i64,
    pub origin: ListingOrigin,
    /// Unix seconds.
    pub listed_at: i64,
    pub order_id: Option<String>,
}

/// A price watch, as stored and as handed to the SPA.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct Watch {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub subtype: Option<String>,
    pub rank: Option<i64>,
    /// 'sell' = watch the lowest ask (fires at or below threshold);
    /// 'buy' = watch the highest bid (fires at or above threshold).
    pub side: String,
    pub threshold: i64,
    pub created_at: String,
    pub last_price: Option<i64>,
    /// Unix seconds.
    pub last_checked_at: Option<i64>,
    /// Unix seconds.
    pub last_fired_at: Option<i64>,
}

/// What the SPA sends to create a watch.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct NewWatch {
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub subtype: Option<String>,
    #[serde(default)]
    pub rank: Option<i64>,
    pub side: String,
    pub threshold: i64,
}

/// One aggregated inventory row for a snapshot: `slug` is the DE item path
/// (`/Lotus/...`), `count` the total owned, `leveled` the number of owned copies
/// DE has flagged untradeable (XP > 0). See `snapshot::extract_items`.
pub struct SnapshotItem {
    pub slug: String,
    pub count: i64,
    pub leveled: i64,
}

/// Ranked copies of one DE path at one rank in a snapshot. `in_use` are the
/// copies a loadout equips, or whose use the scan could not rule out. See
/// `snapshot::extract_ranks`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SnapshotRank {
    pub slug: String,
    pub rank: i64,
    pub count: i64,
    pub in_use: i64,
}

/// A row for the snapshot-history list. `item_count` is the number of
/// `snapshot_item` rows joined to this snapshot.
#[derive(serde::Serialize)]
pub struct SnapshotSummary {
    pub id: i64,
    pub taken_at: String,
    pub source: String,
    pub item_count: i64,
}

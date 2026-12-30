//! Vendor-neutral contract for one of the account's own market orders.
//!
//! The market API has shipped more than one row shape, and it states a row's
//! side twice - once as the bucket a response files the row under, once as a
//! field on the row. A row is therefore not a bag of optional fields: it is
//! either understood completely, understood not to be supported, or not
//! understood at all. [`OrderRow`] makes those three states distinct so a
//! consumer cannot accidentally read a half-decoded row as a normal one.

use serde::{Deserialize, Serialize};

/// Which side of the market an order sits on.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "lowercase")]
pub enum OrderSide {
    Sell,
    Buy,
}

impl OrderSide {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sell => "sell",
            Self::Buy => "buy",
        }
    }
}

/// A row the decoder understood in full. Every field a consumer acts on is
/// present and already validated, so readers do not repeat the checks and
/// cannot disagree about what a missing field meant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedOrder {
    pub id: String,
    pub item_id: String,
    pub side: OrderSide,
    pub platinum: u64,
    pub quantity: u64,
    pub per_trade: Option<u64>,
    pub visible: Option<bool>,
    pub rank: Option<u64>,
    pub subtype: Option<String>,
    /// When the market says the order was created, epoch ms; `None` when the
    /// row carries no readable stamp. Only the stamp's evidence for the
    /// health check: nothing about the order's identity rests on it.
    #[serde(default)]
    pub created_at: Option<i64>,
}

/// The identity the market enforces uniqueness on: one order per item, side,
/// rank and variant. Two live orders sharing a key is not a state the market
/// should allow, which is why a consumer finding two has to treat the key as
/// unusable rather than pick one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OrderKey {
    pub item_id: String,
    pub side: OrderSide,
    pub rank: Option<u64>,
    pub subtype: Option<String>,
}

impl NormalizedOrder {
    pub fn key(&self) -> OrderKey {
        OrderKey {
            item_id: self.item_id.clone(),
            side: self.side,
            rank: self.rank,
            subtype: self.subtype.clone(),
        }
    }
}

/// A row kept whole so a surface can still show - and act on - what the market
/// returned even when this build cannot interpret it. Dropping these rows would
/// hide live orders from the account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefusedRow {
    pub evidence: serde_json::Value,
    pub reason: String,
}

/// One row of an orders response, with the three outcomes kept apart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum OrderRow {
    Supported(NormalizedOrder),
    Unsupported(RefusedRow),
    Ambiguous(RefusedRow),
}

/// The item metadata a row's rank and subtype have to agree with. Implemented
/// by the caller's catalogue so the decoder stays free of any one catalogue
/// type, and asked by the item reference the response carries.
///
/// A reference the catalogue does not know constrains nothing: the catalogue is
/// built from a snapshot that can lag the live market, and refusing an order
/// over a missing snapshot entry would hide it from the account.
pub trait ItemConstraints {
    /// Whether `rank` and `subtype` are legal for the referenced item,
    /// including the presence rules - a ranked item needs a rank, an unranked
    /// one must not carry one, and a variant item needs a subtype from its own
    /// list.
    fn accepts(&self, item_id: &str, rank: Option<u64>, subtype: Option<&str>) -> bool;
}

/// The variant of a mod that also comes as an Atragraph card. The two play the
/// same and the scan cannot tell them apart, so a mod named without a variant
/// is the regular one, as nearly every copy is.
pub const REGULAR_MOD: &str = "regular";

/// The version an order is matched to an inventory row by. An order naming a
/// mod's [`REGULAR_MOD`] card is for the row without a version; an Atragraph
/// card stays its own.
pub fn row_version(ranked: bool, subtype: Option<&str>) -> Option<&str> {
    subtype.filter(|subtype| !(ranked && *subtype == REGULAR_MOD))
}

/// One of the account's own sell orders, the single reading every surface
/// projects from. Rank and subtype are kept as the market states them: a
/// reader that buckets ranks differently says so in its projection
/// ([`OwnSellOrder::holding`]) instead of decoding the response again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnSellOrder {
    pub id: String,
    pub slug: String,
    /// `Some(0)` is a ranked item listed at rank 0, apart from `None`, an item
    /// without ranks: the game log names a rank-0 sale with its rank, and the
    /// trade checks match it against this listing.
    pub rank: Option<u64>,
    pub subtype: Option<String>,
    pub quantity: u32,
    /// The price of one lot (`per_trade` copies), as WFM stores it.
    pub platinum: u64,
    /// The copies one trade of it moves: 1 when the market names no lot.
    pub per_trade: u32,
    /// Whether buyers can see it; an order that does not say is taken as seen.
    pub visible: bool,
    /// When the market says the order was created, epoch ms.
    pub created_at: Option<i64>,
}

/// Why a row of the account's orders is missing from an [`OwnSellBook`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeftOut {
    /// The decoder could not read the row; its reason.
    Undecodable(String),
    /// A sell order of an item the catalogue does not know.
    UnknownItem,
    /// A sell order listing more copies than any count here holds.
    Quantity,
}

impl LeftOut {
    /// For a log line naming the row that was skipped.
    pub fn reason(&self) -> &str {
        match self {
            Self::Undecodable(reason) => reason,
            Self::UnknownItem => "sell order with unresolved item identity",
            Self::Quantity => "sell order with quantity outside supported limits",
        }
    }

    /// Why a reader that needs every order cannot use the book, for the player.
    fn message(&self) -> String {
        match self {
            Self::Undecodable(reason) => {
                format!("An existing order could not be decoded ({reason}).")
            }
            Self::UnknownItem => "An existing order has no resolved item identity.".into(),
            Self::Quantity => "An existing order has an invalid quantity.".into(),
        }
    }
}

/// The account's sell orders read from one response, and the rows left out of
/// them. A row left out may be a buy: the decoder could not tell its side.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OwnSellBook {
    pub orders: Vec<OwnSellOrder>,
    pub left_out: Vec<LeftOut>,
}

/// Read the account's sell orders from decoded `rows`; `slug_of` names the
/// item an item id refers to. Buys are skipped. A row that cannot be read is
/// left out with the reason, and the rest are still read: the trade checks act
/// on the orders they can identify and leave the others alone, while holdings
/// refuses a book with anything left out ([`OwnSellBook::holdings`]).
pub fn own_sell_book(rows: Vec<OrderRow>, slug_of: impl Fn(&str) -> Option<String>) -> OwnSellBook {
    let mut book = OwnSellBook::default();
    for row in rows {
        let order = match row {
            OrderRow::Supported(order) => order,
            OrderRow::Unsupported(row) | OrderRow::Ambiguous(row) => {
                book.left_out.push(LeftOut::Undecodable(row.reason));
                continue;
            }
        };
        if order.side != OrderSide::Sell {
            continue;
        }
        let Some(slug) = slug_of(&order.item_id) else {
            book.left_out.push(LeftOut::UnknownItem);
            continue;
        };
        let Ok(quantity) = u32::try_from(order.quantity) else {
            book.left_out.push(LeftOut::Quantity);
            continue;
        };
        book.orders.push(OwnSellOrder {
            id: order.id,
            slug,
            rank: order.rank,
            subtype: order.subtype,
            quantity,
            platinum: order.platinum,
            per_trade: order
                .per_trade
                .and_then(|lot| u32::try_from(lot).ok())
                .filter(|lot| *lot > 0)
                .unwrap_or(1),
            visible: order.visible.unwrap_or(true),
            created_at: order.created_at,
        });
    }
    book
}

impl OwnSellBook {
    /// Every order as holdings counts it, or why the book cannot stand for the
    /// whole account: a book with a row left out would under-count what is
    /// listed, and holdings would offer copies that are already for sale.
    pub fn holdings(&self) -> Result<Vec<crate::holdings::Listing>, String> {
        if let Some(left_out) = self.left_out.first() {
            return Err(left_out.message());
        }
        self.orders.iter().map(OwnSellOrder::holding).collect()
    }
}

impl OwnSellOrder {
    /// This order as holdings counts it. Holdings keeps rank-0 copies with the
    /// unranked ones, as the scan does (it cannot tell a rank-0 copy from one
    /// of an item without ranks), so rank 0 becomes `None` here. This is the
    /// only place a read of the account's orders maps it. Other inputs map it on
    /// their own: the listings sent, holdings' own filters, the trade checks'
    /// buckets. A mod listed as [`REGULAR_MOD`] becomes one without a variant,
    /// as its row and its send are; an Atragraph listing stays its own.
    pub fn holding(&self) -> Result<crate::holdings::Listing, String> {
        let rank = self
            .rank
            .filter(|rank| *rank > 0)
            .map(u32::try_from)
            .transpose()
            .map_err(|_| "An existing order has an invalid rank.")?;
        Ok(crate::holdings::Listing {
            id: self.id.clone(),
            slug: self.slug.clone(),
            subtype: row_version(self.rank.is_some(), self.subtype.as_deref()).map(Into::into),
            rank,
            quantity: self.quantity,
            created_at: self.created_at,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sell(id: &str, item_id: &str, rank: Option<u64>, subtype: Option<&str>) -> OrderRow {
        OrderRow::Supported(NormalizedOrder {
            id: id.into(),
            item_id: item_id.into(),
            side: OrderSide::Sell,
            platinum: 30,
            quantity: 2,
            per_trade: None,
            visible: Some(true),
            rank,
            subtype: subtype.map(Into::into),
            created_at: None,
        })
    }

    fn slug_of(item_id: &str) -> Option<String> {
        (item_id != "unknown").then(|| format!("{item_id}_slug"))
    }

    #[test]
    fn a_listing_is_matched_by_the_version_its_row_carries() {
        #[derive(serde::Deserialize)]
        struct Case {
            case: String,
            rank: Option<u64>,
            subtype: Option<String>,
            version: Option<String>,
        }
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/regular-mod-listing.json"
        ))
        .unwrap();
        for case in cases {
            let book = own_sell_book(
                vec![sell("o", "item", case.rank, case.subtype.as_deref())],
                slug_of,
            );
            let held = book.orders[0].holding().unwrap();
            assert_eq!(held.subtype, case.version, "{}", case.case);
        }
    }

    #[test]
    fn a_regular_mod_listing_is_the_one_a_send_without_a_variant_replaces() {
        let book = own_sell_book(
            vec![
                sell("a", "mod", Some(0), Some("regular")),
                sell("b", "mod", Some(5), Some("regular")),
                sell("c", "mod", Some(5), Some("atragraph")),
                sell("d", "part", None, Some("blueprint")),
            ],
            slug_of,
        );
        let counted: Vec<_> = book
            .holdings()
            .unwrap()
            .into_iter()
            .map(|listing| (listing.rank, listing.subtype))
            .collect();
        assert_eq!(
            counted,
            [
                (None, None),
                (Some(5), None),
                (Some(5), Some("atragraph".into())),
                (None, Some("blueprint".into())),
            ]
        );
    }

    #[test]
    fn the_book_keeps_rank_and_subtype_as_listed() {
        let book = own_sell_book(
            vec![
                sell("unranked", "part", None, None),
                sell("rank0", "mod", Some(0), None),
                sell("rank5", "mod", Some(5), None),
                sell("relic", "relic", None, Some("radiant")),
            ],
            slug_of,
        );
        assert!(book.left_out.is_empty());
        let read: Vec<_> = book
            .orders
            .iter()
            .map(|o| (o.id.as_str(), o.slug.as_str(), o.rank, o.subtype.as_deref()))
            .collect();
        assert_eq!(
            read,
            [
                ("unranked", "part_slug", None, None),
                ("rank0", "mod_slug", Some(0), None),
                ("rank5", "mod_slug", Some(5), None),
                ("relic", "relic_slug", None, Some("radiant")),
            ]
        );
    }

    #[test]
    fn the_book_keeps_each_orders_lot() {
        let mut bulk = sell("bulk", "part", None, None);
        if let OrderRow::Supported(order) = &mut bulk {
            order.per_trade = Some(2);
        }
        let book = own_sell_book(vec![bulk, sell("single", "part", None, None)], slug_of);
        let lots: Vec<_> = book.orders.iter().map(|o| o.per_trade).collect();
        assert_eq!(lots, [2, 1]);
    }

    #[test]
    fn holdings_counts_rank_zero_with_the_unranked_copies() {
        let book = own_sell_book(
            vec![
                sell("rank0", "mod", Some(0), None),
                sell("rank5", "mod", Some(5), None),
                sell("relic", "relic", None, Some("radiant")),
            ],
            slug_of,
        );
        let ranks: Vec<_> = book
            .holdings()
            .unwrap()
            .into_iter()
            .map(|o| (o.rank, o.subtype))
            .collect();
        assert_eq!(
            ranks,
            [
                (None, None),
                (Some(5), None),
                (None, Some("radiant".into()))
            ]
        );
        let huge = OwnSellOrder {
            rank: Some(u64::from(u32::MAX) + 1),
            ..book.orders[1].clone()
        };
        assert!(huge.holding().is_err());
    }

    #[test]
    fn rows_left_out_spare_their_siblings_but_not_holdings() {
        let mut big = sell("big", "part", None, None);
        if let OrderRow::Supported(order) = &mut big {
            order.quantity = u64::from(u32::MAX) + 1;
        }
        let mut buy = sell("buy", "unknown", None, None);
        if let OrderRow::Supported(order) = &mut buy {
            order.side = OrderSide::Buy;
        }
        let book = own_sell_book(
            vec![
                sell("ok", "part", None, None),
                OrderRow::Unsupported(RefusedRow {
                    evidence: serde_json::Value::Null,
                    reason: "row has no positive platinum or quantity".into(),
                }),
                sell("lost", "unknown", None, None),
                big,
                buy,
            ],
            slug_of,
        );
        assert_eq!(
            book.orders
                .iter()
                .map(|o| o.id.as_str())
                .collect::<Vec<_>>(),
            ["ok"]
        );
        assert_eq!(
            book.left_out,
            [
                LeftOut::Undecodable("row has no positive platinum or quantity".into()),
                LeftOut::UnknownItem,
                LeftOut::Quantity,
            ]
        );
        assert!(book
            .holdings()
            .unwrap_err()
            .contains("could not be decoded"));
        let whole = OwnSellBook {
            left_out: Vec::new(),
            ..book
        };
        assert_eq!(whole.holdings().unwrap().len(), 1);
    }
}

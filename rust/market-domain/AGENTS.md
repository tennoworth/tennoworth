# market-domain/ - one owner per number

Parent rules: [`../AGENTS.md`](../AGENTS.md). Each figure below is computed in one
place. These bind every crate that shows, sends or stores one: call the owner,
never add a second calculation beside it.

- **What a row may list has one owner: `market_domain::holdings`.** The
  protection state, Sell's guidance, Trade Session's counts, the tray, the
  evening digest and the send check all read it. The desktop gathers its
  inputs through `MarketData::held_rows` and `protection::holdings_input`;
  never add a second "free copies" count beside it.
- **An item sold in versions is never listed without one.** A part's version
  (blueprint or crafted) comes from its game path in `inventory::resolve_path`.
  `check_send` and `wfm-trading`'s `plan_subtype` both refuse a send that names
  none; never fill in a default (a mod's `regular` card aside). Set counts and set verdicts read only rows
  without a subtype: no set in the snapshot has a part sold in versions, and one
  that did would need its version carried through both.
- **What an item is worth has one owner: `math::sell_priority::sale_value`**, the
  clearing price, or `None` with no figure at all. Scoring, the Sell filter's
  stack value and price floor, the planners, the set-or-parts verdict, the
  hand-off sample, the overlay's cached and live reward prices, the tray and the
  digest read it. What missing parts cost stays on live asks, because the player
  pays those, and a listing's price is the player's rule.
- **A price is judged against one median: `math::sell_priority::reference_median`.**
  `clearing_price` and the live check's troll skip (`tiers::snapshot_evidence`)
  follow it, and the send's wrong-item refusal compares with the clearing price,
  or the five-ask average when lower in a book of five asks or more. Never read
  `median_now` as today's price: it is the last traded day, however old.
- **An order is judged by the version it names: `tiers::market_for_order`** and
  `order_evidence`. A version the snapshot does not price has no figures; never
  let the item's own entry stand in for it.
- **Every ranking gets its advice from `sellables::AdviceSource`**: the tray and
  the evening digest directly, Sell, Set picks, Trade Session and Gaming Mode
  through the `sell_advice` command. It pairs the snapshot with the year of
  price history; without the history about one prime verdict in eight differs.
  The page names its snapshot by `updated_at` and sends no prices, so a
  snapshot must be recorded with `MarketCache::hand_over` when it is given to
  the page, and advice for one native does not hold is refused, not answered
  from another. How old the history may be is decided once, in
  `advisor::advise_slugs` (`tests/fixtures/advisor/history-age.json`). Read
  `history.json` through `market_domain::history`, which names the part it wants:
  the whole file as a JSON value takes 240 MB.
- **Whether a listing exceeds what is owned has one owner: the order verdict**
  (`market_domain::holdings::verdict`, gathered by
  `services::trading::verdicts::Judge`). My orders, Gaming Orders, the trade
  check, the listing review, Trade Session and the Keep status all read it,
  and `apply_quantity_fix` judges it again on fresh orders before it changes
  one; never judge a quantity beside it. How many listings it measured
  (`ListingsChecked`) is counted there too. The one exception is Trade
  Session's planning net (`listing_exclusion`): a listing past what the last
  scan leaves for it is excluded even when no verdict judges it. The cases are
  `tests/fixtures/order-verdict/cases.json`.
- **"Since the scan" has one window: `Db::trades_since_scan`.** Holdings,
  Trade Session, the trade check and My orders (`order_verdicts`) read it; it
  goes by the scan's log position, then the walk start the trade allowance
  row keeps, never by a clock of the reader's own. Never filter its trades by
  time again downstream; the cases are `tests/fixtures/scan-window.json`.
- **The listing caps have one home.** `MAX_PLAN_ITEMS`, `MIN_PLATINUM` and
  `MAX_PLATINUM` are defined once in `market-domain/src/limits.rs` and imported
  by every enforcement point (listing plans and order edits in `wfm-trading`, the
  desktop's `commands/listing.rs`, trade-session selection). Never restate a
  value: the frontend reads them from the generated web bindings, and both
  sides assert `tests/fixtures/limits.json`.

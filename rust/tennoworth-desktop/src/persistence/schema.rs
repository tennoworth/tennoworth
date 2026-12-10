pub(super) const MIGRATIONS: &[&str] = &[
    // v1 - initial schema.
    r#"
CREATE TABLE snapshot (
  id INTEGER PRIMARY KEY,
  taken_at TEXT NOT NULL,            -- ISO8601 UTC
  source TEXT NOT NULL CHECK(source IN ('memory','import')),
  game_version TEXT
);
CREATE TABLE snapshot_item (
  snapshot_id INTEGER NOT NULL REFERENCES snapshot(id),
  slug TEXT NOT NULL,                -- resolved item slug
  count INTEGER NOT NULL,
  leveled INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (snapshot_id, slug)
);
CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE reserve (slug TEXT PRIMARY KEY, keep INTEGER NOT NULL);
CREATE TABLE listing_log (            -- what we listed, when, at what price
  id INTEGER PRIMARY KEY,
  slug TEXT NOT NULL, listed_at TEXT NOT NULL,
  price INTEGER NOT NULL, qty INTEGER NOT NULL,
  outcome TEXT                        -- NULL until sold/cancelled observed
);
"#,
    // v2 - make listing_log actually recordable.
    //
    // v1 shipped the table and nothing ever wrote a row, so every plan's
    // evidence died with the modal that displayed it. Writing it needs four
    // things v1 has no column for:
    //   plan_id  - groups the items of one batch, so a partial run reads as
    //              one event instead of N unrelated rows.
    //   status   - the point of the log. An 'error' row IS the record of what
    //              went wrong; without it only successes are representable.
    //   action   - created vs updated (the duplicate-listing reconcile path).
    //   order_id - the join key for observing `outcome` later: diff these
    //              against a later GET /orders and a vanished id means sold or
    //              cancelled. Nothing does that yet; this is what makes it
    //              possible without a second migration.
    //
    // status defaults to 'ok' only to satisfy NOT NULL on the zero pre-existing
    // rows; every insert passes it explicitly.
    r#"
ALTER TABLE listing_log ADD COLUMN plan_id TEXT;
ALTER TABLE listing_log ADD COLUMN status TEXT NOT NULL DEFAULT 'ok';
ALTER TABLE listing_log ADD COLUMN action TEXT;
ALTER TABLE listing_log ADD COLUMN order_id TEXT;
ALTER TABLE listing_log ADD COLUMN message TEXT;
CREATE INDEX listing_log_slug_at ON listing_log(slug, listed_at);
CREATE INDEX listing_log_order ON listing_log(order_id);
"#,
    // v3 - price watches. One row per "tell me when": `side` names which side
    // of the book is watched - 'sell' fires when the lowest online ASK drops
    // to `threshold` or below (a buying opportunity), 'buy' fires when the
    // highest online BID reaches `threshold` or above (a selling opportunity).
    // `last_*` are the checker's evidence trail (what it saw, when, when it
    // last notified) so the UI can show "12p as of 3 min ago" without a
    // network call, and re-arm rather than nag.
    r#"
CREATE TABLE watch (
  id INTEGER PRIMARY KEY,
  slug TEXT NOT NULL,
  name TEXT NOT NULL,
  subtype TEXT,
  rank INTEGER,
  side TEXT NOT NULL CHECK(side IN ('sell','buy')),
  threshold INTEGER NOT NULL,
  created_at TEXT NOT NULL,
  last_price INTEGER,
  last_checked_at INTEGER,            -- unix seconds
  last_fired_at INTEGER               -- unix seconds
);
CREATE INDEX watch_slug ON watch(slug);
"#,
    // v4 - the trade ledger. One row per trade the game confirmed in EE.log
    // (see eelog.rs), items as JSON - the ground truth for realised P&L and
    // for auto-closing sold WFM listings. `log_stamp` + `at` dedupe a tailer
    // restart re-reading the same trade.
    r#"
CREATE TABLE trade (
  id INTEGER PRIMARY KEY,
  at INTEGER NOT NULL,                -- unix seconds, when we saw it
  partner TEXT NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN ('sale','purchase','trade')),
  plat INTEGER NOT NULL,
  items TEXT NOT NULL,                -- JSON [{name, qty, direction}]
  log_stamp TEXT,
  wfm_closed INTEGER NOT NULL DEFAULT 0  -- listings adjusted after this trade
);
CREATE INDEX trade_at ON trade(at);
"#,
    r#"
CREATE TABLE notification (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  category TEXT NOT NULL, title TEXT NOT NULL, body TEXT NOT NULL,
  target TEXT NOT NULL, created_at INTEGER NOT NULL,
  read INTEGER NOT NULL DEFAULT 0, delivery TEXT NOT NULL
);
CREATE TABLE notification_checkpoint (
  key TEXT PRIMARY KEY, stage INTEGER NOT NULL, at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL
);
"#,
    // Version 5 shipped the notification tables; allowance tracking follows it.
    r#"
CREATE TABLE trade_log_event (
  session TEXT NOT NULL,
  end_offset INTEGER NOT NULL,
  position TEXT NOT NULL,
  trade_id INTEGER NOT NULL REFERENCES trade(id),
  PRIMARY KEY(session, end_offset)
);
CREATE TABLE trade_allowance (
  id INTEGER PRIMARY KEY CHECK(id = 1),
  observation TEXT NOT NULL
);
"#,
    // Interrupted batches can return repeatedly; preserve one stable history row per item.
    r#"
ALTER TABLE listing_log ADD COLUMN plan_index INTEGER;
CREATE UNIQUE INDEX listing_log_plan_item ON listing_log(plan_id, plan_index);
"#,
    // listing_log was written by every plan and read by nothing, so it only
    // grew. The earlier migrations stay as shipped: an older database still
    // has to step through them to reach this one. Its indexes go with it.
    r#"
DROP TABLE IF EXISTS listing_log;
"#,
    r#"
ALTER TABLE notification ADD COLUMN content TEXT;
"#,
    // What was listed through TennoWorth, so the Ledger can say how those
    // listings did. Only the listing is stored: what sold is derived from the
    // trade ledger when it is read, so nothing is copied twice. Unlike
    // listing_log it has a reader from the start and is pruned on write.
    r#"
CREATE TABLE listing_outcome (
  id INTEGER PRIMARY KEY,
  plan_id TEXT NOT NULL,
  plan_index INTEGER NOT NULL,
  slug TEXT NOT NULL,
  rank INTEGER,
  subtype TEXT,
  platinum INTEGER NOT NULL,
  quantity INTEGER NOT NULL,
  origin TEXT NOT NULL CHECK(origin IN ('session','manual')),
  listed_at INTEGER NOT NULL,         -- unix seconds
  -- WFM's order id. An update sets an existing order's quantity rather than
  -- adding copies, so rows sharing it are one order seen several times.
  order_id TEXT
);
CREATE UNIQUE INDEX listing_outcome_plan_item ON listing_outcome(plan_id, plan_index);
CREATE INDEX listing_outcome_order ON listing_outcome(order_id);
CREATE INDEX listing_outcome_listed_at ON listing_outcome(listed_at);
"#,
    // Per-item keep counts predate the protection plan and nothing writes them.
    // Fold each into the plan's reserve for that item, keeping the larger of the
    // two, then drop the table so protection has one source. A plan reserve is
    // added to leveled copies where the old keep included them, so the fold
    // protects at least as much as before. An unreadable plan is left alone: its
    // load already refuses to sell until protection is reviewed.
    r#"
INSERT INTO setting (key, value)
  SELECT 'protected-selling-plan-v1', '{"reserves":{},"goal":null}'
  WHERE EXISTS (SELECT 1 FROM reserve WHERE keep > 0)
  ON CONFLICT(key) DO NOTHING;
UPDATE setting SET value = json_set(value, '$.reserves', json_patch(
    COALESCE(json_extract(value, '$.reserves'), '{}'),
    (SELECT json_group_object(r.slug, MIN(1000000, MAX(r.keep,
        COALESCE(json_extract(setting.value, '$.reserves.' || json_quote(r.slug)), 0))))
     FROM reserve r WHERE r.keep > 0)))
  WHERE key = 'protected-selling-plan-v1'
    AND json_valid(value)
    AND COALESCE(json_type(value, '$.reserves'), 'object') = 'object'
    AND EXISTS (SELECT 1 FROM reserve WHERE keep > 0);
DROP TABLE reserve;
"#,
    // The user's correction of how a trade is read. The trade row stays as the
    // game logged it; this sits beside it and goes with it.
    r#"
CREATE TABLE trade_reading (
  trade_id INTEGER PRIMARY KEY REFERENCES trade(id) ON DELETE CASCADE,
  as_parts INTEGER NOT NULL DEFAULT 0,
  shares TEXT,                        -- JSON {item name: plat}, adding up to the trade's plat
  hidden INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL
);
"#,
    // Ranked mods and arcanes, beside the unranked counts in snapshot_item so
    // those keep their meaning for every reader. A snapshot from before this
    // has no rows here: its ranked copies are unknown, not absent.
    r#"
ALTER TABLE snapshot ADD COLUMN ranks_recorded INTEGER NOT NULL DEFAULT 0;
CREATE TABLE snapshot_item_rank (
  snapshot_id INTEGER NOT NULL REFERENCES snapshot(id),
  slug TEXT NOT NULL,                -- DE item path, as in snapshot_item
  rank INTEGER NOT NULL CHECK(rank > 0),
  count INTEGER NOT NULL CHECK(count > 0),
  in_use INTEGER NOT NULL CHECK(in_use BETWEEN 0 AND count),
  PRIMARY KEY (snapshot_id, slug, rank)
);
"#,
    // What became of the listing for each line a trade gave, as a JSON array
    // beside `items` (null for a line received), in place of one flag for the
    // whole trade: a scan settles the one line that waited for it, whatever
    // the trade's other lines did. A trade already stored keeps no rank and
    // waits for nothing: when its flag was set every line it gave reads as
    // adjusted, otherwise as not adjusted.
    r#"
ALTER TABLE trade ADD COLUMN line_outcomes TEXT NOT NULL DEFAULT '[]';
UPDATE trade SET line_outcomes = (
  SELECT json_group_array(CASE
      WHEN json_extract(item.value, '$.direction') IS NOT 'given' THEN NULL
      WHEN trade.wfm_closed != 0 THEN json('{"outcome":"adjusted"}')
      ELSE json('{"outcome":"not_adjusted"}')
    END ORDER BY item.key)
  FROM json_each(trade.items) AS item)
WHERE json_valid(items) AND json_type(items) = 'array';
ALTER TABLE trade DROP COLUMN wfm_closed;
"#,
    // The reload-restore snapshot moved to `last-owned-v2`, and the webview
    // blanked the old row on every save to free it. Delete it once here so
    // no save has to.
    r#"
DELETE FROM setting WHERE key = 'last-owned';
"#,
];

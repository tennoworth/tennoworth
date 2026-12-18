#!/usr/bin/env bash
# Refresh market.json: full WFM scrape (~55-65 min; one worker per request the
# signed policy allows in flight, so the 500 ms start-to-start pacing is what
# binds, and items under the volume gate skip the orders call) → CSV, then
# rebuild the full-shape snapshot. This is the ONE production scrape entrypoint,
# driven by the self-hosted systemd timer. `scrape` produces wfm_results.csv in
# DATA and `build` renders market.json into PUBLISH; neither is the checkout, so
# a pull can neither discard the live data nor be blocked by it.
#
# Environment (all optional):
#   DATA     the sweep's own state: CSV, statistics cache, WFM cooldown and
#            policy copy (default /srv/wfm/data/scrape)
#   PUBLISH  what the site serves (default /srv/wfm/data/public). A local run
#            sets DATA=. PUBLISH=frontend/public from the repository root.
#   SCRAPE_BIN  Rust pipeline binary      (default /srv/wfm/bin/tennoworth-pipeline)
#   STATS_INTERVAL  how long an item's statistics are reused (default 24h);
#               empty fetches every item's statistics every sweep
#   STATS_CACHE   where reused statistics are kept (default stats-cache.json,
#               beside the CSV)
#   HISTORY     1 (default) also refresh history.json from relics.run after the
#               build; 0 skips it for a one-off local scrape
#   SIGNING_KEY  Minisign secret key that signs market.json and history.json for
#               the desktop (default /etc/tennoworth/artifact-signing.key);
#               empty skips signing for a local run
set -euo pipefail

DATA="${DATA:-/srv/wfm/data/scrape}"
PUBLISH="${PUBLISH:-/srv/wfm/data/public}"
CSV=wfm_results.csv
MIN_ROWS=800                 # absolute floor; a healthy scrape keeps ~2.6k
PUBLISH="$(cd "$PUBLISH" && pwd)"
cd "$DATA"

# Lock the publish directory's inode for the whole scrape so release
# preparation's paired copy of market.json and wfstat-catalog.json sees the
# complete previous generation or waits, never the catalog-first gap below.
exec 9<"$PUBLISH"
flock -n 9 || { echo "ABORT: another scrape or snapshot operation holds the output lock." >&2; exit 1; }

# Retain the row-count guard as an independent check on upstream shape changes.
prior=0
[ -f "$CSV" ] && prior=$(( $(wc -l < "$CSV") - 1 ))

SCRAPE_BIN="${SCRAPE_BIN:-/srv/wfm/bin/tennoworth-pipeline}"
[ -x "$SCRAPE_BIN" ] || { echo "ABORT: $SCRAPE_BIN is missing - the box needs it (deploy/install-pipeline.sh installs it)." >&2; exit 1; }

# Release desktops accept market.json and history.json only with a valid
# signature, so an unsigned production snapshot reaches nobody: check the key
# before an hour of scraping rather than after. The trusted comment names the
# file, so one file's signature cannot vouch for another.
SIGNING_KEY="${SIGNING_KEY-/etc/tennoworth/artifact-signing.key}"
if [ -n "$SIGNING_KEY" ]; then
  command -v minisign >/dev/null || { echo "ABORT: minisign is not installed; desktops would refuse the snapshot." >&2; exit 1; }
  [ -r "$SIGNING_KEY" ] || { echo "ABORT: cannot read $SIGNING_KEY; desktops would refuse the snapshot." >&2; exit 1; }
fi
sign() {
  [ -n "$SIGNING_KEY" ] || return 0
  # Written beside the file and renamed, so a reader never sees half a signature.
  minisign -S -s "$SIGNING_KEY" -m "$PUBLISH/$1" -x "$PUBLISH/.$1.minisig.tmp" \
    -t "tennoworth-artifact $1" </dev/null >/dev/null &&
    mv -f "$PUBLISH/.$1.minisig.tmp" "$PUBLISH/$1.minisig"
}
# An item with no trade in 48 hours is still priced when it averaged 0.1 a day
# over the four weeks before (about two trades): monthly relics and mods are
# things players own. They cost an orders request each, about 16 more minutes
# a sweep on 2026-12-18's catalogue.
SCRAPE_ARGS=(--filter "" --exclude "" --min-volume 1 --min-volume-28d 0.1 --out "$CSV")
# Daily medians move once a day and the 48-hour figures drift slowly, while
# the order book moves every sweep. A replay of an observation corpus
# (317 sweeps, 2026-09-16 to 2026-10-13) put six hours at 42% fewer requests
# with under 1% of top-100 candidates hidden past one extra sweep. A day
# matches how often the daily medians change and turns four full statistics
# refreshes a day into one; the other refresh triggers (first sight, an empty
# book, a reappearance) still fetch early. A missing or unreadable cache only
# costs a full refresh.
STATS_INTERVAL="${STATS_INTERVAL-24h}"
STATS_CACHE="${STATS_CACHE:-stats-cache.json}"
[ -n "$STATS_INTERVAL" ] && SCRAPE_ARGS+=(--stats-cache "$STATS_CACHE" --stats-interval "$STATS_INTERVAL")

# An older binary that exits 0 without writing the CSV would otherwise pass the
# row floor on the PREVIOUS file and republish it.
identity() { stat -c '%i:%s:%Y' "$CSV" 2>/dev/null || echo absent; }
csv_before=$(identity)

echo "scraper: $SCRAPE_BIN scrape"
"$SCRAPE_BIN" scrape "${SCRAPE_ARGS[@]}"

if [ "$(identity)" = "$csv_before" ]; then
  echo "ABORT: scrape exited 0 without replacing $CSV - refusing to rebuild the snapshot from the previous generation." >&2
  exit 1
fi

now=$(( $(wc -l < "$CSV") - 1 ))

if [ "$now" -lt "$MIN_ROWS" ] || { [ "$prior" -gt 0 ] && [ "$now" -lt $(( prior * 3 / 4 )) ]; }; then
  echo "ABORT: scrape kept $now rows (prior $prior) - looks truncated/throttled." >&2
  echo "Keeping the existing market.json; will retry on the next tick." >&2
  exit 1
fi

# `build` writes the catalog BEFORE the snapshot (both atomic tmp+rename), so a
# reader catching the gap sees new-catalog + old-market, never the reverse.
"$SCRAPE_BIN" build --data-dir "$DATA" --publish-dir "$PUBLISH"
sign market.json || { echo "ABORT: signing market.json failed; desktops keep their previous snapshot." >&2; exit 1; }
echo "scrape complete: $now rows, $(date -Is)"

# Long price history (relics.run → $PUBLISH/history.json). Production-only:
# the artifact is its own persisted state (only new days are fetched, normally
# one file per day). A failure here must not fail the scrape: history is a bonus
# surface, market.json is not.
if [ "${HISTORY:-1}" = "1" ]; then
  if ! "$SCRAPE_BIN" history --publish-dir "$PUBLISH"; then
    echo "history: update failed (market.json is unaffected); will retry on the next tick." >&2
  fi
  if [ -f "$PUBLISH/history.json" ] && ! sign history.json; then
    echo "history: signing failed; desktops keep their previous history." >&2
  fi
fi

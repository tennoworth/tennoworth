#!/bin/sh
set -eu
# Alert when one collector (usage, reports, feedback or
# diagnostics) is down, or when its
# published aggregate has not been recomputed for two hours. The feedback inbox
# and the diagnostics counter publish nothing, so they are asked for health, and
# the inbox once a day for free room.
case "${1:-}" in
  usage) port=8082; route=/api/usage/daily ;;
  reports) port=8083; route=/api/reports/prices ;;
  feedback) port=8086; route= ;;
  diagnostics) port=8087; route= ;;
  *) echo 'usage: monitor-collector.sh usage|reports|feedback|diagnostics' >&2; exit 2 ;;
esac
# Both endpoints answer 503 while a request or the maintenance tick holds the
# store lock. That is contention, not an outage, so retry briefly before the
# unit fails and alerts; the pullers do the same.
get() {
  for attempt in 1 2 3; do
    curl --fail --silent --show-error --max-time 5 "$1" && return 0
    if [ "$attempt" -lt 3 ]; then sleep 2; fi
  done
  return 1
}
get "http://127.0.0.1:$port/health" >/dev/null
if [ -z "$route" ]; then
  [ "$1" = feedback ] || exit 0
  # A nearly full inbox lasts until reports are deleted, so it alerts at one time
  # of day and not at every run. The window outlasts the timer's interval, so no
  # day is missed; a second alert that day is possible.
  case "$(date -u +%H%M)" in 120[0-6]) ;; *) exit 0 ;; esac
  get "http://127.0.0.1:$port/room" >/dev/null && exit 0
  echo 'The feedback inbox is nearly full, or cannot say. Delete reports to make room.' >&2
  exit 1
fi
# Parsed with sed rather than jq: nothing provisions jq on the box.
updated=$(get "http://127.0.0.1:$port$route" \
  | sed -n 's/.*"updated_at"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p')
[ -n "$updated" ]
last=$(date -d "$updated" +%s)
now=$(date +%s)
[ "$last" -le "$now" ] && [ "$((now-last))" -lt 7200 ]

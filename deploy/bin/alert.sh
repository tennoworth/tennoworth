#!/usr/bin/env bash
# Must never fail: an OnFailure handler that itself fails just adds a second
# failed unit and buries the first.
set -uo pipefail

UNIT="${1:-unknown.service}"

# Optional config: WFM_ALERT_LOG=... (where incidents are appended) and
# ALERT_WEBHOOK_URL=... (anything that accepts a POST body).
ENV_FILE="${WFM_ALERT_ENV:-/etc/wfm-alert.env}"
# shellcheck disable=SC1090
[ -r "$ENV_FILE" ] && . "$ENV_FILE"
LOG="${WFM_ALERT_LOG:-/srv/wfm/alerts.log}"

stamp=$(date -u +%Y-%m-%dT%H:%M:%SZ)
result=$(systemctl show "$UNIT" -p Result --value 2>/dev/null || echo unknown)
context=$(journalctl -u "$UNIT" --no-pager -o cat -n 12 2>/dev/null | tail -12)

{
  echo "=== $stamp  $UNIT  result=$result"
  printf '%s\n' "$context" | sed 's/^/    /'
} >> "$LOG" 2>/dev/null || true

echo "WFM_ALERT $UNIT failed (result=$result) at $stamp" >&2

if [ -n "${ALERT_WEBHOOK_URL:-}" ]; then
  body=$(printf 'TennoWorth box: %s failed (result=%s) at %s\n\n%s' \
    "$UNIT" "$result" "$stamp" "$context")
  curl -fsS --max-time 15 -X POST -H 'Content-Type: text/plain' \
    --data-binary "$body" "$ALERT_WEBHOOK_URL" >/dev/null 2>&1 \
    || echo "WFM_ALERT webhook POST failed for $UNIT" >&2
fi

exit 0

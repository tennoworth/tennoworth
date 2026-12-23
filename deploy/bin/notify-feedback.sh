#!/bin/sh
set -eu
# Tell the maintainer that players sent feedback. The message holds counts by
# type and nothing a player wrote: the webhook is a third party's server, and
# the reports themselves stay in the inbox. One message a run, however many
# arrived, so a flood of reports is not a flood of messages.
[ -n "${FEEDBACK_WEBHOOK_URL:-}" ] || exit 0
inbox="${FEEDBACK_BIN:-/srv/wfm/bin/tennoworth-feedback}"
pending=$("$inbox" pending)
[ -n "$pending" ] || exit 0
newest=$(printf '%s\n' "$pending" | sed -n 1p)
message=$(printf '%s\n' "$pending" | sed -n 2p)
# The address is a secret, so it goes in on stdin and never on a command line.
printf 'url = "%s"\n' "$FEEDBACK_WEBHOOK_URL" \
  | curl --config - --fail --silent --show-error --max-time 15 --output /dev/null \
      --header 'Content-Type: application/json' --data-raw "$message"
# Only after it was delivered: a failed message is tried again next time.
"$inbox" announced "$newest"

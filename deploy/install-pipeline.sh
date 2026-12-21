#!/usr/bin/env bash
# Deploy the wfm-scrape pipeline to the host from a reviewed revision. The
# scrape is host-only infrastructure (pipeline binary, verifier, driver script,
# host check and units; nothing a user installs contains them) so it skips the
# GitHub release relay and installs an immutable revision directly.
#
# Load-bearing order: the tree is clean and the revision is on the remote; the
# crate gates pass (the only check against field drift and crash-family
# regressions); the artifact links no newer glibc than the box; the sweep timer
# is held and any running sweep drained so one sweep cannot span two releases;
# the release is proven on the box while the live paths still run the previous
# one; only then are the live paths replaced; deployed.json records it; the
# schedule is restored before the host check is armed.
#
# Environment:
#   HOST          ssh target                (default wfm)
#   REVISION      commit to deploy          (default HEAD)
#   HOST_ROOT     deployment root on the box (default /srv/wfm)
#   SSH / SCP     ssh and scp commands  (default "ssh" and "scp")
#   DRY_RUN       1 builds and checks, then prints what it would install
#   TENNOWORTH_WFM_POLICY_PUBLIC_KEY  required; the base64 Minisign public key
set -euo pipefail

HOST="${HOST:-wfm}"
# Overridable when a session cannot read the system ssh config, and unquoted at
# the call sites so SSH can carry options (SSH='ssh -F path').
SSH="${SSH:-ssh}"
SCP="${SCP:-scp}"
HOST_ROOT="${HOST_ROOT:-/srv/wfm}"
REVISION="${REVISION:-$(git rev-parse HEAD)}"
DRY_RUN="${DRY_RUN:-0}"
RELEASES="$HOST_ROOT/releases"
STAGING="$HOST_ROOT/staging/$REVISION"
PUBLISHED_POLICY_URL=https://github.com/tennoworth/tennoworth/releases/download/wfm-policy-latest/wfm-policy.json
REMOTE="${REMOTE:-github}"

: "${TENNOWORTH_WFM_POLICY_PUBLIC_KEY:?set TENNOWORTH_WFM_POLICY_PUBLIC_KEY - without it the deployed scraper silently ignores the signed policy}"

say() { printf '%s\n' "$*"; }
die() { printf 'ABORT: %s\n' "$*" >&2; exit 1; }

[ -z "$(git status --porcelain)" ] || die "the working tree is dirty; deploy a committed revision"
[ "$(git rev-parse HEAD)" = "$REVISION" ] || die "REVISION must be HEAD ($(git rev-parse --short HEAD)) for a reproducible build"
git rev-parse --verify --quiet "$REMOTE/develop" >/dev/null || die "fetch $REMOTE first"
git merge-base --is-ancestor "$REVISION" "$REMOTE/develop" \
  || die "$REVISION is not on $REMOTE/develop - deploy a reviewed revision"
ROOT="$(git rev-parse --show-toplevel)"
say "deploying $(git rev-parse --short "$REVISION") from $(git branch --show-current 2>/dev/null || echo 'a detached HEAD')"

say "checks: cargo test + clippy -p wfm-scrape"
# The workspace root is rust/, not the repository root.
(cd "$ROOT/rust" && cargo test -p wfm-scrape)
(cd "$ROOT/rust" && cargo clippy -p wfm-scrape --all-targets)

say "build: release, locked, policy key compiled in"
(cd "$ROOT/rust" && TENNOWORTH_WFM_POLICY_PUBLIC_KEY="$TENNOWORTH_WFM_POLICY_PUBLIC_KEY" \
  cargo build --release --locked -p wfm-scrape)
# The policy proof must come from this revision's own verifier: both binaries
# compile wfm-client's single option_env! into PUBLIC_KEY, so a verifier built
# here with the same key accepts the live policy only when that key signed it.
(cd "$ROOT/rust" && TENNOWORTH_WFM_POLICY_PUBLIC_KEY="$TENNOWORTH_WFM_POLICY_PUBLIC_KEY" \
  cargo build --release --locked -p wfm-client --bin wfm-policy)
# Honor CARGO_TARGET_DIR: CI and sandboxes set it, so the artifact is not under
# rust/target when they do.
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/rust/target}"
ARTIFACT="$TARGET_DIR/release/tennoworth-pipeline"
VERIFIER_ARTIFACT="$TARGET_DIR/release/wfm-policy"
[ -x "$ARTIFACT" ] || die "no artifact at $ARTIFACT"
[ -x "$VERIFIER_ARTIFACT" ] || die "no verifier at $VERIFIER_ARTIFACT"

# The box is usually newer than the build host, but glibc has no forward
# compatibility: a symbol newer than the box's fails at start. Compare symbol
# versions rather than trusting the build host.
BOX_GLIBC="$($SSH "$HOST" "ldd --version | head -1 | grep -oE '[0-9]+\.[0-9]+$'")"
[ -n "$BOX_GLIBC" ] || die "could not read the box's glibc version"
WANTED_GLIBC="$(objdump -T "$ARTIFACT" "$VERIFIER_ARTIFACT" | grep -oE 'GLIBC_[0-9]+\.[0-9]+' | sed 's/GLIBC_//' | sort -V | tail -1)"
[ -n "$WANTED_GLIBC" ] || die "could not read the artifact's required glibc symbols"
newest="$(printf '%s\n%s\n' "$BOX_GLIBC" "$WANTED_GLIBC" | sort -V | tail -1)"
[ "$newest" = "$BOX_GLIBC" ] \
  || die "artifact needs GLIBC_$WANTED_GLIBC but the box has $BOX_GLIBC"
say "glibc: needs <= $WANTED_GLIBC, box has $BOX_GLIBC"

CHECKSUM="$(sha256sum "$ARTIFACT" | cut -d' ' -f1)"
VERIFIER_CHECKSUM="$(sha256sum "$VERIFIER_ARTIFACT" | cut -d' ' -f1)"
say "sha256 $CHECKSUM"

if [ "$DRY_RUN" = 1 ]; then
  say "DRY RUN - would install to $RELEASES/$REVISION and record $HOST_ROOT/deployed.json"
  exit 0
fi

# The pipeline writes only under $HOST_ROOT/data; a box whose live files still
# sit in the checkout would come out serving nothing.
$SSH "$HOST" "test -f '$HOST_ROOT/data/public/market.json' && test -d '$HOST_ROOT/data/scrape'" \
  || die "$HOST_ROOT/data/public/market.json is missing - move the live data out of the checkout first"

# Stopping the timer does not stop a sweep already elapsing; checking for an
# idle box before staging does not close the window because the timer can fire
# mid-install, so it stays stopped for the whole operation.
#
# Arm the restore before the stop: a trap armed after an SSH session that died
# mid-stop would never run. A SIGKILL or power loss runs none of this, but the
# unit stays enabled so a reboot re-arms it through timers.target.
TIMER_HELD=1
restore_timer() {
  [ "${TIMER_HELD:-0}" = 1 ] || return 0
  TIMER_HELD=0
  # Return non-zero when the restore does not take effect: the EXIT trap discards
  # the status, but the success path calls this explicitly and a deploy that
  # leaves the box with no schedule must not report success.
  $SSH "$HOST" "systemctl start tennoworth-scrape.timer" && return 0
  say "WARNING: restore the timer by hand and confirm it: systemctl list-timers tennoworth-scrape.timer; systemctl start tennoworth-scrape.timer"
  return 1
}
trap restore_timer EXIT

$SSH "$HOST" "systemctl stop tennoworth-scrape.timer >/dev/null 2>&1 || true; ! systemctl is-active --quiet tennoworth-scrape.timer" \
  || die "could not stop tennoworth-scrape.timer; refusing to install under a live schedule"

# Decide on the state string, not the exit status: an unreadable state taken as
# idle would let the install run under a live sweep.
sweep_state() {
  local states state running=""
  if ! states="$($SSH "$HOST" "systemctl is-active tennoworth-scrape.service" 2>/dev/null)"; then
    :
  fi
  [ "$(printf '%s\n' "$states" | grep -c .)" = 1 ] \
    || die "could not read tennoworth-scrape.service state (got '${states:-nothing}'); refusing to install"
  while IFS= read -r state; do
    case "$state" in
      active|activating|deactivating) running="$state" ;;
      inactive|failed) ;;
      *) die "could not read tennoworth-scrape.service state (got '$state'); refusing to install" ;;
    esac
  done <<<"$states"
  printf '%s\n' "${running:-inactive}"
}

# Wait the sweep out before writing anything: a transitional state means it is
# still running, and one sample can leave it running through the install.
while :; do
  state="$(sweep_state)"
  case "$state" in
    active|activating|deactivating)
      say "a sweep is $state; holding the schedule until it reaches a terminal state"
      sleep 30 ;;
    inactive|failed) break ;;
  esac
done

say "staging to $STAGING"
$SSH "$HOST" "install -d -m 0755 -o root -g root '$STAGING'"
$SCP -q "$ARTIFACT" "$HOST:$STAGING/tennoworth-pipeline"
$SCP -q "$VERIFIER_ARTIFACT" "$HOST:$STAGING/wfm-policy"
$SCP -q deploy/bin/run-scrape.sh deploy/systemd/tennoworth-scrape.service deploy/systemd/tennoworth-scrape.timer "$HOST:$STAGING/"
$SCP -q deploy/systemd/tennoworth-art.service deploy/systemd/tennoworth-art.timer "$HOST:$STAGING/"
$SCP -q deploy/systemd/tennoworth-open-reports.service deploy/systemd/tennoworth-open-reports.timer "$HOST:$STAGING/"
$SCP -q deploy/bin/host-check.sh deploy/systemd/tennoworth-host-check.service deploy/systemd/tennoworth-host-check.timer "$HOST:$STAGING/"

# Stage and prove the release before the live paths move: a rejected policy
# must leave what is deployed exactly as it was, not a half-swapped tree that
# the restored timer then runs against.
$SSH "$HOST" bash -s <<REMOTE_RELEASE
set -euo pipefail
install -d -m 0755 -o root -g root "$RELEASES/$REVISION"
install -m 0755 "$STAGING/tennoworth-pipeline" "$RELEASES/$REVISION/tennoworth-pipeline"
install -m 0755 "$STAGING/wfm-policy" "$RELEASES/$REVISION/wfm-policy"
install -m 0755 "$STAGING/run-scrape.sh" "$RELEASES/$REVISION/run-scrape.sh"
install -m 0644 "$STAGING/tennoworth-scrape.service" "$RELEASES/$REVISION/tennoworth-scrape.service"
install -m 0644 "$STAGING/tennoworth-scrape.timer" "$RELEASES/$REVISION/tennoworth-scrape.timer"
install -m 0644 "$STAGING/tennoworth-art.service" "$RELEASES/$REVISION/tennoworth-art.service"
install -m 0644 "$STAGING/tennoworth-art.timer" "$RELEASES/$REVISION/tennoworth-art.timer"
install -m 0644 "$STAGING/tennoworth-open-reports.service" "$RELEASES/$REVISION/tennoworth-open-reports.service"
install -m 0644 "$STAGING/tennoworth-open-reports.timer" "$RELEASES/$REVISION/tennoworth-open-reports.timer"
install -m 0755 "$STAGING/host-check.sh" "$RELEASES/$REVISION/host-check.sh"
install -m 0644 "$STAGING/tennoworth-host-check.service" "$RELEASES/$REVISION/tennoworth-host-check.service"
install -m 0644 "$STAGING/tennoworth-host-check.timer" "$RELEASES/$REVISION/tennoworth-host-check.timer"
REMOTE_RELEASE

SCRAPER="$RELEASES/$REVISION/tennoworth-pipeline"
VERIFIER="$RELEASES/$REVISION/wfm-policy"

$SSH "$HOST" "'$SCRAPER' 2>&1 | grep -q 'usage: tennoworth-pipeline'" \
  || die "the built binary does not run on the box"
[ "$($SSH "$HOST" "sha256sum '$SCRAPER' | cut -d' ' -f1")" = "$CHECKSUM" ] \
  || die "the release binary is not the one that was built"
[ "$($SSH "$HOST" "sha256sum '$VERIFIER' | cut -d' ' -f1")" = "$VERIFIER_CHECKSUM" ] \
  || die "the release verifier is not the one that was built"

# A missing verifier or policy is fatal: warning past it is how a scraper built
# without the key silently ignores the signed policy.
$SSH "$HOST" "test -x '$VERIFIER'" || die "no verifier in $RELEASES/$REVISION"
$SSH "$HOST" "test -f '$HOST_ROOT/policy/wfm-policy.json'" || die "no policy at $HOST_ROOT/policy/wfm-policy.json"
if $SSH "$HOST" "'$VERIFIER' '$HOST_ROOT/policy/wfm-policy.json'"; then
  say "policy: revision-bound verifier accepts the live policy"
else
  # After a key rotation the live policy is still signed with the retired key.
  # Accept that only when the published policy verifies with this build's key
  # as a newer revision of the live one; a build with the wrong key still fails.
  $SSH "$HOST" "curl --fail --silent --show-error --location --max-time 15 --max-filesize 65536 -o '$STAGING/published-policy.json' '$PUBLISHED_POLICY_URL' && '$VERIFIER' '$STAGING/published-policy.json' '$HOST_ROOT/policy/wfm-policy.json'" \
    || die "the revision's verifier rejects the live policy - key mismatch"
  say "policy: the live policy predates a key rotation; its published successor verifies with this key"
fi

$SSH "$HOST" bash -s <<REMOTE_ACTIVATE
set -euo pipefail
# Running paths stay where the units expect them; the release directory is the
# rollback unit, not a new layout.
install -m 0755 "$RELEASES/$REVISION/tennoworth-pipeline" "/srv/wfm/bin/tennoworth-pipeline"
# The policy puller verifies each download with this binary, so it must carry
# the same public key as the scraper it serves; a stale hand-installed copy
# would refuse every new policy after a key rotation.
install -m 0755 "$RELEASES/$REVISION/wfm-policy" "/srv/wfm/bin/wfm-policy"
install -m 0755 "$RELEASES/$REVISION/run-scrape.sh" "/srv/wfm/run-scrape.sh"
install -m 0644 "$RELEASES/$REVISION/tennoworth-scrape.service" /etc/systemd/system/tennoworth-scrape.service
install -m 0644 "$RELEASES/$REVISION/tennoworth-scrape.timer" /etc/systemd/system/tennoworth-scrape.timer
install -m 0644 "$RELEASES/$REVISION/tennoworth-art.service" /etc/systemd/system/tennoworth-art.service
install -m 0644 "$RELEASES/$REVISION/tennoworth-art.timer" /etc/systemd/system/tennoworth-art.timer
install -m 0644 "$RELEASES/$REVISION/tennoworth-open-reports.service" /etc/systemd/system/tennoworth-open-reports.service
install -m 0644 "$RELEASES/$REVISION/tennoworth-open-reports.timer" /etc/systemd/system/tennoworth-open-reports.timer
install -m 0755 "$RELEASES/$REVISION/host-check.sh" "/srv/wfm/host-check.sh"
install -m 0644 "$RELEASES/$REVISION/tennoworth-host-check.service" /etc/systemd/system/tennoworth-host-check.service
install -m 0644 "$RELEASES/$REVISION/tennoworth-host-check.timer" /etc/systemd/system/tennoworth-host-check.timer
# ProtectSystem=strict grants write access to exactly this path and systemd
# refuses a unit whose ReadWritePaths does not exist. The publisher reads the
# report through its group; a box without the dashboard keeps it root's. Escaped
# so the group lookup runs on the box.
install -d -m 0750 -o root -g "\$(getent group tennoworth-publisher >/dev/null && echo tennoworth-publisher || echo root)" "$HOST_ROOT/data/host-check"
systemctl daemon-reload
# No --now: the timer starts only once every check has passed. A fresh box
# otherwise has units and nothing scheduled; enable --now would reopen the window
# the hold exists to close.
systemctl enable tennoworth-scrape.timer
REMOTE_ACTIVATE

[ "$($SSH "$HOST" "sha256sum /srv/wfm/bin/tennoworth-pipeline | cut -d' ' -f1")" = "$CHECKSUM" ] \
  || die "the live binary is not the one that was built"

$SSH "$HOST" "cat > '$HOST_ROOT/deployed.json'" <<RECORD
{
  "revision": "$REVISION",
  "built_at": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "sha256": "$CHECKSUM",
  "glibc_needed": "$WANTED_GLIBC",
  "glibc_on_box": "$BOX_GLIBC"
}
RECORD

# The host check is armed only after the schedule is restored, or it reports on
# a box that is still deploying. restore_timer is the same call the failure path
# makes and disarms the trap so success does not start the timer twice.
restore_timer

$SSH "$HOST" "systemctl enable --now tennoworth-host-check.timer"
# Item pictures: daily, and harmless before the first sweep (it exits when
# market.json or the sources list is not there yet).
$SSH "$HOST" "systemctl enable --now tennoworth-art.timer"
# The open price reports list the app and the site read for "Already reported?".
$SSH "$HOST" "systemctl enable --now tennoworth-open-reports.timer"
# The dashboard's pipeline jobs: the job path template ships with the dashboard,
# so only a box that has it gets the instances.
$SSH "$HOST" "if [ -f /etc/systemd/system/tennoworth-job@.path ]; then systemctl enable --now tennoworth-job@scrape.path tennoworth-job@host-check.path; fi"

# A check that leaves no report means the installed units are broken, and a
# failing check means the box is not healthy enough to leave unattended. The
# start's own status is ignored because a not-ready check exits non-zero, so the
# report is the only verdict; clear the old one first or it would stand in for a
# check that never ran.
$SSH "$HOST" "rm -f '$HOST_ROOT/data/host-check/report.json'" \
  || die "could not clear the previous host-check report"
$SSH "$HOST" "systemctl start tennoworth-host-check.service" || true
$SSH "$HOST" "test -s '$HOST_ROOT/data/host-check/report.json'" \
  || die "the host check produced no report - the installed units are not working"
READY="$($SSH "$HOST" "grep -o '\"ready\":[a-z ]*' '$HOST_ROOT/data/host-check/report.json' 2>/dev/null | head -1")"
case "$READY" in
  *true*)
    say "host check: healthy ($HOST_ROOT/data/host-check/report.json on the box)";;
  *)
    # The release is installed and the schedule is running; what failed is the
    # gate this deployment is required to pass.
    say "host check: NOT HEALTHY ($READY)"
    die "the host check does not pass on the box - fix what it reports rather than disabling the check (report at $HOST_ROOT/data/host-check/report.json)";;
esac

say "deployed $(git rev-parse --short "$REVISION"); rollback: install a previous $RELEASES/<rev>/ by hand and daemon-reload"

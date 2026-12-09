#!/usr/bin/env bash
# Install the box's services around the pipeline: the opt-in collectors and
# their pullers and monitors, the private dashboard's publisher, its job paths
# and backup, and the player-count log. Run INSIDE the container as root, from
# the checkout at /srv/wfm/app, after setup-container.sh and BEFORE
# install-pipeline.sh: the pipeline deploy gives the host check's report to the
# publisher's group and arms the scrape and host-check jobs only if they exist
# when it runs (re-run it if this script came later). Safe to re-run: every
# file is replaced from the checkout and every enable is idempotent. A re-run
# restarts nothing, so a running service whose unit file changed keeps its old
# settings until `systemctl restart <unit>`.
#
# It installs no binary and no secret. The collector pullers fetch the signed
# collector builds into /srv/wfm/bin and verify them against
# /etc/tennoworth/collector-signing.pub, which must be in place first. The
# publisher binary and /etc/tennoworth-publisher.env (root, 0600) are placed by
# hand; the publisher, its backup and its backup job wait until both exist.
# pull-app.sh also keeps the three scripts below current between runs.
set -euo pipefail

REPO=/srv/wfm/app
DEPLOY="$REPO/deploy"
SYSTEMD=/etc/systemd/system
COLLECTORS=(usage reports)

[[ -d "$DEPLOY/systemd" ]] || { echo "ERROR: expected the checkout at $REPO." >&2; exit 1; }

echo "==> Service accounts"
# Each collector and the publisher run as their own account, so one cannot
# read another's database.
for c in "${COLLECTORS[@]}"; do
  id "tennoworth-$c" >/dev/null 2>&1 \
    || useradd --system --create-home --home-dir "/home/tennoworth-$c" --shell /usr/sbin/nologin "tennoworth-$c"
done
id tennoworth-publisher >/dev/null 2>&1 \
  || useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin tennoworth-publisher

echo "==> Scripts root runs"
# Root owns them, beside the other scripts under /srv/wfm (see setup-container).
for script in pull-collector.sh monitor-collector.sh log-players.sh; do
  install -m 0755 -o root -g root "$DEPLOY/bin/$script" "/srv/wfm/$script"
done

echo "==> Paths the units write"
install -d -m 0755 -o wfm -g wfm /srv/wfm/players
install -d -m 0755 -o tennoworth-publisher -g tennoworth-publisher /srv/wfm/announcements
install -m 0644 "$DEPLOY/systemd/tennoworth-dashboard.conf" /etc/tmpfiles.d/tennoworth-dashboard.conf
systemd-tmpfiles --create /etc/tmpfiles.d/tennoworth-dashboard.conf

echo "==> Units"
for unit in tennoworth-collector@.service \
  tennoworth-collector-pull@.service tennoworth-collector-pull@.timer \
  tennoworth-collector-monitor@.service tennoworth-collector-monitor@.timer \
  tennoworth-publisher.service tennoworth-backup.service tennoworth-backup.timer \
  tennoworth-players.service tennoworth-players.timer tennoworth-job@.path; do
  install -m 0644 "$DEPLOY/systemd/$unit" "$SYSTEMD/$unit"
done
systemctl daemon-reload

# The pullers install each collector's first build and start it. A collector
# whose binary is already there is started now: a puller that finds the same
# build leaves the service as it is.
# The monitor waits for the collector too: armed before the first build it
# fires at once and alerts while the puller is still downloading.
for c in "${COLLECTORS[@]}"; do
  systemctl enable --now "tennoworth-collector-pull@$c.timer"
  if [[ -x "/srv/wfm/bin/tennoworth-$c" ]]; then
    systemctl enable --now "tennoworth-collector@$c.service" "tennoworth-collector-monitor@$c.timer"
  else
    systemctl enable "tennoworth-collector@$c.service" "tennoworth-collector-monitor@$c.timer"
  fi
done
systemctl enable --now tennoworth-players.timer
# install-pipeline.sh arms the scrape and host-check jobs with the units they start.
systemctl enable --now tennoworth-job@web-pull.path tennoworth-job@policy-pull.path

# The backup is the publisher's own snapshot, so it waits for the publisher:
# armed earlier it would fail and alert every night.
if [[ -x /srv/wfm/bin/tennoworth-publisher && -f /etc/tennoworth-publisher.env ]]; then
  systemctl enable --now tennoworth-publisher.service tennoworth-backup.timer tennoworth-job@backup.path
else
  echo "NOTE: the publisher, its backup timer and backup job are not enabled yet:"
  echo "      place /srv/wfm/bin/tennoworth-publisher and /etc/tennoworth-publisher.env"
  echo "      (root, 0600), then re-run this script."
fi

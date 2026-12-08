#!/usr/bin/env bash
# Install the box's services around the pipeline: the opt-in collectors and
# their pullers and monitors, the private dashboard's publisher, its job paths
# and backup, and the player-count log. Run INSIDE the container as root, after
# setup-container.sh, from the checkout at /srv/wfm/app. Safe to re-run: every
# file is replaced from the checkout and every enable is idempotent.
#
# It installs no binary and no secret. The collector pullers fetch the signed
# collector builds into /srv/wfm/bin; the publisher binary and
# /etc/tennoworth-publisher.env (root, 0600) are placed by hand, and the
# publisher is not started until both exist.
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

# The pullers install each collector's first build; the collector itself is
# enabled now and starts once its binary is there.
for c in "${COLLECTORS[@]}"; do
  systemctl enable --now "tennoworth-collector-pull@$c.timer" "tennoworth-collector-monitor@$c.timer"
  systemctl enable "tennoworth-collector@$c.service"
done
systemctl enable --now tennoworth-players.timer tennoworth-backup.timer
# install-pipeline.sh arms the scrape and host-check jobs with the units they start.
systemctl enable --now tennoworth-job@backup.path tennoworth-job@web-pull.path tennoworth-job@policy-pull.path

if [[ -x /srv/wfm/bin/tennoworth-publisher && -f /etc/tennoworth-publisher.env ]]; then
  systemctl enable --now tennoworth-publisher.service
else
  systemctl enable tennoworth-publisher.service
  echo "NOTE: tennoworth-publisher.service is enabled but not started: place"
  echo "      /srv/wfm/bin/tennoworth-publisher and /etc/tennoworth-publisher.env"
  echo "      (root, 0600), then: systemctl start tennoworth-publisher.service"
fi

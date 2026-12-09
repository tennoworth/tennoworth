#!/usr/bin/env bash
# Provision the static-host container. Run INSIDE the unprivileged LXC as root
# (`pct enter <id>` from the Proxmox host), AFTER you've placed the repo at
# /srv/wfm/app. See the deploy runbook for the Proxmox-host steps (pct create,
# VLAN/firewall) that come first.
#
# Idempotent-ish: safe to re-run. Edit the CLOUDFLARED_TOKEN line or run the
# `cloudflared service install` step by hand.
#
# The pipeline itself is not installed here: deploy/install-pipeline.sh owns
# the scrape binary, its driver script and the tennoworth-scrape units, and installs
# them from a reviewed revision. This script provisions the box around it.
set -euo pipefail

REPO=/srv/wfm/app          # the git repo (Rust pipeline binary + frontend/public + frontend/dist)
DEPLOY="$REPO/deploy"

if [[ ! -d "$REPO/frontend" ]]; then
  echo "ERROR: expected the repo at $REPO (with frontend/ and deploy/)." >&2
  echo "Clone it there first, then re-run." >&2
  exit 1
fi

echo "==> Base packages"
apt-get update
apt-get install -y debian-keyring debian-archive-keyring apt-transport-https curl gpg
# Signs the published live data and verifies the collector builds and the web
# bundle before install.
apt-get install -y minisign

echo "==> Caddy"
if ! command -v caddy >/dev/null; then
  curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/gpg.key' \
    | gpg --dearmor -o /usr/share/keyrings/caddy-stable-archive-keyring.gpg
  curl -1sLf 'https://dl.cloudsmith.io/public/caddy/stable/debian.deb.txt' \
    > /etc/apt/sources.list.d/caddy-stable.list
  apt-get update && apt-get install -y caddy
fi

echo "==> Service user"
# wfm's home is a data directory rather than the deployment root. Root executes
# the scripts under /srv/wfm, so nothing root runs may sit beneath a directory
# the service user can write to - otherwise replacing a directory entry is
# enough to replace the program, however the file's own mode reads.
id wfm >/dev/null 2>&1 || useradd --system --create-home --home-dir /srv/wfm/data --shell /usr/sbin/nologin wfm
if [ "$(getent passwd wfm | cut -d: -f6)" != /srv/wfm/data ]; then
  # Installs that predate the split used /srv/wfm as the home. Re-point the
  # passwd entry only; no files move, and $HOME stays writable once the
  # deployment root becomes root-owned.
  usermod -d /srv/wfm/data wfm
fi
mkdir -p /srv/wfm/data
install -m 0755 "$DEPLOY/bin/pull-web.sh" /srv/wfm/pull-web.sh
install -m 0755 "$DEPLOY/bin/pull-policy.sh" /srv/wfm/pull-policy.sh
mkdir -p /srv/wfm/policy
# Without this the checkout at /srv/wfm/app only moves when a human moves it,
# and the copies under /srv/wfm drift from the repo silently - the box ran a
# retired pipeline 19 commits behind main for a week that way.
install -m 0755 "$DEPLOY/bin/pull-app.sh" /srv/wfm/pull-app.sh
# OnFailure handler for every unit below. Optional webhook config lives in
# /etc/wfm-alert.env (ALERT_WEBHOOK_URL=...); absent means log-only.
install -m 0755 "$DEPLOY/bin/alert.sh" /srv/wfm/alert.sh
mkdir -p /srv/wfm/bin

# Root owns the deployment root and every script a root unit executes. A
# blanket `chown -R wfm:wfm /srv/wfm` made all of them replaceable through
# their parent directory, which is a direct path from the service account to
# root. Only the paths a service genuinely writes are handed over, and each is
# named rather than inherited from a recursive chown.
chown root:root /srv/wfm
chown -R root:root /srv/wfm/bin
chown root:root /srv/wfm/*.sh
chown wfm:wfm /srv/wfm/data
# The sweep's own state, and what the site serves (Caddy reads it).
install -d -m 0750 -o wfm -g wfm /srv/wfm/data/scrape
install -d -m 0755 -o wfm -g wfm /srv/wfm/data/public
# The policy puller runs as wfm (tennoworth-policy-pull.service) and publishes here.
chown -R wfm:wfm /srv/wfm/policy
# Root installs the executed copies from the checkout, so a wfm-writable
# checkout was a route to code root would run. The pipeline now writes only
# under /srv/wfm/data, so the checkout is root's. The web bundle under
# frontend/dist is replaced by root (pull-web.sh) as well.
chown -R root:root "$REPO"

# The checkout used to be wfm-owned, which made git reject root's pullers as
# "dubious ownership" unless the path was vouched for. Root owns it now, so the
# exception that box once needed is removed rather than kept as a standing hole.
git config --system --unset-all safe.directory "$REPO" 2>/dev/null || true

echo "==> Signing keys"
# /etc/tennoworth holds two keys a human places, never this script:
#   artifact-signing.key  the box's own secret key for market.json and
#                         history.json, readable by wfm only (the scrape signs)
#   collector-signing.pub the public key of the CI-held collector key, checked
#                         before a collector binary is installed as root and
#                         before pull-web.sh unpacks the web bundle
# Generating the box key: `minisign -G -W -p artifact-signing.pub -s
# artifact-signing.key`; its public half is built into release desktops.
install -d -m 0755 -o root -g root /etc/tennoworth
[ -f /etc/tennoworth/artifact-signing.key ] && chown wfm:wfm /etc/tennoworth/artifact-signing.key \
  && chmod 0400 /etc/tennoworth/artifact-signing.key

echo "==> Caddy config"
if [ -s /etc/caddy/Caddyfile ] && ! grep -q 'frontend/dist' /etc/caddy/Caddyfile; then
  # A non-empty Caddyfile that isn't ours = this box already serves other sites.
  # Overwriting it would 502 every other hostname on reload. Skip + instruct.
  cp -n /etc/caddy/Caddyfile /etc/caddy/Caddyfile.bak 2>/dev/null || true
  echo "    Existing /etc/caddy/Caddyfile detected (backed up to .bak) - NOT overwriting."
  echo "    Paste the site block from $DEPLOY/caddy/Caddyfile into your config, pick a free"
  echo "    localhost port, point a tunnel hostname at it, then: systemctl reload caddy"
else
  install -m 0644 "$DEPLOY/caddy/Caddyfile" /etc/caddy/Caddyfile
  caddy validate --config /etc/caddy/Caddyfile
  systemctl enable --now caddy
  systemctl reload caddy
fi

# Units were named wfm-* before they took the project's name. Re-running this
# on such a box retires the ones it installs, so the old timers cannot keep
# firing beside the new ones.
for old in wfm-policy-pull.timer wfm-app-pull.timer; do
  systemctl disable --now "$old" >/dev/null 2>&1 || true
done
rm -f /etc/systemd/system/wfm-policy-pull.service /etc/systemd/system/wfm-policy-pull.timer \
  /etc/systemd/system/wfm-app-pull.service /etc/systemd/system/wfm-app-pull.timer \
  /etc/systemd/system/wfm-web-pull.service /etc/systemd/system/wfm-alert@.service

install -m 0644 "$DEPLOY/systemd/tennoworth-policy-pull.service" /etc/systemd/system/tennoworth-policy-pull.service
install -m 0644 "$DEPLOY/systemd/tennoworth-policy-pull.timer" /etc/systemd/system/tennoworth-policy-pull.timer
# Enable after installing the verifier with the dedicated public key.
if [ -x /srv/wfm/bin/wfm-policy ]; then
  systemctl daemon-reload
  systemctl enable --now tennoworth-policy-pull.timer
fi

# The scrape units come with the binary they execute, from
# deploy/install-pipeline.sh; provisioning the box never creates half that
# set on its own.
echo "==> App-pull timer, on-demand web pull"
install -m 0644 "$DEPLOY/systemd/tennoworth-alert@.service"      /etc/systemd/system/tennoworth-alert@.service
install -m 0644 "$DEPLOY/systemd/tennoworth-app-pull.service"    /etc/systemd/system/tennoworth-app-pull.service
install -m 0644 "$DEPLOY/systemd/tennoworth-app-pull.timer"      /etc/systemd/system/tennoworth-app-pull.timer
install -m 0644 "$DEPLOY/systemd/tennoworth-web-pull.service"    /etc/systemd/system/tennoworth-web-pull.service
systemctl daemon-reload
systemctl enable --now tennoworth-app-pull.timer

echo "==> Unattended security upgrades"
apt-get install -y unattended-upgrades
dpkg-reconfigure -plow unattended-upgrades || true

cat <<'NEXT'

==> Done with the local provisioning. Remaining steps (manual):

1. cloudflared (zero inbound ports). In the Cloudflare Zero Trust dashboard:
   Networks -> Tunnels -> Create tunnel "wfm-web" -> public hostname
   wfm.yourdomain.com -> http://localhost:8081 (match the Caddyfile port). Then here:

     curl -L -o cloudflared.deb \
       https://github.com/cloudflare/cloudflared/releases/latest/download/cloudflared-linux-amd64.deb
     apt-get install -y ./cloudflared.deb && rm cloudflared.deb
     cloudflared service install <YOUR_TUNNEL_TOKEN>
     systemctl status cloudflared

2. The site's pages are served from Cloudflare (deploy/cloudflare-web). The box
   keeps a rollback copy without building anything here (keep node/bun off the
   exposed box): tennoworth-web-pull.service fetches the web-latest release asset into
   $REPO/frontend/dist. It has no timer; populate the copy once now, and again
   before any rollback:
     systemctl start tennoworth-web-pull.service

3. Deploy the scrape pipeline from the maintainer checkout
   (deploy/install-pipeline.sh). It installs the binary, its driver script
   and the tennoworth-scrape units, enables the sweep timer, and refuses a revision
   that is not reviewed and clean. Kick a first sweep here:
     systemctl start tennoworth-scrape.service
     journalctl -u tennoworth-scrape.service -f
   Watch for repeated 429/403 (WFM 1015). The UA is a descriptive project
   string - the form WFM's rules require and the only one verified accepted -
   so this should be fine from a residential IP, but verify.

4. Verify the hosted page and data headers on the live HTTPS URL:
     curl -sI https://wfm.yourdomain.com | grep -iE 'strict-transport|frame-options|content-security'
   Then open the page in a browser, search for an item, and confirm in
   DevTools that the page loads with no CSP violations.
NEXT

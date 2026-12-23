#!/usr/bin/env bash
# Update the box's repo checkout at /srv/wfm/app. It also re-installs the
# deployed copies of the web, policy and collector pieces. The scrape
# pipeline is not one of them: deploy/install-pipeline.sh is the only installer
# of run-scrape.sh, the binary and the units. The checkout holds no live data
# (the pipeline writes under /srv/wfm/data), so a fast-forward is safe while a
# sweep runs.
set -euo pipefail

APP="${APP:-/srv/wfm/app}"
REMOTE="${REMOTE:-github}"
BRANCH="${BRANCH:-main}"
DEPLOY_ROOT="${DEPLOY_ROOT:-/srv/wfm}"

cd "$APP"

reconcile_deployed() {
  # Pulling is not enough: units execute copies under /srv/wfm that nothing else
  # refreshes, and scrape-owned files stay out because install-pipeline.sh is
  # their only writer. Even an up-to-date checkout reconciles, so a newly added
  # script lands on the next run.
  # This script reinstalls itself, so stage and rename, never install in place:
  # bash reads the running script incrementally.
  for f in alert.sh pull-app.sh pull-web.sh pull-policy.sh pull-collector.sh monitor-collector.sh notify-feedback.sh log-players.sh; do
    src="deploy/bin/$f"
    [ -f "$src" ] || continue
    if ! cmp -s "$src" "$DEPLOY_ROOT/$f" 2>/dev/null; then
      install -m 0755 "$src" "$DEPLOY_ROOT/$f.new" \
        && mv -f "$DEPLOY_ROOT/$f.new" "$DEPLOY_ROOT/$f" \
        && echo "  reinstalled $DEPLOY_ROOT/$f"
    fi
  done

  # The Caddyfile is a copy under /etc that nothing else reconciles; a stale
  # copy can serve the baked dist/ instead of the live public/ file.
  for f in Caddyfile Caddyfile-admin; do
    [ -f "deploy/caddy/$f" ] && [ -f /etc/caddy/Caddyfile ] || continue
    cmp -s "deploy/caddy/$f" "/etc/caddy/$f" \
      || echo "  CADDY DRIFT: /etc/caddy/$f differs from deploy/caddy/$f - install it, 'caddy validate', then reload"
  done

  # Units need root plus a daemon-reload, so report rather than act; the sweep
  # and the host check belong to the pipeline deploy.
  for src in deploy/systemd/*.service deploy/systemd/*.timer deploy/systemd/*.path; do
    [ -f "$src" ] || continue
    case "${src#deploy/systemd/}" in tennoworth-scrape.*|tennoworth-host-check.*) continue;; esac
    dst="/etc/systemd/system/${src#deploy/systemd/}"
    [ -f "$dst" ] || continue
    cmp -s "$src" "$dst" || echo "  UNIT DRIFT: $dst differs from $src - install it and daemon-reload"
  done
}

before=$(git rev-parse --short HEAD)
git fetch --quiet "$REMOTE" "$BRANCH"
target=$(git rev-parse --short "$REMOTE/$BRANCH")

if [ "$(git rev-parse HEAD)" = "$(git rev-parse "$REMOTE/$BRANCH")" ]; then
  echo "already at $before - nothing to pull"
  reconcile_deployed
  exit 0
fi

# Untracked files the incoming commits add abort the merge. A byte-identical
# copy is dropped; a differing one is a human decision, never overwritten.
incoming_untracked=$(git diff --name-only --diff-filter=A HEAD "$REMOTE/$BRANCH" 2>/dev/null || true)
for f in $incoming_untracked; do
  [ -f "$f" ] || continue
  git ls-files --error-unmatch "$f" >/dev/null 2>&1 && continue
  if git show "$REMOTE/$BRANCH:$f" 2>/dev/null | cmp -s - "$f"; then
    rm -f "$f" && echo "  cleared identical untracked $f (merge will restore it)"
  else
    echo "ABORT: untracked $f differs from the incoming version." >&2
    echo "  Compare and remove it yourself; refusing to overwrite." >&2
    exit 1
  fi
done

git merge --ff-only "$REMOTE/$BRANCH"
echo "pulled: $before -> $target"

reconcile_deployed

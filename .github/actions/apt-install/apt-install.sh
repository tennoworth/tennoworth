#!/usr/bin/env bash
# Installs the packages named as arguments. `apt-get update` exits 0 when an
# index fails to download, and Acquire::Retries only retries single fetches
# inside one run, so a mirror blip leaves a stale index and the install then
# fails with "Unable to locate package". Retrying the update and install
# together is what recovers from that.
set -euo pipefail

waits=(15 30)
attempts=$((${#waits[@]} + 1))
for ((attempt = 1; ; attempt++)); do
  if sudo apt-get -o Acquire::Retries=5 update -qq \
    && sudo apt-get -o Acquire::Retries=5 install -y -qq --no-install-recommends "$@"; then
    exit 0
  fi
  if ((attempt == attempts)); then
    echo "::error::apt could not install $* after $attempts attempts" >&2
    exit 1
  fi
  wait="${waits[attempt - 1]}"
  echo "::warning::apt install failed (attempt $attempt of $attempts); retrying in ${wait}s"
  sleep "$wait"
done

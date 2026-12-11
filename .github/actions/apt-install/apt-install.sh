#!/usr/bin/env bash
# Installs the packages named as arguments. `apt-get update` exits 0 when an
# index fails to download, and Acquire::Retries only retries single fetches
# inside one run, so a mirror blip leaves a stale index and the install then
# fails with "Unable to locate package". Retrying the update and install
# together is what recovers from that.
#
# A hosted VM occasionally boots with no Ubuntu archive configured at all:
# update fetches only third-party sources, exits 0, and every retry fails the
# same way. That case is detected after the update and repaired by writing
# the archive source, since retrying cannot fix it.
set -euo pipefail

# Overridable so the test can run the script without touching the host.
sources_dir="${APT_SOURCES_DIR:-/etc/apt/sources.list.d}"
os_release="${OS_RELEASE_FILE:-/etc/os-release}"

# A workflow command takes one line, so newlines in the message are encoded.
warn() {
  local message="${1//%/%25}"
  message="${message//$'\r'/%0D}"
  echo "::warning::${message//$'\n'/%0A}"
}

# The policy is captured before matching: under pipefail, grep -q exiting
# early would fail the pipeline with SIGPIPE and read as a missing archive.
has_ubuntu_archive() {
  local policy
  policy="$(apt-cache policy 2>&1)" || return 1
  grep -q 'o=Ubuntu,a=' <<<"$policy"
}

ensure_ubuntu_archive() {
  has_ubuntu_archive && return 0
  local codename
  codename="$(. "$os_release" && echo "${VERSION_CODENAME:-}")"
  if [[ -z "$codename" ]]; then
    echo "::error::no Ubuntu archive in apt sources and no VERSION_CODENAME in $os_release" >&2
    return 1
  fi
  warn "No Ubuntu archive in apt sources; writing $sources_dir/ubuntu.sources for $codename.
apt-cache policy:
$(apt-cache policy 2>&1)
$sources_dir:
$(ls -la "$sources_dir" 2>&1)"
  sudo tee "$sources_dir/ubuntu.sources" >/dev/null <<EOF
Types: deb
URIs: http://archive.ubuntu.com/ubuntu/
Suites: $codename $codename-updates $codename-security
Components: main universe
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg
EOF
  sudo apt-get -o Acquire::Retries=5 update
  has_ubuntu_archive
}

waits=(15 30)
attempts=$((${#waits[@]} + 1))
for ((attempt = 1; ; attempt++)); do
  # update runs without -qq: its Get/Err lines are the evidence of which
  # sources the VM actually has when an install fails.
  if sudo apt-get -o Acquire::Retries=5 update \
    && ensure_ubuntu_archive \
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

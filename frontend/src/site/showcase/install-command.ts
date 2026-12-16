// The hosted site and README.md must show the same Linux install command;
// scripts/release.test.ts and DesktopShowcase.test.ts enforce the parity.
export const LINUX_INSTALL_COMMAND = `(
  set -euo pipefail
  command -v minisign >/dev/null || { echo "install minisign first" >&2; exit 1; }
  tag=$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/tennoworth/tennoworth/releases/latest)
  tag=\${tag##*/}
  base="https://github.com/tennoworth/tennoworth/releases/download/$tag"
  curl -fLO "$base/TennoWorth-x86_64.AppImage"
  curl -fLO "$base/SHA256SUMS"
  curl -fLO "$base/SHA256SUMS.minisig"
  minisign -Vm SHA256SUMS -P RWSvRj+QXxibYKqhmmiFYFGeA4UjC8Cxy11bjNHob09jd5lkyokpDKT5 | grep -qxF "Trusted comment: tennoworth-checksums $tag"
  sha256sum --ignore-missing -c SHA256SUMS
  chmod +x TennoWorth-x86_64.AppImage
  ./TennoWorth-x86_64.AppImage
)`;

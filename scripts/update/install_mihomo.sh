#!/usr/bin/env bash
set -euo pipefail

archive_dir="$HOME/.cache/proxyrift/cores"
archive_path="$archive_dir/mihomo.gz"
download_dir="/tmp/mihomo-download"
mkdir -p "$HOME/.local/bin" "$archive_dir" "$download_dir"

if [[ ! "$MIHOMO_SHA256" =~ ^[0-9a-f]{64}$ ]]; then
  echo "MIHOMO_SHA256 is not a valid SHA-256 from the release metadata." >&2
  exit 1
fi

asset_url="https://github.com/${MIHOMO_REPOSITORY}/releases/download/v${MIHOMO_VERSION}/${MIHOMO_ASSET}"

if [[ -f "$archive_path" ]] && ! printf "%s  %s\n" "$MIHOMO_SHA256" "$archive_path" | sha256sum -c -; then
  echo "[WARN] Cached Mihomo release archive failed SHA-256 verification; downloading a fresh archive." >&2
  rm -f "$archive_path"
fi

if [[ ! -f "$archive_path" ]]; then
  bash scripts/update/curl_with_retry.sh "Mihomo" "$asset_url" "$archive_path"
fi

printf "%s  %s\n" "$MIHOMO_SHA256" "$archive_path" | sha256sum -c -
gzip -dc "$archive_path" > "$download_dir/mihomo"
install -m 0755 "$download_dir/mihomo" "$HOME/.local/bin/mihomo"
echo "$HOME/.local/bin" >> "$GITHUB_PATH"
mihomo_version="$("$HOME/.local/bin/mihomo" -v)"
printf "%s\n" "$mihomo_version"
grep -Fq "$MIHOMO_VERSION" <<< "$mihomo_version"

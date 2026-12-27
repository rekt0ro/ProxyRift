#!/usr/bin/env bash
set -euo pipefail

archive_dir="$HOME/.cache/proxyrift/cores"
archive_path="$archive_dir/sing-box.tar.gz"
download_dir="/tmp/singbox-download"
mkdir -p "$HOME/.local/bin" "$archive_dir" "$download_dir"

if [[ ! "$SINGBOX_SHA256" =~ ^[0-9a-f]{64}$ ]]; then
  echo "SINGBOX_SHA256 is not a valid SHA-256 from the release metadata." >&2
  exit 1
fi

asset_url="https://github.com/${SINGBOX_REPOSITORY}/releases/download/v${SINGBOX_VERSION}/${SINGBOX_ASSET}"

if [[ -f "$archive_path" ]] && ! printf "%s  %s\n" "$SINGBOX_SHA256" "$archive_path" | sha256sum -c -; then
  echo "[WARN] Cached sing-box release archive failed SHA-256 verification; downloading a fresh archive." >&2
  rm -f "$archive_path"
fi

if [[ ! -f "$archive_path" ]]; then
  bash scripts/update/curl_with_retry.sh "sing-box" "$asset_url" "$archive_path"
fi

printf "%s  %s\n" "$SINGBOX_SHA256" "$archive_path" | sha256sum -c -
rm -rf "$download_dir"
mkdir -p "$download_dir"
tar -xzf "$archive_path" -C "$download_dir"
install -m 0755 "$download_dir/sing-box-${SINGBOX_VERSION}-linux-amd64/sing-box" "$HOME/.local/bin/sing-box"
echo "$HOME/.local/bin" >> "$GITHUB_PATH"
singbox_version="$("$HOME/.local/bin/sing-box" version | head -n 1)"
printf "%s\n" "$singbox_version"
grep -Fq "$SINGBOX_VERSION" <<< "$singbox_version"

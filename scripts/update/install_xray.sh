#!/usr/bin/env bash
set -euo pipefail

archive_dir="$HOME/.cache/proxyrift/cores"
archive_path="$archive_dir/xray.zip"
download_dir="/tmp/xray-download"
mkdir -p "$HOME/.local/bin" "$archive_dir" "$download_dir"

if [[ ! "$XRAY_SHA256" =~ ^[0-9a-f]{64}$ ]]; then
  echo "XRAY_SHA256 is not a valid SHA-256 from the release metadata." >&2
  exit 1
fi

asset_url="https://github.com/${XRAY_REPOSITORY}/releases/download/v${XRAY_VERSION}/${XRAY_ASSET}"

if [[ -f "$archive_path" ]] && ! printf "%s  %s\n" "$XRAY_SHA256" "$archive_path" | sha256sum -c -; then
  echo "[WARN] Cached Xray release archive failed SHA-256 verification; downloading a fresh archive." >&2
  rm -f "$archive_path"
fi

if [[ ! -f "$archive_path" ]]; then
  bash scripts/update/curl_with_retry.sh "Xray" "$asset_url" "$archive_path"
fi

printf "%s  %s\n" "$XRAY_SHA256" "$archive_path" | sha256sum -c -
rm -rf "$download_dir/extracted"
mkdir -p "$download_dir/extracted"
unzip -q "$archive_path" -d "$download_dir/extracted"
install -m 0755 "$download_dir/extracted/xray" "$HOME/.local/bin/xray"
echo "$HOME/.local/bin" >> "$GITHUB_PATH"
xray_version_output="$("$HOME/.local/bin/xray" version)"
printf "%s\n" "$xray_version_output"
grep -Fq "$XRAY_VERSION" <<< "$xray_version_output"

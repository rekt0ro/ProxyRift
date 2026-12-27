#!/usr/bin/env bash
set -euo pipefail

mkdir -p "$HOME/.local/bin" /tmp/xray-download

cached_ok=false
if [ -x "$HOME/.local/bin/xray" ]; then
  if cached_version="$("$HOME/.local/bin/xray" version)"; then
    printf '%s\n' "$cached_version"
    if grep -Fq "$XRAY_VERSION" <<< "$cached_version"; then cached_ok=true; fi
  fi
fi

if [ "$cached_ok" != "true" ]; then
  if [ -e "$HOME/.local/bin/xray" ]; then
    echo "[WARN] Cached Xray binary does not match pinned version $XRAY_VERSION; downloading a verified binary." >&2
    rm -f "$HOME/.local/bin/xray"
  fi
  if [[ ! "$XRAY_SHA256" =~ ^[0-9a-f]{64}$ ]]; then
    echo "XRAY_SHA256 is not a valid SHA-256 from the release metadata." >&2
    exit 1
  fi

  asset_url="https://github.com/${XRAY_REPOSITORY}/releases/download/v${XRAY_VERSION}/${XRAY_ASSET}"
  bash scripts/update/curl_with_retry.sh "Xray" "$asset_url" /tmp/xray-download/xray.zip
  echo "${XRAY_SHA256}  /tmp/xray-download/xray.zip" | sha256sum -c -
  unzip -q /tmp/xray-download/xray.zip -d /tmp/xray-download/extracted
  install -m 0755 /tmp/xray-download/extracted/xray "$HOME/.local/bin/xray"
fi

echo "$HOME/.local/bin" >> "$GITHUB_PATH"
xray_version_output="$("$HOME/.local/bin/xray" version)"
printf '%s\n' "$xray_version_output"
grep -Fq "$XRAY_VERSION" <<< "$xray_version_output"

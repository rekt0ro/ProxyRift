#!/usr/bin/env bash
set -euo pipefail

mkdir -p "$HOME/.local/bin" /tmp/singbox-download

cached_ok=false
if [ -x "$HOME/.local/bin/sing-box" ]; then
  if cached_version="$("$HOME/.local/bin/sing-box" version | head -n 1)"; then
    printf '%s\n' "$cached_version"
    if grep -Fq "$SINGBOX_VERSION" <<< "$cached_version"; then cached_ok=true; fi
  fi
fi

if [ "$cached_ok" != "true" ]; then
  if [ -e "$HOME/.local/bin/sing-box" ]; then
    echo "[WARN] Cached sing-box binary does not match pinned version $SINGBOX_VERSION; downloading a verified binary." >&2
    rm -f "$HOME/.local/bin/sing-box"
  fi
  if [[ ! "$SINGBOX_SHA256" =~ ^[0-9a-f]{64}$ ]]; then
    echo "SINGBOX_SHA256 is not a valid SHA-256 from the release metadata." >&2
    exit 1
  fi

  asset_url="https://github.com/${SINGBOX_REPOSITORY}/releases/download/v${SINGBOX_VERSION}/${SINGBOX_ASSET}"
  bash scripts/update/curl_with_retry.sh "sing-box" "$asset_url" /tmp/singbox-download/sing-box.tar.gz
  echo "${SINGBOX_SHA256}  /tmp/singbox-download/sing-box.tar.gz" | sha256sum -c -
  tar -xzf /tmp/singbox-download/sing-box.tar.gz -C /tmp/singbox-download
  install -m 0755 "/tmp/singbox-download/sing-box-${SINGBOX_VERSION}-linux-amd64/sing-box" "$HOME/.local/bin/sing-box"
fi

echo "$HOME/.local/bin" >> "$GITHUB_PATH"
singbox_version="$("$HOME/.local/bin/sing-box" version | head -n 1)"
printf '%s\n' "$singbox_version"
grep -Fq "$SINGBOX_VERSION" <<< "$singbox_version"

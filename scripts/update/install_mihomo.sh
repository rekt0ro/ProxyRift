#!/usr/bin/env bash
set -euo pipefail

mkdir -p "$HOME/.local/bin" /tmp/mihomo-download

cached_ok=false
if [ -x "$HOME/.local/bin/mihomo" ]; then
  if cached_version="$("$HOME/.local/bin/mihomo" -v)"; then
    printf '%s\n' "$cached_version"
    if grep -Fq "$MIHOMO_VERSION" <<< "$cached_version"; then cached_ok=true; fi
  fi
fi

if [ "$cached_ok" != "true" ]; then
  if [ -e "$HOME/.local/bin/mihomo" ]; then
    echo "[WARN] Cached Mihomo binary does not match pinned version $MIHOMO_VERSION; downloading a verified binary." >&2
    rm -f "$HOME/.local/bin/mihomo"
  fi
  if [[ ! "$MIHOMO_SHA256" =~ ^[0-9a-f]{64}$ ]]; then
    echo "MIHOMO_SHA256 is not a valid SHA-256 from the release metadata." >&2
    exit 1
  fi

  asset_url="https://github.com/${MIHOMO_REPOSITORY}/releases/download/v${MIHOMO_VERSION}/${MIHOMO_ASSET}"
  bash scripts/update/curl_with_retry.sh "Mihomo" "$asset_url" /tmp/mihomo-download/mihomo.gz
  echo "${MIHOMO_SHA256}  /tmp/mihomo-download/mihomo.gz" | sha256sum -c -
  gzip -dc /tmp/mihomo-download/mihomo.gz > /tmp/mihomo-download/mihomo
  install -m 0755 /tmp/mihomo-download/mihomo "$HOME/.local/bin/mihomo"
fi

echo "$HOME/.local/bin" >> "$GITHUB_PATH"
mihomo_version="$("$HOME/.local/bin/mihomo" -v)"
printf '%s\n' "$mihomo_version"
grep -Fq "$MIHOMO_VERSION" <<< "$mihomo_version"

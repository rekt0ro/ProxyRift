#!/usr/bin/env bash
set -euo pipefail

check_endpoint() {
    local name="$1"
    local url="$2"
    local status=0

    echo "[INFO] [Network] Checking $name"

    if curl -fsS \
        --connect-timeout 5 \
        --max-time 20 \
        --retry 2 \
        --retry-delay 2 \
        --retry-connrefused \
        "$url" -o /dev/null; then
        echo "[INFO] [Network] $name reachable"
    else
        status=$?
        echo "::error::[Network] $name probe failed after retries (curl exit code $status)" >&2
        return "$status"
    fi
}

network_failed=0
check_endpoint "Cloudflare" "https://speed.cloudflare.com/__down?bytes=1" || network_failed=1
check_endpoint "IP discovery" "https://api.ipify.org?format=json" || network_failed=1

if (( network_failed != 0 )); then
    echo "::error::[Network] Runner connectivity check failed" >&2
    exit 1
fi

echo "[INFO] [Network] Runner connectivity OK"

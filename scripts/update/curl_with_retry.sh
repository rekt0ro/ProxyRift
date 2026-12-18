#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 3 ]]; then
    echo "Usage: curl_with_retry.sh <name> <url> <destination>" >&2
    exit 2
fi

name="$1"
url="$2"
destination="$3"
max_attempts="${PROXYRIFT_CURL_MAX_ATTEMPTS:-5}"
connect_timeout="${PROXYRIFT_CURL_CONNECT_TIMEOUT:-10}"
max_time="${PROXYRIFT_CURL_MAX_TIME:-180}"

for value in "$max_attempts" "$connect_timeout" "$max_time"; do
    if [[ ! "$value" =~ ^[1-9][0-9]*$ ]]; then
        echo "[ERROR] [$name] Retry and timeout settings must be positive integers" >&2
        exit 2
    fi
done

temporary=""
output="$destination"
if [[ "$destination" != "/dev/null" ]]; then
    destination_dir="$(dirname "$destination")"
    mkdir -p "$destination_dir"
    temporary="${destination}.part.$$"
    output="$temporary"
    trap 'rm -f "$temporary"' EXIT
fi

is_retryable() {
    local curl_status="$1"
    local http_status="$2"

    case "$http_status" in
        408|425|429|5[0-9][0-9])
            return 0
            ;;
    esac

    case "$curl_status" in
        5|6|7|16|18|28|35|52|55|56|92|97)
            return 0
            ;;
    esac

    return 1
}

for ((attempt = 1; attempt <= max_attempts; attempt++)); do
    if [[ -n "$temporary" ]]; then
        rm -f "$temporary"
    fi

    http_status=""
    curl_status=0
    if http_status="$(curl --fail --silent --show-error --location \
        --connect-timeout "$connect_timeout" \
        --max-time "$max_time" \
        --output "$output" \
        --write-out '%{http_code}' \
        "$url")"; then
        curl_status=0
    else
        curl_status=$?
    fi

    if (( curl_status == 0 )) && [[ "$http_status" =~ ^2[0-9][0-9]$ ]]; then
        if [[ -n "$temporary" ]]; then
            mv -f "$temporary" "$destination"
            temporary=""
            trap - EXIT
        fi
        echo "[INFO] [$name] Request succeeded on attempt $attempt/$max_attempts"
        exit 0
    fi

    if ! is_retryable "$curl_status" "$http_status"; then
        echo "[ERROR] [$name] Non-retryable request failure | HTTP ${http_status:-unknown} | curl exit $curl_status" >&2
        failure_status="$curl_status"
        if (( failure_status == 0 )); then failure_status=1; fi
        exit "$failure_status"
    fi

    if (( attempt == max_attempts )); then
        echo "[ERROR] [$name] Transient request failure persisted after $max_attempts attempts | HTTP ${http_status:-unknown} | curl exit $curl_status" >&2
        exit "$curl_status"
    fi

    delay=$((5 << (attempt - 1)))
    if (( delay > 40 )); then delay=40; fi
    echo "[WARN] [$name] Transient request failure on attempt $attempt/$max_attempts | HTTP ${http_status:-unknown} | curl exit $curl_status | retrying in ${delay}s" >&2
    sleep "$delay"
done

exit 1

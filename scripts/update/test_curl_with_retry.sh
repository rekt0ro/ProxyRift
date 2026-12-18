#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
fake_bin="$tmp/bin"
mkdir -p "$fake_bin"
cat > "$fake_bin/curl" <<'CURL'
#!/usr/bin/env bash
set -euo pipefail
url=""
output=""
previous=""
for arg in "$@"; do
    url="$arg"
    if [[ "$previous" == "--output" ]]; then output="$arg"; fi
    previous="$arg"
done
case "$url" in
    *dns-flaky*) key="dns-flaky"; failure_limit=2; failure_status=6; failure_http="000" ;;
    *http-flaky*) key="http-flaky"; failure_limit=1; failure_status=22; failure_http="503" ;;
    *not-found*) key="not-found"; failure_limit=99; failure_status=22; failure_http="404" ;;
    *speed.cloudflare.com*) key="cloudflare"; failure_limit=2; failure_status=6; failure_http="000" ;;
    *api.ipify.org*) key="ipify"; failure_limit=0; failure_status=0; failure_http="200" ;;
    *) echo "Unexpected test URL: $url" >&2; exit 2 ;;
esac
count_file="$CURL_STATE_DIR/$key"
count=0
if [[ -f "$count_file" ]]; then count="$(cat "$count_file")"; fi
count=$((count + 1))
printf '%s' "$count" > "$count_file"
if (( count <= failure_limit )); then
    printf '%s' "$failure_http"
    echo "simulated transient curl failure" >&2
    exit "$failure_status"
fi
if [[ -n "$output" && "$output" != "/dev/null" ]]; then printf 'download-payload\n' > "$output"; fi
printf '200'
CURL
cat > "$fake_bin/sleep" <<'SLEEP'
#!/usr/bin/env bash
exit 0
SLEEP
chmod +x "$fake_bin/curl" "$fake_bin/sleep"

mkdir -p "$tmp/direct-state"
if ! PATH="$fake_bin:$PATH" CURL_STATE_DIR="$tmp/direct-state" \
    bash "$repo_root/scripts/update/curl_with_retry.sh" \
    "DNS test" "https://example.test/dns-flaky" "$tmp/download.bin" > "$tmp/dns.log" 2>&1; then
    cat "$tmp/dns.log" >&2
    exit 1
fi
[[ "$(cat "$tmp/download.bin")" == "download-payload" ]]
[[ "$(cat "$tmp/direct-state/dns-flaky")" == "3" ]]
grep -Fq "retrying in 5s" "$tmp/dns.log"

if ! PATH="$fake_bin:$PATH" CURL_STATE_DIR="$tmp/direct-state" \
    bash "$repo_root/scripts/update/curl_with_retry.sh" \
    "HTTP test" "https://example.test/http-flaky" "$tmp/http.bin" > "$tmp/http.log" 2>&1; then
    cat "$tmp/http.log" >&2
    exit 1
fi
[[ "$(cat "$tmp/direct-state/http-flaky")" == "2" ]]
grep -Fq "HTTP 503" "$tmp/http.log"

if PATH="$fake_bin:$PATH" CURL_STATE_DIR="$tmp/direct-state" \
    bash "$repo_root/scripts/update/curl_with_retry.sh" \
    "404 test" "https://example.test/not-found" "$tmp/not-found.bin" > "$tmp/404.log" 2>&1; then
    cat "$tmp/404.log" >&2
    echo "[ERROR] HTTP 404 was incorrectly retried as a transient error." >&2
    exit 1
else
    status=$?
    [[ "$status" == "22" ]]
fi
[[ "$(cat "$tmp/direct-state/not-found")" == "1" ]]

mkdir -p "$tmp/network-state"
if ! (
    cd "$repo_root"
    PATH="$fake_bin:$PATH" CURL_STATE_DIR="$tmp/network-state" bash scripts/update/check_runner_network.sh
) > "$tmp/network.log" 2>&1; then
    cat "$tmp/network.log" >&2
    exit 1
fi
[[ "$(cat "$tmp/network-state/cloudflare")" == "3" ]]
[[ "$(cat "$tmp/network-state/ipify")" == "1" ]]
grep -Fq "[INFO] [Network] Runner connectivity OK" "$tmp/network.log"

echo "[OK] Runner network requests retry transient DNS and HTTP failures and stop on permanent HTTP errors."

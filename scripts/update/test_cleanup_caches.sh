#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/bin"
cat > "$tmp/bin/gh" <<'GH'
#!/usr/bin/env bash
echo "Unexpected GitHub cache operation with a missing current key: $*" >> "$CLEANUP_GH_LOG"
exit 99
GH
chmod +x "$tmp/bin/gh"

output="$(cd "$repo_root" && PATH="$tmp/bin:$PATH" CLEANUP_GH_LOG="$tmp/gh.log" GH_TOKEN="test-token" GH_REPO="rekt0ro/ProxyRift" RUNNER_OS_NAME="Linux" RUNNER_ARCH_NAME="X64" RUST_TOOLCHAIN_KEY="" REGISTRY_KEY="" BUILD_KEY="" XRAY_KEY="" SINGBOX_KEY="" MIHOMO_KEY="" bash scripts/update/cleanup_caches.sh 2>&1)"
skipped="$(awk '/\[WARN\] Skipping obsolete-cache cleanup/{count++} END{print count+0}' <<< "$output")"
if [[ "$skipped" -ne 11 ]]; then
  printf '%s\n' "$output" >&2
  echo "[ERROR] Expected all eleven cache prefixes to be skipped." >&2
  exit 1
fi
if [[ -e "$tmp/gh.log" ]]; then
  cat "$tmp/gh.log" >&2
  echo "[ERROR] Cache cleanup contacted GitHub despite missing current keys." >&2
  exit 1
fi

cat > "$tmp/bin/gh" <<'GH'
#!/usr/bin/env bash
set -euo pipefail
if [[ "$1" == "cache" && "$2" == "list" ]]; then
  prefix=""
  while (($#)); do
    if [[ "$1" == "--key" && $# -ge 2 ]]; then prefix="$2"; shift 2; else shift; fi
  done
  printf '%s\n' "$prefix" >> "$CLEANUP_GH_LOG"
  case "$prefix" in
    Linux-cargo-build-rust-)
      printf '101\tLinux-cargo-build-rust-1.101.0-legacy-old\n'
      ;;
    Linux-legacy-cargo-build-rust-)
      printf '111\tLinux-legacy-cargo-build-rust-1.101.0-legacy-old\n'
      ;;
    Linux-X64-cargo-build-rust-)
      printf '201\tLinux-X64-cargo-build-rust-1.101.0-arch-old\n'
      printf '202\tLinux-X64-cargo-build-rust-1.101.0-lock-current\n'
      ;;
    Linux-xray-)
      printf '301\tLinux-xray-1.2.3-legacy-old\n'
      ;;
    Linux-X64-xray-)
      printf '302\tLinux-X64-xray-1.2.3-new-old\n'
      printf '303\tLinux-X64-xray-asset-1.2.3-hash-current-verified\n'
      ;;
    Linux-sing-box-)
      printf '401\tLinux-sing-box-1.14.11-legacy-old\n'
      ;;
    Linux-X64-sing-box-)
      printf '402\tLinux-X64-sing-box-1.14.11-new-old\n'
      ;;
    Linux-mihomo-)
      printf '501\tLinux-mihomo-1.19.36-legacy-old\n'
      ;;
    Linux-X64-mihomo-)
      printf '502\tLinux-X64-mihomo-1.19.36-new-old\n'
      ;;
  esac
  exit 0
fi
if [[ "$1" == "api" && "$2" == "--method" && "$3" == "DELETE" ]]; then
  printf '%s\n' "$4" >> "$CLEANUP_DELETE_LOG"
  exit 0
fi
echo "Unexpected GitHub operation: $*" >&2
exit 99
GH
chmod +x "$tmp/bin/gh"

: > "$tmp/gh.log"
: > "$tmp/deletes.log"
output="$(cd "$repo_root" && PATH="$tmp/bin:$PATH" CLEANUP_GH_LOG="$tmp/gh.log" CLEANUP_DELETE_LOG="$tmp/deletes.log" GH_TOKEN="test-token" GH_REPO="rekt0ro/ProxyRift" RUNNER_OS_NAME="Linux" RUNNER_ARCH_NAME="X64" RUST_TOOLCHAIN_KEY="Linux-X64-rust-toolchain-1.101.0-minimal-clippy-rustfmt" REGISTRY_KEY="Linux-cargo-registry-current" BUILD_KEY="Linux-X64-cargo-build-rust-1.101.0-lock-current" XRAY_KEY="Linux-X64-xray-asset-1.2.3-hash-current-verified" SINGBOX_KEY="Linux-X64-sing-box-1.14.11-current-verified" MIHOMO_KEY="Linux-X64-mihomo-1.19.36-current-verified" bash scripts/update/cleanup_caches.sh 2>&1)"

for prefix in Linux-X64-rust-toolchain- Linux-cargo-registry- Linux-cargo-build-rust- Linux-legacy-cargo-build-rust- Linux-X64-cargo-build-rust- Linux-xray- Linux-X64-xray- Linux-sing-box- Linux-X64-sing-box- Linux-mihomo- Linux-X64-mihomo-; do
  grep -Fxq "$prefix" "$tmp/gh.log" || { cat "$tmp/gh.log" >&2; echo "[ERROR] Missing cache cleanup prefix $prefix." >&2; exit 1; }
done
for cache_id in 101 111 201 301 302 401 402 501 502; do
  grep -Fq "/actions/caches/$cache_id" "$tmp/deletes.log" || { cat "$tmp/deletes.log" >&2; echo "[ERROR] Obsolete cache $cache_id was not deleted." >&2; exit 1; }
done
for cache_id in 202 303; do
  if grep -Fq "/actions/caches/$cache_id" "$tmp/deletes.log"; then cat "$tmp/deletes.log" >&2; echo "[ERROR] Current cache $cache_id was deleted." >&2; exit 1; fi
done
echo "[OK] Cache cleanup removes obsolete legacy and architecture-aware keys while retaining current caches."

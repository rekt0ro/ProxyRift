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

if ! output="$(
  cd "$repo_root"
  PATH="$tmp/bin:$PATH" \
  CLEANUP_GH_LOG="$tmp/missing.log" \
  GH_TOKEN="test-token" GH_REPO="rekt0ro/ProxyRift" GITHUB_REF_NAME="main" \
  RUNNER_OS_NAME="Linux" RUNNER_ARCH_NAME="X64" \
  RUST_TOOLCHAIN_KEY="" REGISTRY_KEY="" BUILD_KEY="" XRAY_KEY="" SINGBOX_KEY="" MIHOMO_KEY="" \
  bash scripts/update/cleanup_caches.sh 2>&1
)"; then
  printf '%s\n' "$output" >&2
  echo "[ERROR] Cache cleanup should skip prefixes whose current keys are unavailable." >&2
  exit 1
fi

skipped="$(grep -Foc '[WARN] Skipping obsolete-cache cleanup' <<< "$output" || true)"
if [[ "$skipped" -ne 7 || -e "$tmp/missing.log" ]]; then
  printf '%s\n' "$output" >&2
  echo "[ERROR] Expected seven safe skips and no GitHub cache operation." >&2
  exit 1
fi

cat > "$tmp/bin/gh" <<'GH'
#!/usr/bin/env bash
set -euo pipefail
if [[ "$1" == "cache" && "$2" == "list" ]]; then
  prefix=""
  ref=""
  while (($#)); do
    case "$1" in
      --key) prefix="$2"; shift 2 ;;
      --ref) ref="$2"; shift 2 ;;
      *) shift ;;
    esac
  done
  printf '%s|%s\n' "$ref" "$prefix" >> "$CLEANUP_GH_LOG"
  case "$prefix" in
    Linux-cargo-build-rust-)
      printf '101\tLinux-cargo-build-rust-1.99.1-legacy-old\n'
      printf '102\tLinux-cargo-build-rust-1.99.1-legacy-previous\n'
      ;;
    Linux-X64-cargo-build-rust-)
      printf '201\tLinux-X64-cargo-build-rust-1.99.1-arch-old\n'
      printf '202\tLinux-X64-cargo-build-rust-1.99.1-lock-current\n'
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

run_cleanup() {
  local branch="$1"
  local log="$2"
  local deletes="$3"
  : > "$log"
  : > "$deletes"
  (
    cd "$repo_root"
    PATH="$tmp/bin:$PATH" \
    CLEANUP_GH_LOG="$log" CLEANUP_DELETE_LOG="$deletes" \
    GH_TOKEN="test-token" GH_REPO="rekt0ro/ProxyRift" GITHUB_REF_NAME="$branch" \
    RUNNER_OS_NAME="Linux" RUNNER_ARCH_NAME="X64" \
    RUST_TOOLCHAIN_KEY="Linux-X64-rust-toolchain-1.99.1" \
    REGISTRY_KEY="Linux-cargo-registry-current" \
    BUILD_KEY="Linux-X64-cargo-build-rust-1.99.1-lock-current" \
    XRAY_KEY="Linux-xray-current" SINGBOX_KEY="Linux-sing-box-current" MIHOMO_KEY="Linux-mihomo-current" \
    bash scripts/update/cleanup_caches.sh
  )
}

for branch in main test; do
  log="$tmp/$branch-gh.log"
  deletes="$tmp/$branch-deletes.log"
  run_cleanup "$branch" "$log" "$deletes" > "$tmp/$branch-output.log"
  count="$(grep -Fc "refs/heads/$branch|" "$log" || true)"
  if [[ "$count" -ne 7 ]] || grep -Fv "refs/heads/$branch|" "$log" >/dev/null; then
    cat "$log" >&2
    echo "[ERROR] Cache cleanup escaped refs/heads/$branch." >&2
    exit 1
  fi
  for cache_id in 101 102 201; do
    if ! grep -Fq "/actions/caches/$cache_id" "$deletes"; then
      cat "$deletes" >&2
      echo "[ERROR] Expected obsolete cache $cache_id to be deleted on $branch." >&2
      exit 1
    fi
  done
  if grep -Fq '/actions/caches/202' "$deletes"; then
    cat "$deletes" >&2
    echo "[ERROR] Cache cleanup deleted the current architecture-aware build cache on $branch." >&2
    exit 1
  fi
done

if (
  cd "$repo_root"
  PATH="$tmp/bin:$PATH" \
  CLEANUP_GH_LOG="$tmp/invalid.log" CLEANUP_DELETE_LOG="$tmp/invalid-deletes.log" \
  GH_TOKEN="test-token" GH_REPO="rekt0ro/ProxyRift" GITHUB_REF_NAME="feature/foo" \
  RUNNER_OS_NAME="Linux" RUNNER_ARCH_NAME="X64" \
  RUST_TOOLCHAIN_KEY="x" REGISTRY_KEY="x" BUILD_KEY="x" XRAY_KEY="x" SINGBOX_KEY="x" MIHOMO_KEY="x" \
  bash scripts/update/cleanup_caches.sh
) > "$tmp/invalid-output.log" 2>&1; then
  echo "[ERROR] Unsupported-branch cache cleanup unexpectedly succeeded." >&2
  exit 1
fi
if [[ -e "$tmp/invalid.log" ]]; then
  cat "$tmp/invalid.log" >&2
  echo "[ERROR] Unsupported-branch cleanup must not call GitHub." >&2
  exit 1
fi

echo "[OK] Cache cleanup scopes obsolete cache removal to the triggering main/test branch."

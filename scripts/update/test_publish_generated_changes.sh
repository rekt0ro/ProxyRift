#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
tmp="$(mktemp -d)"
cleanup() {
  status=$?
  if (( status != 0 )); then
    echo "[DEBUG] Publisher test failed; captured logs follow." >&2
    for log in "$tmp"/*.log; do
      [[ -f "$log" ]] || continue
      echo "--- ${log##*/} ---" >&2
      cat "$log" >&2
    done
  fi
  rm -rf "$tmp"
}
trap cleanup EXIT
remote="$tmp/remote.git"
seed="$tmp/seed"
work="$tmp/work"
verify="$tmp/verify"
output_files=(
  all.txt light.txt
  all-base64.txt light-base64.txt
  all-clash.yaml light-clash.yaml
  all-singbox.json light-singbox.json
)

core_output_files=(
  all.txt light.txt
  all-base64.txt light-base64.txt
  all-singbox.json light-singbox.json
)

git init --bare --initial-branch=main "$remote" >/dev/null
git clone "$remote" "$seed" >/dev/null 2>&1
git -C "$seed" config user.name "Test"
git -C "$seed" config user.email "test@example.com"
mkdir -p "$seed/scripts/update" "$seed/subscriptions"
cp "$repo_root/scripts/update/publish_generated_changes.py" "$seed/scripts/update/publish_generated_changes.py"
cp "$repo_root/scripts/update/publish_common.py" "$seed/scripts/update/publish_common.py"

for file in "${output_files[@]}"; do
  printf 'old-%s\n' "$file" > "$seed/subscriptions/$file"
done
printf 'old-source-state\n' > "$seed/subscriptions/source-registry.json"
git -C "$seed" add .
git -C "$seed" commit -m "Seed repository" >/dev/null
git -C "$seed" push origin main >/dev/null 2>&1

git -C "$seed" checkout -b test >/dev/null
printf 'test-only-code-marker\n' > "$seed/test-only-marker.txt"
git -C "$seed" add test-only-marker.txt
git -C "$seed" commit -m "Seed test-only code" >/dev/null
git -C "$seed" push -u origin test >/dev/null 2>&1
git -C "$seed" checkout main >/dev/null

git clone "$remote" "$work" >/dev/null 2>&1
git -C "$work" config user.name "Test"
git -C "$work" config user.email "test@example.com"
for file in "${output_files[@]}"; do
  printf 'new-%s\n' "$file" > "$work/subscriptions/$file"
done

printf 'new-source-state\n' > "$work/subscriptions/source-registry.json"
cat > "$work/subscriptions/.publication-manifest.json" <<'JSON'
{"files":["all.txt","light.txt","all-base64.txt","light-base64.txt","all-singbox.json","light-singbox.json","all-clash.yaml","light-clash.yaml"],"skipped_formats":{}}
JSON


real_git="$(command -v git)"
fetch_bin="$tmp/fetch-bin"
mkdir -p "$fetch_bin"
cat > "$fetch_bin/git" <<'GIT'
#!/usr/bin/env bash
if [[ "${1:-}" == "fetch" && "${2:-}" == "origin" && "${3:-}" == "main" && ! -e "${GIT_FETCH_FAIL_STATE:?}" ]]; then
  : > "$GIT_FETCH_FAIL_STATE"
  printf "fatal: unable to access 'https://github.com/test/repo.git/': Could not resolve host: github.com\n" >&2
  exit 128
fi
if [[ "${1:-}" == "push" && "${2:-}" == "origin" && "${3:-}" == "HEAD:main" && ! -e "${GIT_PUSH_FAIL_STATE:?}" ]]; then
  : > "$GIT_PUSH_FAIL_STATE"
  printf "fatal: unable to access 'https://github.com/test/repo.git/': Connection timed out after 300007 milliseconds\n" >&2
  exit 128
fi
if [[ "${1:-}" == "push" && "${GIT_PUSH_AUTH_FAIL:-0}" == "1" ]]; then
  printf "remote: Permission to test/repo.git denied to test\nfatal: unable to access 'https://github.com/test/repo.git/': The requested URL returned error: 403\n" >&2
  exit 128
fi
exec "$REAL_GIT" "$@"
GIT
chmod +x "$fetch_bin/git"

(
  cd "$work"
  GITHUB_REF_NAME="main" PATH="$fetch_bin:$PATH" REAL_GIT="$real_git" GIT_FETCH_FAIL_STATE="$tmp/fetch-failed" GIT_PUSH_FAIL_STATE="$tmp/push-failed" python3 scripts/update/publish_generated_changes.py
) > "$tmp/publish-first.log" 2>&1 || {
  cat "$tmp/publish-first.log" >&2
  printf '[ERROR] Generated subscription publishing failed.\n' >&2
  exit 1
}

git -C "$work" log -1 --format=%s | grep -Fxq "Update subscriptions and validation state"
printf 'state-only-update\n' > "$work/subscriptions/source-registry.json"
(
  cd "$work"
  GITHUB_REF_NAME="main" PATH="$fetch_bin:$PATH" REAL_GIT="$real_git" GIT_FETCH_FAIL_STATE="$tmp/fetch-failed" GIT_PUSH_FAIL_STATE="$tmp/push-failed" python3 scripts/update/publish_generated_changes.py
) > "$tmp/publish-state-only.log" 2>&1 || {
  cat "$tmp/publish-state-only.log" >&2
  printf '[ERROR] Source-state-only publishing failed.\n' >&2
  exit 1
}

for file in "${core_output_files[@]}"; do
  printf 'second-%s\n' "$file" > "$work/subscriptions/$file"
done
for file in all-clash.yaml light-clash.yaml; do
  printf 'invalid-%s\n' "$file" > "$work/subscriptions/$file"
done
cat > "$work/subscriptions/.publication-manifest.json" <<'JSON'
{"files":["all.txt","light.txt","all-base64.txt","light-base64.txt","all-singbox.json","light-singbox.json"],"skipped_formats":{"clash":["All: Mihomo rejected the generated configuration"]}}
JSON
(
  cd "$work"
  GITHUB_REF_NAME="main" PATH="$fetch_bin:$PATH" REAL_GIT="$real_git" GIT_FETCH_FAIL_STATE="$tmp/fetch-failed" GIT_PUSH_FAIL_STATE="$tmp/push-failed" python3 scripts/update/publish_generated_changes.py
) > "$tmp/publish-without-clash.log" 2>&1 || {
  cat "$tmp/publish-without-clash.log" >&2
  printf '[ERROR] Publishing non-Clash outputs failed when Clash validation was skipped.\n' >&2
  exit 1
}

git clone "$remote" "$verify" >/dev/null 2>&1
for file in "${core_output_files[@]}"; do
  grep -Fxq "second-$file" "$verify/subscriptions/$file"
done
for file in all-clash.yaml light-clash.yaml; do
  grep -Fxq "new-$file" "$verify/subscriptions/$file"
  if grep -Fq "invalid-$file" "$verify/subscriptions/$file"; then
    printf '[ERROR] Invalid Clash output replaced the last published version: %s\n' "$file" >&2
    exit 1
  fi
done
grep -Fxq "state-only-update" "$verify/subscriptions/source-registry.json"
grep -Fq "[WARN] [Publish] Fetch failed on attempt 1/5; retrying in 5s" "$tmp/publish-first.log"
grep -Fq "[WARN] [Publish] Transient Git/network failure | Retrying in 10s" "$tmp/publish-first.log"
grep -Fq "[INFO] [Publish] Attempt 3/5" "$tmp/publish-first.log"
grep -Fq "[INFO] [Publish] Subscription update published" "$tmp/publish-first.log"

printf 'auth-failure-state\n' > "$work/subscriptions/source-registry.json"
if (
  cd "$work"
  GITHUB_REF_NAME="main" PATH="$fetch_bin:$PATH" REAL_GIT="$real_git" GIT_FETCH_FAIL_STATE="$tmp/fetch-failed" GIT_PUSH_FAIL_STATE="$tmp/push-failed" GIT_PUSH_AUTH_FAIL=1 python3 scripts/update/publish_generated_changes.py
) > "$tmp/publish-auth-failure.log" 2>&1; then
  cat "$tmp/publish-auth-failure.log" >&2
  printf '[ERROR] Authentication failure was incorrectly treated as retryable.\\n' >&2
  exit 1
fi
grep -Fq "[ERROR] [Publish] Push failed for a non-race reason" "$tmp/publish-auth-failure.log"
if grep -Fq "[INFO] [Publish] Attempt 2/5" "$tmp/publish-auth-failure.log"; then
  printf '[ERROR] Authentication failure was retried.\\n' >&2
  exit 1
fi
grep -Fq "[WARN] [Publish] Skipping clash outputs; retaining last published versions" "$tmp/publish-without-clash.log"
git -C "$verify" log -1 --format=%s | grep -Fxq "Update subscriptions"

printf '[OK] Generated publishing preserves last-known-good Clash exports when validation is skipped.\n'

test_work="$tmp/test-work"
test_verify="$tmp/test-verify"
main_after_test="$tmp/main-after-test"
git clone --branch test "$remote" "$test_work" >/dev/null 2>&1
git -C "$test_work" config user.name "Test"
git -C "$test_work" config user.email "test@example.com"
for file in "${output_files[@]}"; do
  printf 'test-%s\n' "$file" > "$test_work/subscriptions/$file"
done
printf 'test-source-state\n' > "$test_work/subscriptions/source-registry.json"
cat > "$test_work/subscriptions/.publication-manifest.json" <<'JSON'
{"files":["all.txt","light.txt","all-base64.txt","light-base64.txt","all-singbox.json","light-singbox.json","all-clash.yaml","light-clash.yaml"],"skipped_formats":{}}
JSON
(
  cd "$test_work"
  GITHUB_REF_NAME=test python3 scripts/update/publish_generated_changes.py
) > "$tmp/publish-test-branch.log" 2>&1 || {
  cat "$tmp/publish-test-branch.log" >&2
  printf '[ERROR] Test-branch generated publishing failed.\n' >&2
  exit 1
}
git clone --branch test "$remote" "$test_verify" >/dev/null 2>&1
git clone --branch main "$remote" "$main_after_test" >/dev/null 2>&1
grep -Fxq "test-only-code-marker" "$test_verify/test-only-marker.txt"
if [[ -e "$main_after_test/test-only-marker.txt" ]]; then
  printf '[ERROR] Test-only code was copied into main.\n' >&2
  exit 1
fi
for file in "${output_files[@]}"; do
  grep -Fxq "test-$file" "$test_verify/subscriptions/$file"
done
grep -Fxq "test-source-state" "$test_verify/subscriptions/source-registry.json"
for file in "${core_output_files[@]}"; do
  grep -Fxq "second-$file" "$main_after_test/subscriptions/$file"
done
for file in all-clash.yaml light-clash.yaml; do
  grep -Fxq "new-$file" "$main_after_test/subscriptions/$file"
done
grep -Fxq "state-only-update" "$main_after_test/subscriptions/source-registry.json"
printf '[OK] Generated publishing is isolated to the triggering main/test branch.\n'

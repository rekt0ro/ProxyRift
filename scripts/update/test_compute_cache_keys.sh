#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

write_keys() {
  local source_hash="$1"
  local output="$2"
  GITHUB_OUTPUT="$output" \
    RUNNER_OS_NAME="Linux" \
    RUNNER_ARCH_NAME="X64" \
    LOCK_HASH="lock-hash" \
    SOURCE_HASH="$source_hash" \
    RUST_VERSION="1.99.0" \
    XRAY_VERSION="1.2.3" \
    XRAY_SHA256="xray-hash" \
    SINGBOX_VERSION="4.5.6" \
    SINGBOX_SHA256="singbox-hash" \
    MIHOMO_VERSION="1.19.32" \
    MIHOMO_SHA256="mihomo-hash" \
    bash "$repo_root/scripts/update/compute_cache_keys.sh"
}

write_keys "source-a" "$tmp/first"
write_keys "source-b" "$tmp/second"

first_build="$(sed -n 's/^build=//p' "$tmp/first")"
second_build="$(sed -n 's/^build=//p' "$tmp/second")"
first_registry="$(sed -n 's/^registry=//p' "$tmp/first")"
second_registry="$(sed -n 's/^registry=//p' "$tmp/second")"

[[ "$first_build" == "Linux-X64-cargo-build-rust-1.99.0-lock-hash-source-a" ]]
[[ "$second_build" == "Linux-X64-cargo-build-rust-1.99.0-lock-hash-source-b" ]]
[[ "$first_build" != "$second_build" ]]
[[ "$first_registry" == "$second_registry" ]]
action_file="$repo_root/.github/actions/prepare-update/action.yml"
workflow_file="$repo_root/.github/workflows/validate.yml"
grep -Fq 'Restore legacy x64 Rust build cache' "$action_file"
grep -Fq 'Restore legacy x64 Rust build cache' "$workflow_file"
grep -Fq '${{ inputs.runner_os }}-${{ inputs.runner_arch }}-cargo-build-rust-${{ steps.rust-toolchain.outputs.version }}-${{ inputs.lock_hash }}-' "$action_file"
grep -Fq '${{ runner.os }}-${{ runner.arch }}-cargo-build-rust-${{ steps.rust-version.outputs.version }}-' "$workflow_file"

mihomo_key="$(sed -n 's/^mihomo=//p' "$tmp/first")"
[[ "$mihomo_key" == "Linux-X64-mihomo-1.19.32-mihomo-hash-verified" ]]
xray_key="$(sed -n 's/^xray=//p' "$tmp/first")"
singbox_key="$(sed -n 's/^singbox=//p' "$tmp/first")"
[[ "$xray_key" == "Linux-X64-xray-1.2.3-xray-hash-verified" ]]
[[ "$singbox_key" == "Linux-X64-sing-box-4.5.6-singbox-hash-verified" ]]
grep -Fq 'steps.keys.outputs.rust-toolchain' "$repo_root/.github/actions/prepare-update/action.yml"
grep -Fq 'steps.keys.outputs.registry' "$repo_root/.github/actions/prepare-update/action.yml"
grep -Fq 'steps.keys.outputs.build' "$repo_root/.github/actions/prepare-update/action.yml"
grep -Fq 'steps.cache-keys.outputs.rust-toolchain' "$repo_root/.github/workflows/validate.yml"
grep -Fq 'steps.cache-keys.outputs.registry' "$repo_root/.github/workflows/validate.yml"
grep -Fq 'steps.cache-keys.outputs.build' "$repo_root/.github/workflows/validate.yml"
grep -Fq 'cache: false' "$repo_root/.github/workflows/validate.yml"
grep -Fq 'Restore Xray binary cache' "$repo_root/.github/workflows/validate.yml"
grep -Fq 'Restore sing-box binary cache' "$repo_root/.github/workflows/validate.yml"
grep -Fq 'Restore Mihomo binary cache' "$repo_root/.github/workflows/validate.yml"

printf '[OK] Rust and validation-core cache keys are computed correctly.\n'

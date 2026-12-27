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

xray_key="$(sed -n 's/^xray=//p' "$tmp/first")"
singbox_key="$(sed -n 's/^singbox=//p' "$tmp/first")"
mihomo_key="$(sed -n 's/^mihomo=//p' "$tmp/first")"
[[ "$xray_key" == "Linux-X64-xray-asset-1.2.3-xray-hash-verified" ]]
[[ "$singbox_key" == "Linux-X64-sing-box-asset-4.5.6-singbox-hash-verified" ]]
[[ "$mihomo_key" == "Linux-X64-mihomo-asset-1.19.32-mihomo-hash-verified" ]]

prepare_update="$repo_root/.github/actions/prepare-update/action.yml"
prepare_validation="$repo_root/.github/actions/prepare-validation/action.yml"
restore_update="$repo_root/.github/actions/restore-update-caches/action.yml"
save_update="$repo_root/.github/actions/save-update-caches/action.yml"
install_cores="$repo_root/.github/actions/install-validation-cores/action.yml"
save_validation="$repo_root/.github/actions/save-validation-caches/action.yml"
validate="$repo_root/.github/workflows/validate.yml"

grep -Fq 'Restore legacy x64 Rust build cache' "$restore_update"
grep -Fq 'Restore legacy x64 Rust build cache' "$prepare_validation"
grep -Fq '${{ inputs.runner_os }}-legacy-cargo-build-rust-${{ inputs.rust_version }}-${{ inputs.lock_hash }}-' "$restore_update"
grep -Fq '${{ inputs.runner_os }}-${{ inputs.runner_arch }}-cargo-build-rust-${{ inputs.rust_version }}-${{ inputs.lock_hash }}-' "$restore_update"
grep -Fq 'steps.keys.outputs.rust-toolchain' "$prepare_update"
grep -Fq 'steps.keys.outputs.registry' "$prepare_update"
grep -Fq 'steps.keys.outputs.build' "$prepare_update"
grep -Fq 'rust_toolchain_key: ${{ steps.keys.outputs.rust-toolchain }}' "$prepare_update"
grep -Fq 'rust_toolchain_cache_hit: ${{ steps.caches.outputs.rust_toolchain_cache_hit }}' "$prepare_update"
grep -Fq 'Save Rust toolchain cache' "$save_update"
grep -Fq 'cache: false' "$prepare_validation"
grep -Fq 'steps.keys.outputs.rust-toolchain' "$prepare_validation"
grep -Fq 'steps.keys.outputs.registry' "$prepare_validation"
grep -Fq 'steps.keys.outputs.build' "$prepare_validation"
grep -Fq 'Save Rust registry cache' "$save_update"
grep -Fq 'Save Rust build cache' "$save_update"

for archive_path in "~/.cache/proxyrift/cores/xray.zip" "~/.cache/proxyrift/cores/sing-box.tar.gz" "~/.cache/proxyrift/cores/mihomo.gz"; do
  grep -Fq "$archive_path" "$prepare_validation"
  grep -Fq "$archive_path" "$restore_update"
  grep -Fq "$archive_path" "$save_update"
  grep -Fq "$archive_path" "$install_cores"
done

grep -Fq 'Save Xray archive cache' "$install_cores"
grep -Fq 'Save sing-box archive cache' "$install_cores"
grep -Fq 'Save Mihomo archive cache' "$install_cores"
grep -Fq 'Save Rust registry cache' "$save_validation"
grep -Fq 'Save Rust build cache' "$save_validation"
grep -Fq 'uses: ./.github/actions/prepare-validation' "$validate"
grep -Fq 'uses: ./.github/actions/install-validation-cores' "$validate"
grep -Fq 'uses: ./.github/actions/save-validation-caches' "$validate"

check_core_installer() {
  local script="$1"
  local archive_name="$2"
  local installer="$repo_root/scripts/update/$script"
  local cached_check_line
  local download_line
  local final_check_line
  local checksum_count
  grep -Fq 'archive_dir="$HOME/.cache/proxyrift/cores"' "$installer"
  grep -Fq "archive_path=\"\$archive_dir/$archive_name\"" "$installer"
  grep -Fq 'curl_with_retry.sh' "$installer"
  checksum_count="$(grep -Fc 'sha256sum -c -' "$installer")"
  [[ "$checksum_count" == "2" ]]
  cached_check_line="$(grep -nF 'if [[ -f "$archive_path" ]]' "$installer" | cut -d: -f1)"
  download_line="$(grep -nF 'if [[ ! -f "$archive_path" ]]' "$installer" | cut -d: -f1)"
  final_check_line="$(grep -nF 'sha256sum -c -' "$installer" | tail -n 1 | cut -d: -f1)"
  (( cached_check_line < download_line && download_line < final_check_line ))
}

check_core_installer install_xray.sh xray.zip
check_core_installer install_singbox.sh sing-box.tar.gz
check_core_installer install_mihomo.sh mihomo.gz

if grep -Fq 'path: ~/.local/bin/' "$prepare_validation" "$restore_update" "$save_update" "$install_cores"; then
  echo "[ERROR] Executable caches bypass verified release-archive integrity." >&2
  exit 1
fi

printf '[OK] Rust caches and checksum-verified core archive caches are configured consistently.\n'

#!/usr/bin/env bash
set -euo pipefail

{
  echo "rust-toolchain=${RUNNER_OS_NAME}-$RUNNER_ARCH_NAME-rust-toolchain-${RUST_VERSION}-minimal-clippy-rustfmt"
  echo "registry=${RUNNER_OS_NAME}-cargo-registry-${LOCK_HASH}"
  echo "build=${RUNNER_OS_NAME}-${RUNNER_ARCH_NAME}-cargo-build-rust-${RUST_VERSION}-${LOCK_HASH}-${SOURCE_HASH}"
  echo "xray=${RUNNER_OS_NAME}-$RUNNER_ARCH_NAME-xray-asset-${XRAY_VERSION}-${XRAY_SHA256}-verified"
  echo "singbox=${RUNNER_OS_NAME}-$RUNNER_ARCH_NAME-sing-box-asset-${SINGBOX_VERSION}-${SINGBOX_SHA256}-verified"
  echo "mihomo=${RUNNER_OS_NAME}-$RUNNER_ARCH_NAME-mihomo-asset-${MIHOMO_VERSION}-${MIHOMO_SHA256}-verified"
} >> "$GITHUB_OUTPUT"

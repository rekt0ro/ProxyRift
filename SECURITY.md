# Security Policy

## Reporting a Vulnerability

Please report security vulnerabilities privately through [GitHub Private Vulnerability Reporting](https://github.com/rekt0ro/ProxyRift/security/advisories/new).

Include a description of the issue, its potential impact, the affected component, and steps to reproduce it. When relevant, include the affected commit SHA or GitHub Actions workflow run.

Please do not disclose exploitable vulnerabilities publicly before coordinating with the maintainer. Remove credentials, tokens, and other sensitive information from reports and logs.

## Scope

This policy covers security vulnerabilities in ProxyRift itself, including:

- Source discovery and the processing of externally sourced configuration data.
- Configuration parsing, validation, and subscription generation.
- The use and integrity of external validation tools and dependencies.
- GitHub Actions workflows, automated updates, repository permissions, and subscription publishing.
- Vulnerabilities that compromise the integrity of published subscription files or expose sensitive information.

## Validation Limitations

ProxyRift collects public proxy configurations and tests their compatibility, connectivity, and performance. The Light subscription uses stricter validation than All, but neither guarantees that a proxy server is trustworthy, private, or secure.

Third-party proxy failures, operator behavior, and server-side vulnerabilities are outside ProxyRift's direct control. However, vulnerabilities in ProxyRift that affect users or compromise the safety or integrity of its outputs remain in scope.

## LightGBM model-ingestion boundary

As of 2026-12-22, ProxyRift's native runtime installer resolves LightGBM's latest official release, which is v4.7.0. CVE-2026-92786 affects LightGBM through v4.7.0. The GitHub alert identifies the PyPI package, but the vulnerable parser is in the shared LightGBM C++ implementation and also exists in the native `lib_lightgbm.so` used by ProxyRift.

The affected behavior requires a crafted LightGBM text model to be loaded. The current ProxyRift code path does not load LightGBM model files: it constructs an in-memory `Dataset` from ProxyRift's own measured feature rows, creates an in-memory `Booster`, and predicts with `PredictType::Normal`. It does not request SHAP / feature-contribution predictions. `LightGbmScores::from_file` reads ProxyRift's own versioned JSON score metadata; it is not a LightGBM text-model loader.

This is a usage-boundary mitigation, not a patched dependency. The native LightGBM runtime remains affected by CVE-2026-92786 if untrusted text models are loaded. Do not add text-model file loading, model-string loading, or SHAP / contribution prediction to ProxyRift until an official fixed LightGBM release is available and verified. The current upstream remediation is tracked in [LightGBM PR #7366](https://github.com/lightgbm-org/LightGBM/pull/7366) and the [v4.8.0 release work](https://github.com/lightgbm-org/LightGBM/issues/7588). Keep the Dependabot alert open until the fixed native runtime is adopted and tested.

# Regional Probe Protocol v1

**Status:** Design baseline only — Phase 6 IN PROGRESS, NOT ACCEPTED.  
**Repository branch:** `test`  
**Scope:** Independent, voluntary network probes for coarse regional and ISP evidence.  
**Operational status:** The offline local verifier and regional store are implemented on `test`; no public intake endpoint, independent probe client, operator self-enrollment, task distributor, or regional probe campaign is deployed.

## 1. Purpose and boundaries

This protocol defines how ProxyRift may collect measurements from independently operated networks without treating a central GitHub Actions runner as evidence for unrelated countries, regions, ISPs, or fixed/mobile networks.

A measurement supports only the cohort that was actually measured. A probe in one country does not establish reachability from another country; a datacenter probe does not establish fixed or mobile ISP reachability; and an ASN-level result does not imply results for every subscriber of that ASN.

The protocol is limited to synthetic, bounded validation of publicly sourced proxy candidates against project-controlled test targets. It does not collect user browsing traffic, inspect personal traffic, operate a public proxy service, or authorize arbitrary network scanning.

The existing subscription contracts, production workflows, candidate eligibility rules, ranking, quotas, and publication behavior remain out of scope. Regional evidence must not change production selection before all roadmap phase gates pass.

## 2. Current implementation baseline

Observation V2 already supports optional coarse vantage metadata:

- `country_code`
- `region_code`
- `asn`
- `network_type` (`fixed`, `mobile`, `datacenter`, or `other`)
- `software_version`

The metadata is opt-in through `PROXYRIFT_OBSERVATION_VANTAGE_OPT_IN`. The current validator performs syntax checks on those fields. This is useful groundwork, but it does not identify an independent operator, prove the asserted network vantage, or authenticate a result produced outside the central runner.

The current ML report counts opted-in vantage records and distinct coarse values, but explicitly defers regional prediction. Vantage metadata is not currently used as a model feature.

The current implementation does **not** provide:

- independent operator enrollment or a study-scoped pseudonymous operator identity;
- a signed task manifest or an encrypted per-operator candidate package;
- per-operator result signatures and replay-resistant result intake;
- provenance for self-declared versus independently verified country, region, ASN, or network type;
- an explicit operator-side IPv4/IPv6 measurement field and cohort policy;
- an independently managed regional dataset with retention matching the proposed evidence window;
- an audited, versioned allowlist of project-controlled probe targets.

The existing vantage environment variables must not be used to relabel a central runner as an independent regional probe. Setting a country or ASN value is not proof of that location or network.

## 3. Trust model and cryptographic separation

### 3.1 Operator enrollment

Each operator generates a fresh, campaign-scoped signing key pair on the probe host. A key pair must not be reused across campaigns. The initial protocol uses Ed25519 signatures. The private key remains under the operator's control and is never uploaded to ProxyRift.

The operator submits the public key for manual enrollment. Enrollment records include the campaign scope, declared coarse network profile, approval state, creation date, expiry/review date, and revocation state. Public-key rotation requires a new enrollment record; a revoked key cannot submit future accepted results.

A collector derives a study-scoped operator pseudonym from the enrolled public-key fingerprint and campaign identifier using a project-held, study-specific HMAC key. The pseudonym is stable only within that campaign. Raw public keys, personal names, email addresses, device identifiers, and stable cross-campaign operator identifiers are excluded from model rows.

Operator signatures authenticate who submitted a result; they do not prove that the declared country, ASN, or network type is truthful. Vantage provenance is recorded separately.

### 3.2 Task manifests

Every task manifest is canonicalized, versioned, and signed by a project-controlled Ed25519 task-signing key. The verification public key is pinned in the released probe client. Task manifests are declarative data only.

A manifest contains, at minimum:

- protocol version, campaign ID, unique manifest ID, issue time, expiry, and a cryptographically random one-use nonce;
- the enrolled operator key ID for which the task was encrypted;
- candidate-bundle digest and opaque per-candidate IDs;
- allowed test-profile IDs and target IDs;
- maximum candidate count, attempts, concurrency, transferred bytes, and wall-clock duration;
- the expected client version and result schema version.

The initial pilot limits one manifest to at most 50 candidates, at most two concurrent candidate tests, one attempt per candidate per task, no more than 9 MiB of sustained-transfer payload per candidate, and a 30-minute wall-clock execution window. A campaign may impose lower limits. The client fails closed on missing, expired, malformed, unsigned, replayed, or over-limit manifests.

Manifests cannot contain shell commands, executable code, arbitrary URLs, arbitrary HTTP methods, arbitrary request bodies, or caller-selected destination ports. A manifest can reference only target IDs and test profiles compiled into the approved client release.

### 3.3 Candidate package protection

The candidate package is encrypted to the enrolled operator's encryption key and authenticated to the signed manifest. The package is generated only from public ProxyRift source material or an existing public subscription snapshot. It must not include private user-supplied endpoints, private credentials, user traffic, or unrelated files.

Opaque candidate IDs are assigned before distribution so accepted results can be joined without placing a raw proxy URI in telemetry. Candidate configuration is decrypted only for the active measurement. The client must not write plaintext configurations to logs, caches, shell history, crash reports, artifacts, or persistent telemetry. Temporary buffers and files, where unavoidable, must use restrictive permissions, short lifetimes, and best-effort secure deletion; memory-only handling is preferred.

The central Observation V2 HMAC key is never shared with an operator. Operator signing keys, task-signing keys, candidate-package encryption keys, and Observation V2 storage keys have separate purposes and rotation procedures.

## 4. Probe execution safety

### 4.1 Allowed traffic

The client may connect only to:

1. the candidate proxy endpoint from the encrypted candidate package, after validating that its resolved destination is a globally routable address; and
2. target IDs embedded in the approved client release and explicitly permitted by the signed manifest.

The target allowlist must be reviewed and versioned before the first pilot. Each target must be controlled by ProxyRift or an explicitly authorized test provider, support bounded synthetic requests, and expose an independent health signal.

The client rejects loopback, private, link-local, multicast, unspecified, reserved, carrier-grade NAT, IPv6 unique-local, and cloud metadata destinations for candidate proxy endpoints. It revalidates DNS resolutions at connection time and rejects unsafe address changes. It never performs port scanning or tries ports not present in the candidate configuration.

Only the validator's fixed synthetic request templates are permitted. Redirects are disabled. The client does not follow a proxy-provided URL, accept a target URL from a candidate, fetch arbitrary files, execute returned content, or forward operator traffic. A proxy failure, a target outage, a DNS failure, and a measurement error remain distinct outcomes.

### 4.2 Isolation and resource limits

The operator runs the client as an unprivileged user in a dedicated process/container boundary. A Linux pilot should use rootless Podman or an equivalent rootless sandbox with:

- read-only application filesystem and no host home-directory mounts;
- a bounded temporary filesystem for transient task material;
- no privileged mode, no host network namespace, no added Linux capabilities, and no raw-socket access;
- CPU, memory, process-count, open-file, runtime, and network-transfer limits;
- outbound firewall policy blocking private, loopback, link-local, metadata, and unrelated destinations;
- no inbound listener and no sharing of the operator's connection with third parties.

The probe must expose a local stop control and honor SIGINT/SIGTERM. Stopping a campaign terminates active tests, closes sockets, discards unsubmitted result buffers, and prevents new tasks from starting. Any safety-limit breach disables the current task and marks it incomplete; it must not be retried automatically without operator consent.

### 4.3 Operator consent

Enrollment is explicit and revocable. Before the first task, the operator receives a plain-language description of destinations, expected bandwidth, maximum duration, data fields, retention, support contact, and known risks. No task runs at startup or on a schedule unless the operator has explicitly enabled that campaign.

The operator can pause or withdraw at any time without penalty. No residential device, mobile device, or network is enrolled by inference. The operator is responsible for confirming that the network owner permits the bounded synthetic probes.

## 5. Vantage metadata and provenance

The result schema must distinguish declared attributes from verified attributes:

- Country: ISO 3166-1 alpha-2 code.
- Region: coarse ISO 3166-2 subdivision code where available; omit rather than invent a region.
- ASN: `AS<number>`, with provenance such as `operator_declared` or `independently_verified`.
- Network type: `fixed`, `mobile`, `datacenter`, or `other`, with its declaration/verification source.
- IP family: `ipv4` or `ipv6`, recorded per measurement rather than inferred from the operator's general profile.
- Probe software version and protocol version.

The default protocol does not collect public client IP addresses, GPS coordinates, street/neighborhood location, Wi-Fi SSIDs, device serials, MAC addresses, or browsing history. Do not query a third-party geolocation service by default. If a future verification method transiently processes an IP address, the design must document the provider, purpose, access, logging, and deletion behavior before use; the IP address must not enter Observation V2.

Self-declared metadata can support a clearly labeled exploratory report, but cannot alone justify a verified country/ISP support claim. Datacenter observations are reported separately and never counted as fixed/mobile consumer-network evidence.

## 6. Versioned regional result envelope and offline intake

The first executable intake tranche uses a separate regional schema. It does not extend, rewrite, or merge into the general Observation V2 schema. The signed envelope remains self-contained so an operator signature can be rechecked after storage.

The v1 trust-policy file contains only public material and explicit policy: approved project Ed25519 public keys, enrolled operator Ed25519 public keys, campaign-scoped pseudonymous operator IDs, key validity/revocation windows, and exact target/test-profile ID allowlists. Public-key IDs are SHA-256 fingerprints of the raw 32-byte Ed25519 key. Private keys never appear in the policy file.

The policy JSON uses `schema_version`, `approved_target_ids`, `approved_test_profile_ids`, `project_keys`, and `operators`. Each project-key entry contains `key_id`, unpadded URL-safe-base64 `public_key`, `valid_from`, `expires_at`, and optional `revoked_at`. Each operator entry contains a 64-character lowercase-hex campaign pseudonym in `operator_id`, `campaign_id`, `key_id`, `public_key`, the validity window, and optional revocation time. The operator key ID is the SHA-256 fingerprint of its raw 32-byte key. The policy file is local administrator-controlled trust configuration; it is not itself a remotely signed document. The offline v1 verifier consumes the preassigned campaign pseudonym from this policy; operator enrollment and pseudonym generation remain a manual administrator process. A fresh operator key pair is required for every campaign.

A signed task envelope contains a canonical JSON task payload, project key ID, and detached Ed25519 signature. V1 canonical payloads are compact UTF-8 JSON serialized from the fixed schema field order; the verifier deserializes and reserializes the typed structure and requires byte-for-byte equality. Task and result signatures use distinct domain prefixes. Project-signing and operator-signing public keys must be different. The task payload binds the campaign, unique manifest ID, one-use 256-bit nonce, issue/expiry times, expected operator key, candidate-bundle digest, client version, and an explicit assignment for each opaque candidate ID. Each assignment binds one target ID, test-profile ID, and stage. Limits are enforced at verification: no more than 50 candidates, two concurrent checks, one attempt per candidate, 9 MiB per candidate, and 30 minutes per task. The payload cannot express arbitrary URLs, ports, methods, bodies, or executable instructions.

A signed result envelope carries the signed task, operator key ID, canonical JSON result payload, and detached Ed25519 operator signature. The payload binds the campaign, manifest, nonce, task-payload digest, campaign-scoped operator pseudonym, operator key ID, client version, creation time, and exactly one typed measurement per assigned candidate. Each measurement has opaque candidate and record IDs, a unique attempt ID, the task-bound target/profile/stage, typed outcome and target-health values, a required per-measurement IPv4/IPv6 family, coarse vantage metadata with per-field provenance, and only the measurements actually observed.

The verifier rejects non-canonical JSON, unknown fields, unsupported schema versions, untrusted or expired signing keys, revoked operator keys, invalid signatures, expired or over-limit tasks, nonce or ID collisions, candidate/target/profile mismatches, timestamps outside the task window, invalid IP-family values, inconsistent outcome/target-health pairs, malformed provenance, non-finite or negative metrics, and resource-limit violations. A valid signature authenticates the submitter and payload; it does not independently prove a declared vantage. Country, region, and ASN values receive format checks only; v1 does not perform ISO subdivision membership checks, ASN ownership lookups, or independent vantage attestation. Only public-key fingerprints and campaign-scoped operator pseudonyms are used for operator linkage. Raw public IP addresses, GPS, exact addresses, proxy URIs, credentials, and client device identifiers are not part of this schema.

The offline intake executable is deliberately not a network service. It accepts a local trust-policy JSON file, one signed bundle JSON file, and a regional JSONL store path. It verifies the bundle before accepting it. It does not fetch tasks, execute probes, open listeners, distribute candidate packages, or communicate with operators. Invalid input is rejected without modifying the accepted regional store; persistent quarantine for untrusted remote submissions belongs to a separately reviewed future service.

The regional store is separate from Observation V2 and uses a dedicated local HMAC key supplied through `PROXYRIFT_REGIONAL_STORE_HMAC_KEY`. This key is independent from the Observation V2 HMAC key, project task-signing keys, and operator signing keys. Each stored row retains the original signed task and operator envelope and has a store-authenticated receipt timestamp. Store reads during append re-verify the store HMAC, task signature, operator signature, and receipt-time key validity. The store rejects duplicate campaign/manifest/nonce tuples and duplicate record IDs. It uses an atomic replacement under a file lock.

## 7. Cohort definitions and evidence thresholds

A cohort is defined before data collection by the dimensions actually measured: country, region when present, ASN when verified, network type, IP family, target set/version, protocol/transport, and validation stage. Missing dimensions are not wildcards. Different countries, regions, ASNs, fixed/mobile profiles, IPv4/IPv6, and datacenter probes are not silently pooled.

The following are provisional, pre-registered pilot minimums for a **descriptive measured cohort**:

- at least five distinct enrolled operator pseudonyms;
- at least three distinct ASNs when making an ASN-scoped claim;
- at least 300 distinct candidate IDs with valid direct-probe attempts;
- at least 50 eligible `pass` and 50 eligible `fail` outcomes, with healthy targets and no unresolved measurement error;
- observations on at least seven distinct UTC dates spanning at least 14 calendar days;
- no single operator contributes more than 30% of accepted attempts.

A cohort that misses any minimum is labeled `insufficient_evidence`. Counts are reported with denominators and dates. Candidate attempts are not treated as independent operators; repeated observations of one candidate do not increase the unique-candidate count. Target-unavailable and unknown outcomes are reported separately and never included in the pass/fail denominator.

These minima permit descriptive reporting only. A regional predictive model requires, at minimum, 12 independent operators, four ASNs, 30 calendar days, 1,000 distinct candidate IDs, and at least 100 healthy-target passes and 100 healthy-target failures. The model's held-out partition must contain at least three operators and two ASNs not present in training or calibration. Candidate, endpoint, operator, and ASN grouping must prevent leakage. Existing Phase 4 readiness, calibration, baseline-improvement, and subgroup requirements still apply; these Phase 6 minima do not waive or weaken them.

The thresholds are fixed before pilot results are inspected. Changing them requires a documented protocol revision and a new evaluation window; thresholds must never be lowered retrospectively to make a cohort appear sufficient.

## 8. Retention and deletion

The task package expires no later than 24 hours after issue. Operators delete decrypted candidate material immediately after completion or cancellation; persistent caching is prohibited. Incomplete or withdrawn tasks are not treated as failures.

The regional result store keeps accepted receipts for 30 days, separately from the general Observation V2 seven-day store and artifact policy. The v1 offline store has independent limits of 10,000 signed bundles and 256 MiB. It removes only records older than the 30-day receipt-age window. When either volume cap is reached, the new bundle is rejected and an explicit warning is emitted; a recent accepted record is never silently evicted to make room. Store rows are HMAC-authenticated with the dedicated regional-store key and retain the original project and operator signatures. Store files are written atomically with restrictive owner-only permissions.

The offline implementation has no remote backup or restore automation. Before a pilot, configure encrypted, access-controlled backups with integrity verification and a tested restore/deletion procedure. Key rotation must preserve the ability to verify retained rows or be accompanied by a controlled re-sealing/migration procedure. The local store key must be backed up separately from the Observation V2 HMAC key; neither key may be given to operators.

The retained regional dataset contains only pseudonymous operator IDs, coarse vantage/provenance, opaque candidate IDs, target/profile IDs, typed outcomes, and bounded measurements. Access is restricted to project maintainers who need it for validation. A documented deletion request removes the operator's future and retained campaign records where legally and technically possible while preserving an audit marker that does not identify the operator. Invalid incoming bundles are not written to the accepted store; remote quarantine and operator notification are future-service requirements.

## 9. Onboarding, abuse handling, and incident response

Before enrollment, publish operator instructions covering setup, resource usage, outbound destinations, consent, stop/withdrawal, data fields, retention, and contact procedures. Review candidate and target allowlists before every campaign release.

On suspected abuse, unexpected egress, excessive resource use, invalid signatures, leaked task material, or operator-key compromise:

1. stop task distribution and disable the affected campaign;
2. revoke the affected operator key and reject its outstanding manifests;
3. preserve only the minimum signed security evidence needed for investigation;
4. assess whether candidate material, credentials, or operator data were exposed;
5. notify affected operators through the registered channel;
6. fix the root cause and complete a security review before a new campaign.

No operator is treated as trusted solely because it enrolled. Rate limits, contribution caps, target health checks, signed manifests, per-operator signatures, and independent holdouts are mandatory.

## 10. Phase 6 implementation sequence and gates

1. **Protocol baseline (this document):** define trust boundaries, consent, cryptographic separation, traffic allowlists, resource limits, metadata provenance, evidence thresholds, retention, and incident response.
2. **Versioned envelope and offline intake — implemented on test, not accepted:** keep regional results separate from Observation V2; verify project-signed task manifests and operator-signed canonical result payloads; enforce enrolled-key validity/revocation, expiry, one-use nonce, candidate and target/profile binding, typed measurements, metadata provenance, and replay-resistant IDs; append only verified bundles to a separately HMAC-authenticated 30-day store. No HTTP endpoint, remote task distribution, client execution, or quarantine service is included.
3. **Target and sandbox audit — not started:** enumerate approved controlled targets, verify their health and request limits, implement client-side destination checks, and test that private/metadata destinations and arbitrary URLs are rejected.
4. **Operator client — not started:** ship a versioned, opt-in client with signed task verification, per-operator decryption/signing keys, strict resource caps, local stop control, and no automatic execution.
5. **Controlled pilot — not started:** enroll a small number of independent operators, use a small candidate cohort, inspect signed results and egress behavior, and verify opt-out/deletion.
6. **Evidence accumulation — not started:** only after the controlled pilot passes, run the pre-registered multi-operator cohort window and publish descriptive coverage with explicit denominators.
7. **Regional model — not started:** only after sufficient independent evidence exists, evaluate regional predictions with operator/ASN/candidate-disjoint holdouts and the existing Phase 4 standards.

The offline verifier/store is an implementation milestone, not proof of regional reachability. Phase 6 remains **IN PROGRESS / NOT ACCEPTED** until independent operators have produced verifiable, safe, repeatable measurements and the required coverage, privacy, resource, retention, backup, and evidence gates pass.

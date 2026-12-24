# Regional Probe Protocol v1

**Status:** Design baseline only — Phase 6 IN PROGRESS, NOT ACCEPTED.  
**Repository branch:** `test`  
**Scope:** Independent, voluntary network probes for coarse regional and ISP evidence.  
**Operational status:** No independent probe client, operator enrollment service, task distributor, result intake endpoint, or regional probe campaign is currently deployed.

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

Each operator generates a unique signing key pair on the probe host. The initial protocol uses Ed25519 signatures. The private key remains under the operator's control and is never uploaded to ProxyRift.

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

## 6. Result format and intake requirements

Each result bundle is canonical JSON with a detached Ed25519 operator signature. It includes:

- protocol, campaign, manifest, client, and result-schema versions;
- manifest nonce, candidate-bundle digest, and operator key ID;
- observation timestamp, coarse vantage attributes, provenance, and per-measurement IP family;
- opaque candidate ID, stage, attempt ID, target ID, target-health state, and typed outcome;
- measured latency/throughput/jitter/bytes/duration only where actually observed;
- operator signature and a digest over the exact canonical payload.

Accepted outcomes preserve Observation V2 semantics: `pass`, `fail`, `not_tested`, `unknown`, and `target_unavailable`. Only direct, valid measurements from an enrolled operator may be considered regional direct-probe evidence. Synthetic fixtures, reused prechecks, derived selections, missing samples, and target-unavailable observations do not become proxy failures.

The future intake service must verify the task signature, operator signature, enrollment/revocation state, manifest expiry, one-use nonce, candidate membership, target/profile allowlists, schema, size limits, timestamps, duplicate IDs, and replay status before ingestion. Invalid bundles are quarantined and are not merged into the signed Observation V2 corpus.

The service must not log request bodies, candidate configurations, public client IP addresses, or signatures containing personal metadata. Because the transport layer may transiently observe a source IP, the intake hosting/logging configuration and provider retention terms must be reviewed before opening the endpoint. No GitHub token, repository write permission, central HMAC key, or broad API credential is given to an operator.

After verification, the collector maps the study-scoped operator pseudonym and coarse provenance into a versioned Observation V2 extension. The schema must be versioned before ingestion; the current schema must not be silently mutated. Per-operator signatures remain attached to the accepted evidence or to an immutable signed intake envelope so authenticity can be rechecked.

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

The proposed 14-day descriptive window cannot be supported by the current seven-day artifact retention and seven-day record-age policy alone. Before the pilot, implement a separately bounded regional evidence store with at least 30-day retention, explicit byte/record caps, append-time eviction warnings, signed backups, and deletion procedures. Capacity must be measured from pilot volume rather than assumed. Do not silently extend the existing general Observation V2 retention or weaken its caps to accommodate regional data.

The retained regional dataset contains only pseudonymous operator IDs, coarse vantage/provenance, opaque candidate IDs, target IDs, typed outcomes, and bounded measurements. Access is restricted to project maintainers who need it for validation. A documented deletion request removes the operator's future and retained campaign records where legally and technically possible while preserving an audit marker that does not identify the operator.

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
2. **Schema and intake:** introduce a versioned Observation V2 extension for study-scoped operator identity, provenance, and IP family; implement signature/manifest verification, replay prevention, deduplication, and quarantine tests.
3. **Target and sandbox audit:** enumerate approved controlled targets, verify their health and request limits, implement client-side destination checks, and test that private/metadata destinations and arbitrary URLs are rejected.
4. **Operator client:** ship a versioned, opt-in client with signed task verification, per-operator decryption/signing keys, strict resource caps, local stop control, and no automatic execution.
5. **Controlled pilot:** enroll a small number of independent operators, use a small candidate cohort, inspect signed results and egress behavior, and verify opt-out/deletion.
6. **Evidence accumulation:** only after the controlled pilot passes, run the pre-registered multi-operator cohort window and publish descriptive coverage with explicit denominators.
7. **Regional model:** only after sufficient independent evidence exists, evaluate regional predictions with operator/ASN/candidate-disjoint holdouts and the existing Phase 4 standards.

**Phase 6 is not accepted** until independent operators have produced verifiable, safe, repeatable measurements and the required coverage, privacy, resource, and evidence gates pass. This design document alone is not evidence of regional reachability.

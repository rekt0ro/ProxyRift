# ProxyRift - Master Roadmap and Chat Handoff

Last roadmap revision: 2026-12-28
Repository: `rekt0ro/ProxyRift`

This document is the project-level execution plan and canonical continuity record. The authoritative copy is `docs/ProxyRift_Roadmap_and_Handoff.md` on branch `test` only. **All handoff, roadmap, run-ledger, phase-tracking, and continuity documents belong exclusively on `test`**; keep the entire `docs/` directory there. Never create, copy, commit, cherry-pick, or merge any of these documents to `main`, `phase4-ml-monitoring`, or any other branch. Implementation and monitoring branches may contain the code and tests they own, but must not contain handoff or tracking Markdown files. Record their run IDs, artifacts, results, blockers, and decisions in this canonical handoff on `test`. Every future promotion must explicitly exclude `docs/` and all handoff material. At the start of every new chat or work session, fetch and read this exact file from origin/test before doing project work, then re-verify the live repository. Historical repository facts in this document are audit snapshots, not claims about the current live state.

**Roadmap-maintenance checkpoint (2026-12-24):** The roadmap review and handoff-maintenance work for this checkpoint is complete. This records completion of the current planning/update task only; it does not mean the ProxyRift project, any phase, or any acceptance gate is complete. Section 14.4 remains the authoritative phase-status record.

## 1. North star

Make ProxyRift as effective, accurate, reliable, broad in coverage, and technically mature as can realistically be achieved, while retaining the existing subscription outputs.

The target is not to maximize raw config count or produce impressive-looking AI scores. The target is to deliver the best practically usable candidates through the existing subscriptions, backed by measured evidence. Improve the engine behind the outputs: discovery, source intelligence, validation, machine learning, selection, runner-environment attribution, security, and operational reliability.

Quality and coverage must be optimized together. A strict quality filter must not collapse protocol, source, endpoint, or network diversity. Discovery must continue exploring; validation must establish eligibility; models may improve ranking only when they demonstrate measurable value.

## 2. Fixed product constraints

These constraints apply to every phase unless the user explicitly changes them:

1. Do not add any new subscription. Do not add new public feeds or new subscription endpoints as part of this roadmap.
2. Keep the existing subscriptions and their names, paths, formats, schedules, and consumer contracts compatible. Internal implementation may change, but output behavior must not break unexpectedly.
3. Optimize the quality of the existing subscription outputs rather than increasing the number of subscriptions.
4. Keep the deterministic pure-Rust historical speed prior as a separate ranking component while building evidence-based outcome predictors. Do not describe the history prior as a trained ML model.
5. Hard validation remains the eligibility gate. AI scores must never turn a failed or untested candidate into a validated one.
6. Keep `pass`, `fail`, `not_tested`, `unknown`, and `target_unavailable` distinct. Missing evidence is not a failure and is not a neutral pass rate.
7. Do not store raw proxy URIs, usernames, passwords, tokens, full credentials, or user traffic in telemetry or training data. Use privacy-conscious identifiers and synthetic tests.
8. Connectivity, speed, stability, privacy, anonymity, and trustworthiness are different properties. Do not infer the latter three from a successful connection test.
9. Do not claim that a proxy works from a country or ISP without measurements from that region or ISP profile.
10. Keep every implementation, engine, model, validation-policy, selection-policy, and workflow change on `test` through the individually verified completion of **every phase: Phase 0, Phase 1, Phase 2, Phase 3, Phase 4, Phase 5, Phase 6, Phase 7, and Phase 8**. Do not promote or deploy any of this work to `main`, and do not run the production Update Configs workflow against code from `test`, until all nine phase gates have independently passed and the final Phase 8 report has been recorded. Existing scheduled refreshes on `main` may continue using the already-deployed `main` implementation; their subscription/state-only commits are routine production snapshots, not promotion of `test` code. After all phase gates pass, promote only reviewed implementation changes through the protected-main process, preserve production-generated `subscriptions/*` state, exclude this handoff file, verify CI on the exact promoted SHA, and only then run/allow production Update Configs on `main` with that code. Never bypass branch protection. No PR, merge, or auto-merge is to be created before the full gate; use the approved protected-main release path after the gate.
11. Keep cron-job.org as the permanent external scheduler/dispatcher for the existing production Update Configs cadence. It must continue to invoke the GitHub Actions workflow through workflow_dispatch; do not migrate that cadence to GitHub Actions schedule or move application execution into cron-job.org. All ProxyRift runtime, builds, proxy collection, validation, data processing, ML training/inference, and CI workloads must execute exclusively on GitHub-hosted Actions runners. Persist durable state and evidence only through GitHub-native repository, Actions artifact, cache, and API capabilities. Do not introduce VPS, self-hosted runners, local execution, external compute/GPU, external databases or object storage, externally hosted intake services, or remote probe operators. Public source and validation-target network requests required by ProxyRift remain allowed; they do not authorize external compute or storage. Cancel any capability that cannot be delivered correctly within these boundaries.

## 3. Global engineering principles

- Evidence before claims: every quality or regional claim must have a defined metric, sample size, observation window, and measurement vantage.
- Quality before volume, without sacrificing exploration: keep discovery broad and selection diverse.
- Separate source quality from proxy quality: source fetch reliability and downstream config connectivity are different signals.
- Separate proxy failure from test-target failure: target outages, throttling, DNS issues, and measurement errors must be represented explicitly.
- Keep an honest baseline: every optimization is compared with the current production behavior.
- Product-first execution across every phase: the only end goal is to make ProxyRift itself as effective, accurate, reliable, broad in useful coverage, and technically mature as realistically possible. Every task must have a direct, explainable path to improving the engine, measured outcomes, product safety, or maintainability required for those improvements. Workflow count, automation, reports, dashboards, and benchmark infrastructure are not goals or deliverables by themselves.
- Workflow and automation discipline across the whole roadmap: do not create a new GitHub Actions workflow for convenience, duplicated checks, one-off experiments, synthetic benchmarking, reporting, or orchestration. Prefer implementation in the existing Rust/Python/Ruby code paths, focused tests, reproducible commands executed on GitHub-hosted runners, and the repository's existing CI and operational workflows. Change an existing workflow only when a necessary ProxyRift capability genuinely must run in that existing lifecycle and cannot be delivered safely in code alone; keep the change minimal and preserve its established production boundaries. A workflow change must serve a real product requirement, not become a substitute for one.
- Avoid leakage: model features must only contain information available at prediction time.
- Prefer reversible changes: feature flags, shadow mode, canaries, and rollback paths for changes to scoring or selection.
- Separate routine scheduled subscription refreshes from releases of engine, model, or selection-policy changes. A routine refresh does not need to outperform the previous hourly snapshot; it must meet that subscription's safety, integrity, compatibility, and minimum-viability gates.
- Enforce a production deployment freeze for roadmap changes: every Phase 0–8 gate must be passed individually before any roadmap implementation/workflow change is promoted to `main` or used by production Update Configs. The existing hourly workflow may continue on the already-deployed `main` code during development; this is not a deployment of `test`. After all nine phase gates and the final Phase 8 report pass, promote only reviewed implementation changes, preserve main's generated subscription snapshots, omit the test-only handoff, verify exact-SHA functional CI, and then execute/allow the production update. Never bypass branch protection or reconcile divergent branches blindly.
- Evaluate and publish each existing subscription independently. A failed gate for one subscription must not block unrelated subscriptions from refreshing.
- Preserve the last-known-good version only for the specific subscription whose new output fails its required gates.
- Do not silently change existing subscription contracts.
- Keep resource use bounded: GitHub API quota, runner time, memory, network traffic, registry size, and test concurrency all need explicit measurement.

## 4. Phase map and dependencies

| Phase | Name | Main dependency | Primary result |
|---|---|---|---|
| 0 | Repository Baseline and Product Contract | None | Verified live baseline, frozen output contracts, measurable goals |
| 1 | Observation Data Architecture V2 | Phase 0 | Complete, privacy-conscious record of positive and negative observations |
| 2 | Validation Engine V2 | Phase 1 | More trustworthy multi-stage, multi-target measurements |
| 3 | Source Discovery and Registry Intelligence V2 | Phases 0-1; benefits from Phase 2 | Broader, more efficient discovery and evidence-based source management |
| 4 | ML Intelligence V2 | Phases 1-2 | Calibrated predictions for usability, stability, latency, and throughput |
| 5 | Adaptive Testing and Selection Intelligence | Phases 2-4 | Better use of test budget while retaining exploration and diversity |
| 6 | GitHub-hosted Runner Placement Attribution | Phases 1-2 | Source-provenanced cloud/region metadata for the actual GitHub-hosted runner; no consumer-region or ISP claims |
| 7 | Existing Subscription Optimization | Phases 2-6 as available | Better candidates in the same existing subscriptions |
| 8 | Production Hardening and Continuous Benchmarking | All earlier phases | Safe, monitored, repeatable operation and regression prevention |

Some preparation can happen in parallel where dependencies allow. A dependent feature must not be activated before its data and acceptance requirements are met. The phase order is the recommended delivery order, not a requirement to deploy incomplete capabilities early.

---

## 5. Detailed phase plans

### Phase 0 - Repository Baseline and Product Contract

**Goal:** Establish exactly what the current system does, what it publishes, how well it performs, and which behaviors must remain compatible.

**Tasks:**

1. Inspect the live repository before editing: current branch, HEAD, recent commits, working-tree status, diffs, tags/releases if relevant, branch protection, and current CI/Actions state.
2. Verify whether `test` exists. If it does not, create it from the latest verified `main` only after confirming the current `main` SHA. Never work directly on `main`.
3. Read the current workflows and entry points for discovery, collection, validation, Light subscription building, training, and publication.
4. Enumerate every existing subscription: exact filename/path, format, URL or publication location, generation workflow, update cadence, minimum viable output, fallback behavior, and downstream consumers where known.
5. Create compatibility/golden tests for the existing subscription outputs. Record representative valid and invalid examples and validate exact format and parsing behavior.
6. Capture a baseline from multiple recent successful runs, not a single run. Record source counts, parsed config counts, unique candidates, stage pass rates, selected counts, output counts, duration, failures, and fallback events.
7. Separate source fetch metrics from candidate-level metrics. Avoid mixing counts with different units.
8. Record protocol, transport, backend, source, repository, endpoint, and family diversity in current outputs.
9. Record the actual GitHub-hosted runner cloud and region only from GitHub Actions runner-provisioner logs. State explicitly that this identifies the build/probe runner placement, not an end-user country, ISP, ASN, or consumer network.
10. Identify existing tests, benchmark scripts, observability gaps, data files, and operational failure modes.
11. Create a baseline report with commit SHA, workflow run IDs, time window, metric definitions, known gaps, and subscription contract snapshots.

**Deliverables:**
- Verified repository and CI snapshot.
- Inventory of existing subscription contracts; no new subscriptions.
- Baseline metrics and a reproducible measurement script or report.
- Golden compatibility tests for existing outputs.
- Prioritized risk and engineering backlog.

**Acceptance gate:**
- Existing subscription outputs can be generated and validated against golden contracts.
- Baseline metrics have clear denominators and time windows.
- The active branch and commit SHA are recorded.
- No production behavior has been changed in this phase.

### Phase 1 - Observation Data Architecture V2

**Goal:** Build a reliable observation layer that records what happened at every stage, including failures and cases that were never tested. This is the first major engineering milestone after Phase 0.

**Why first:** The current speed training path is based on successful observations. It cannot, by itself, teach a model the probability of failing to connect or pass validation. Better ML requires complete and correctly labeled observations first.

**Tasks:**

1. Define a versioned observation schema, separate from the current speed-training schema. Do not silently mutate or invalidate existing training records.
2. Define stable candidate fingerprints that do not contain or reveal raw credentials. Use a reviewed keyed-hash or equivalent design if identifiers must resist reverse lookup; define key rotation and migration behavior.
3. Record observation identity and provenance: observation ID, candidate fingerprint, timestamp, run ID, source IDs, pipeline version, validator version, model version if applicable, and test target/version.
4. Do not accept self-declared country, region, ISP/ASN, fixed/mobile, or other user-network metadata as runner provenance. Record GitHub-hosted runner cloud/region only in a separate source-provenanced Actions artifact parsed from the actual runner-provisioner log; do not collect public client IP, exact location, or user-network identifiers.
5. Record protocol and structural features needed for analysis without persisting the full raw proxy URI.
6. Model each pipeline stage explicitly: discovery, parse, compatibility, transport, handshake, strict validation, transfer, sustained stream, reconnect, and publication eligibility.
7. Use explicit outcome states: `pass`, `fail`, `not_tested`, `unknown`, and `target_unavailable`. Define the meaning and allowed transitions for each state.
8. Add standardized failure categories and optional structured detail. Examples include DNS failure, connection timeout, refused connection, TLS failure, authentication failure, protocol mismatch, upstream block, proxy reset, malformed response, rate limit, test-target failure, and measurement error.
9. Record quantitative observations where available: latency, jitter, throughput, bytes transferred, stream duration, reconnect result, attempt count, target count, and timing.
10. Include sample size, confidence or evidence metadata, test conditions, and target health. Do not fabricate values for fields that were not measured.
11. Design append-friendly storage, schema versioning, retention, deduplication, and migration. Bound file growth and avoid unbounded JSONL accumulation.
12. Add redaction tests proving credentials and raw URIs do not enter logs, telemetry, artifacts, or training data.
13. Add data-quality checks: missing required fields, impossible timestamps, duplicate observations, future timestamps, invalid stage transitions, and inconsistent outcomes.
14. Build an adapter so the existing positive speed observations can continue to feed the old speed model without breaking compatibility.
15. Populate V2 with a limited controlled run, inspect real records, then increase volume gradually.

**Deliverables:**
- Versioned observation schema and written data contract.
- Storage and ingestion path for all outcomes.
- Failure taxonomy and stage-state definitions.
- Privacy/redaction rules and automated tests.
- Backward-compatible path for existing speed training.
- Data-quality and volume monitoring.

**Acceptance gate:**
- Both success and failure observations are retained correctly.
- `unknown`, `not_tested`, and `target_unavailable` are not coerced into pass or fail.
- No raw URI or credential is present in test datasets, logs, or artifacts.
- Existing speed-model training still works against its supported data path.
- Schema versioning and data-quality tests pass.

### Phase 2 - Validation Engine V2

**Goal:** Make validation more representative of real use, more resistant to false results, and more diagnostic when a candidate fails.

**Tasks:**

1. Audit the existing stages and thresholds before changing them. Preserve current consumer requirements until benchmark evidence supports a change.
2. Separate cheap screening from expensive validation. Keep early tests inexpensive, then run strict, transfer, sustained-stream, and reconnect tests on eligible candidates.
3. Use multiple independent health targets and providers. Avoid letting one provider outage, CDN route, DNS issue, or rate limit make the entire candidate pool appear broken.
4. Track target health independently so `target_unavailable` does not become a proxy failure.
5. Standardize failure taxonomy and map low-level errors into stable categories.
6. Test protocols and transports according to their real capabilities. A successful TCP test does not prove UDP, QUIC, or other transports work.
7. Measure latency, jitter, transfer throughput, sustained stream behavior, reconnect success, timeout rate, and stability using explicit units and sampling rules.
8. Reuse fresh connections where required by the consumer policy; avoid accidentally testing only cached or reused sessions.
9. Define bounded retries, timeouts, backoff, concurrency, and resource limits per test type. Retries must not mask repeated failures.
10. Use safe synthetic test requests to known controlled targets. Do not route or collect user browsing traffic.
11. Add known-good and known-bad fixtures and tests for false positives and false negatives.
12. Evaluate IPv4/IPv6, DNS, SNI, TLS, and relevant protocol variants only where the implementation can verify them.
13. Record every attempt and target result in Observation V2.
14. Re-evaluate thresholds against baseline distributions and consumer requirements; do not lower a hard gate only to inflate output count.
15. Add validator versioning so historical results remain interpretable after rule changes.

**Deliverables:**
- Versioned validation stages and policy definitions.
- Multi-target health checks and explicit target-health state.
- Standard failure diagnostics.
- Structured performance and stability measurements.
- Regression fixtures and benchmark suite.

**Acceptance gate:**
- Proxy failure can be distinguished from target or measurement failure.
- Validation results are repeatable within defined tolerance.
- Hard consumer eligibility remains enforced.
- No protocol capability is claimed without a corresponding test.
- No unacceptable increase in false positives versus the baseline.

### Phase 3 - Source Discovery and Registry Intelligence V2

**Goal:** Find more useful and diverse sources, reduce wasted scanning, and manage the source registry using evidence rather than simplistic recency or missing-data assumptions.

**Tasks:**

1. Measure the incremental unique usable yield of each source, not just raw URLs or raw config counts.
2. Review the current rotating GitHub query sets and their coverage across protocols, languages, repository age, and source types.
3. Balance discovery over multiple runs so one query family does not monopolize each run. Keep explicit exploration budget for new repositories and new source families.
4. Evaluate README scanning, recursive Git tree scanning, code search where available, releases/assets, gists, and other source types. Confirm GitHub API availability and quota before adding or increasing any method.
5. Improve candidate path scoring and noise rejection with a labeled fixture set. Avoid tuning only to the current source distribution.
6. Deduplicate source URLs and source identities safely. Keep provenance and ownership/source attribution.
7. Track source freshness, content fingerprints, changed-content probes, fetch success, parse yield, transport outcome, strict outcome, and downstream usable yield as separate dimensions.
8. Replace neutral defaults for missing strict or transfer rates with explicit unknown state and confidence-aware estimates.
9. Evaluate Wilson lower bounds or Bayesian posterior estimates for rates where sample sizes differ. Store sample count and uncertainty alongside estimates.
10. Protect proven and historically productive sources when pruning a full registry. Do not evict them merely because a new source has a newer timestamp.
11. Make quarantine reversible and evidence-based. Define retry windows, recovery rules, and manual override behavior.
12. Rank by a balanced combination of unique usable yield, reliability, freshness, protocol/source diversity, and confidence.
13. Preserve diversity quotas across repositories, path families, protocols, transports, and source age. Avoid a winner-takes-all source list.
14. Benchmark registry cap, active-source cap, tree scan cap, and per-run budgets before changing limits.
15. Add diagnostics that explain why a source was selected, deprioritized, quarantined, recovered, or pruned.

**Deliverables:**
- Source score with sample confidence and explicit unknown state.
- Registry protection and pruning policy for proven sources.
- Balanced discovery schedule and measured per-source yield.
- Reversible quarantine/recovery logic.
- Source selection diagnostics and tests.

**Acceptance gate:**
- Discovery does not materially lose protocol or source diversity.
- Proven sources are protected from timestamp-only eviction.
- Unknown data does not become an artificial positive score.
- API quota and runner cost remain bounded and observable.
- Source ranking improves unique usable yield or provides a justified exploration benefit.

### Phase 4 - ML Intelligence V2

**Goal:** Evolve from a speed-only ranker into a set of evidence-based predictors for end-to-end usability and performance. Preserve the current speed model as a separate useful component.

**Model design:**

Build distinct models only when there is enough representative data. Candidate tasks include:

- Connectivity probability: probability of passing transport and handshake checks.
- Strict usability probability: probability of passing the current hard consumer validation.
- Sustained transfer probability: probability of passing transfer and sustained-stream checks.
- Throughput regression: expected throughput conditional on usable connection.
- Latency or jitter regression: expected response behavior under a defined probe profile.
- Stability prediction: probability of remaining usable or reconnecting successfully over a defined time window.
- Runner-placement diagnostics: optionally compare outcomes across GitHub-hosted cloud/region groups only when the metadata is present and sample sizes support the comparison. This is a measurement-environment control, not a model of consumer geography or ISP reachability.

**Tasks:**

1. Keep the pure-Rust historical speed prior operational as a transparent baseline while building V2 outcome models alongside it; do not require the retired native scorer as a Phase 4 prerequisite.
2. Use Observation V2 as the canonical source for new outcome models.
3. Define label windows precisely. For example, stability must state whether it predicts a successful reconnect after a fixed interval or a sustained availability window.
4. Build structural, protocol, transport, backend, endpoint-family, source-provenance, and historical features that are actually available at prediction time.
5. Keep GitHub-hosted runner cloud/region as provenance for evaluation stratification only; never treat it as consumer region, ISP, ASN, fixed/mobile network, or a predictive feature for user geography.
6. Avoid leakage from future validation outcomes, future source data, same-candidate duplicates, or post-selection fields.
7. Use chronological holdouts and grouped holdouts by candidate, endpoint, IP/family, source, and observed GitHub runner placement where sample support exists. Include unseen-candidate evaluation.
8. Compare against honest baselines such as global rate, protocol-family rate, source prior, and the current speed-only ranking.
9. Evaluate classifiers with calibration, Brier score, log loss, precision/recall, PR-AUC where appropriate, and precision@K. Evaluate regressors with MAE/RMSE and top-K lift.
10. Evaluate selection utility, not only model metrics: usable candidates per test budget, top-K strict pass rate, throughput among eligible candidates, stability, and diversity.
11. Use confidence bounds or uncertainty-aware ranking. Cold-start candidates must have a transparent fallback, not invented confidence.
12. Add feature importance and error analysis to identify spurious correlations and source/region bias.
13. Train, evaluate, and report model versions reproducibly with data windows, code SHA, parameters, and dataset version.
14. Keep new models in shadow mode first. Enable a model only after it demonstrates repeatable, statistically credible improvement on relevant holdouts without critical subgroup regressions.
15. Add a safe fallback to existing selection if the model is unavailable, stale, uncalibrated, or fails validation.

**Deliverables:**
- Versioned model datasets and training pipelines.
- Separate connectivity, strict, transfer/stability, and performance prediction models where data permits.
- Leakage-resistant evaluation reports.
- Model calibration, subgroup, and ranking metrics.
- Shadow mode and production fallback.

**Acceptance gate:**
- The old speed model remains usable and compatible.
- New labels include failures and correctly distinguish unknown/not-tested/target failures.
- No known temporal or group leakage remains.
- Model predictions are calibrated enough for their intended use.
- No new model influences production selection until it beats an explicit baseline on holdout data and passes subgroup checks.

### Phase 5 - Adaptive Testing and Selection Intelligence

**Goal:** Spend test resources where they provide the most information and value, while maintaining discovery, coverage, and diversity.

**Tasks:**

1. Divide the test budget between exploitation (promising known candidates), exploration (uncertain but promising candidates), and coverage gaps (under-tested protocols, sources, endpoints, or regions).
2. Keep an exploration floor so existing winners do not prevent new candidates from being discovered and measured.
3. Use staged tests: cheap checks first, expensive sustained and stability tests only when justified.
4. Adjust recheck cadence using freshness, time since last success, observed decay, stability history, and source-content changes.
5. Incorporate uncertainty into priority. A high predicted score with little evidence should not be treated as certainty.
6. Avoid positive-feedback loops where only historical winners are tested and therefore only winners appear in future training data.
7. Keep family, endpoint, source, and protocol diversity constraints in candidate selection.
8. Track why each candidate was selected for testing and which budget category paid for it.
9. Compare adaptive testing with fixed/random and existing policies using the same budget and candidate pool.
10. Provide deterministic fallback behavior if model outputs or history are missing.
11. Make policy changes versioned and reversible.

**Deliverables:**
- Adaptive test scheduler with exploration and coverage budgets.
- Candidate priority and selection explanations.
- Recheck policy based on freshness and observed stability.
- Controlled benchmark against current fixed strategy.

**Acceptance gate:**
- More usable candidates or more information per unit of test cost than baseline.
- No severe loss of new-source discovery or protocol diversity.
- No self-reinforcing positive-only feedback loop.
- Every selection policy has a deterministic fallback and rollback path.

### Phase 6 - GitHub-hosted Runner Placement Attribution

**Goal:** Preserve the actual execution environment as provenance for ProxyRift's GitHub-hosted measurements, so analysis can detect runner-placement effects without pretending that one cloud runner represents consumer networks.

**Hard boundary:** The only runtime is GitHub-hosted Actions runners. A runner-provisioner region is a cloud execution location, not an end-user country, ISP, ASN, mobile/fixed network, or independent operator vantage. ProxyRift must make no consumer-region or ISP reachability claim from this metadata.

**Tasks:**

1. Capture the source-provenanced `Runner Image Provisioner` region/cloud fields and runner image name/version from the completed Observation-only Capture job log using the GitHub Actions API.
2. Bind every metadata record to the exact workflow run ID, attempt, source job ID, and source commit SHA.
3. Store only the small parsed metadata JSON as a GitHub Actions artifact with bounded retention. Never archive raw job logs for this purpose or write to local/external storage beyond the ephemeral runner.
4. Treat missing, malformed, or inaccessible log metadata as `unavailable`; collection must not fail the core Observation V2 run.
5. Remove self-declared country, region, ASN/ISP, network-type, and probe-version environment variables from Update Configs observation jobs.
6. Use runner placement only for descriptive provenance and, if evidence volume later supports it, evaluation stratification. Keep it out of candidate eligibility, ranking, model features, and publication until a separate evidence-based review.
7. Track the number of unique observed runner cloud/region pairs, distinct runs, and unavailable metadata records. Do not infer a region from IP geolocation or an external lookup service.
8. Retain the strict distinction between actual runner placement and consumer geography in all reports and product claims.

**Deliverables:**
- A small GitHub-only runner-placement artifact per successful test-branch observation run.
- Parser tests for provisioner-log extraction, run/job binding, unavailable metadata, and bounded archive handling.
- Updated workflow contracts proving that collection is restricted to successful observation-only runs on `test`.
- Explicit documentation of what the runner metadata can and cannot establish.

**Acceptance gate:**
- The artifact is produced only from the actual Observation-only Capture job log and is bound to the exact workflow run, attempt, job, and SHA.
- The record contains only GitHub-reported cloud/region and runner-image metadata; it contains no guessed country, ISP, ASN, consumer network, or operator identity.
- Missing metadata is recorded as unavailable without failing the observation workflow.
- No VPS, self-hosted runner, local machine, external database, remote operator, independent intake service, or external storage is required.
- No regional/ISP consumer claim, model feature, ranking, eligibility, quota, validation, or publication behavior is enabled by this phase.

### Phase 7 - Optimize Existing Subscription Outputs

**Goal:** Improve what users receive through the existing subscriptions without adding a subscription, endpoint, or public feed.

**Tasks:**

1. Map all existing subscription generation paths and downstream contracts from Phase 0.
2. Keep names, paths, file formats, update schedules, and consumer expectations stable.
3. Use hard validation as the eligibility gate. Only eligible candidates may enter final output selection.
4. Use AI predictions as ranking signals among eligible candidates, never as validation substitutes.
5. Rank with end-to-end utility: expected usability, throughput, latency, stability, and confidence, conditioned on an available measurement profile.
6. Preserve protocol, transport, backend, endpoint, source, and family diversity within existing output limits.
7. Avoid selecting many configs that resolve to the same endpoint or infrastructure where that harms resilience.
8. Do not infer global, country-specific, or ISP-specific suitability from GitHub runner placement. There is no independent consumer-network vantage in the GitHub-hosted-only architecture.
9. Keep trust/privacy/anonymity claims separate; do not add unsupported labels to existing outputs.
10. Run new selection in shadow mode and compare the exact existing output against the baseline using consistent test budgets.
11. Treat each existing subscription as an independent publication unit: generate, validate, and publish it without making unrelated subscriptions depend on its success.
12. For routine scheduled refreshes, do not require a measurable improvement over the previous snapshot. Require only the subscription-specific safety, integrity, format, compatibility, and minimum-viability gates established in Phase 0. A refresh that passes those gates may publish even when its candidate count or quality score is unchanged or modestly lower within the accepted operating range.
13. If one subscription fails its own gate, retain that subscription's last-known-good output and continue eligible updates for the others. Use atomic publication so consumers never see a partially written output.
14. Verify exact output format, ordering assumptions, deduplication, size limits, freshness, and consumer compatibility.

**Deliverables:**
- Improved ranking/selection inside existing feeds only.
- Compatibility and golden-output tests.
- Before/after quality, diversity, and reliability report.
- Safe fallback to the previous known-good output.

**Acceptance gate:**
- No new subscription or public feed has been created.
- Existing names, paths, formats, and schedules remain compatible.
- The new selection policy demonstrates improvement against the baseline on the agreed evaluation window, without unacceptable diversity or reliability regressions. This improvement requirement applies to engine/model/selection changes, not to every routine scheduled refresh.
- Routine refreshes can publish without proving hourly improvement, provided their own safety and minimum-viability gates pass.
- A failure in one subscription does not block unrelated subscription updates.
- The failing subscription retains its own last-known-good output.
- Hard validation remains enforced.
- Atomic publication and rollback have been tested.

### Phase 8 - Production Hardening and Continuous Benchmarking

**Goal:** Make the improved system secure, observable, reproducible, maintainable, and resistant to regressions.

**Tasks:**

1. Add unit, integration, contract, regression, and property-based tests around parsing, discovery, validation, training, selection, and publication.
2. Add deterministic fixtures and replayable benchmark datasets where licensing and privacy allow.
3. Track workflow duration, runner resource use, GitHub API quota, network usage, memory, registry size, observation volume, and model artifact size.
4. Add monitoring for discovery yield, stage pass rates, target health, validation errors, output size, diversity, freshness, and fallback activation.
5. Monitor model drift, calibration drift, feature distribution shifts, label delay, and subgroup degradation.
6. Add dependency and build reproducibility checks, supply-chain scanning, secret redaction, SSRF protections, safe redirect handling, and egress controls.
7. Review concurrency, retries, rate limits, timeouts, and error handling to prevent cascading failures.
8. Verify artifact retention, dataset retention, model versioning, and reproducible rollback.
9. Define operational runbooks for failed discovery, target outage, empty candidate pool, model failure, publication failure, and unavailable runner-placement metadata.
10. Keep production changes behind controlled rollout switches where practical.
11. Review every periodic workflow for unnecessary work and repeated downloads/scans.
12. Maintain a changelog of behavior-affecting changes and metric impact.

**Deliverables:**
- Automated regression and compatibility suite.
- Operational dashboards/reports and failure alerts.
- Security and resource controls.
- Runbooks, rollback procedures, and reproducible artifacts.
- Continuous benchmark report per meaningful change.

**Acceptance gate:**
- Critical pipeline paths have automated tests.
- Existing subscription contracts remain covered by tests.
- Failures are observable and recoverable.
- Model/data versions can be reproduced or rolled back.
- Resource and security controls are verified.

---

## 6. Global scorecard

Every phase should report the metrics it changes. Do not compress unlike quantities into one headline number.

**Discovery and source intelligence**
- Sources discovered, fetched, parsed, and retained, with clear denominators.
- Unique usable candidate yield per source and per discovery budget.
- Freshness, changed-content yield, source reliability, and confidence.
- Repository, path-family, protocol, transport, and source diversity.
- Registry churn, proven-source retention, quarantine and recovery rates.
- GitHub API requests/quota and runner cost.

**Validation and candidate quality**
- Pass rate at each stage, with `not_tested`, `unknown`, and target failures reported separately.
- Strict consumer pass rate, sustained transfer rate, reconnect success, and stability windows.
- Latency and jitter percentiles; throughput percentiles; stream duration.
- Failure categories and test-target health.
- False-positive and false-negative rates on known fixtures.

**ML quality**
- Calibration, Brier score, log loss, PR-AUC/ROC-AUC where appropriate.
- Precision@K, top-K strict pass rate, and throughput/stability lift.
- MAE/RMSE for regression models.
- Chronological, unseen-candidate, grouped endpoint/source, and regional holdout results.
- Subgroup coverage, confidence, and fallback frequency.

**Existing subscription quality and operations**
- Number of eligible and published candidates under the existing contract.
- Diversity across protocols, endpoints, families, and sources.
- Successful consumer validation and downstream compatibility.
- Output freshness, publication success, and fallback rate.
- Workflow duration, resource use, and incident rate.

For every metric, state the time window, sample size, vantage point, test policy version, and confidence/uncertainty when applicable.

## 7. Release, scheduled refresh, and change policy

These are two different operations and must not be conflated.

**A. Routine scheduled subscription refresh (for example, the hourly config update)**

1. A scheduled refresh is a content refresh using the currently approved pipeline. It is not a release of a new engine, model, threshold, or selection policy.
2. It does not have to show measurable improvement over the previous hourly output. Config pools naturally fluctuate; requiring every run to beat the previous run would cause unnecessary stale outputs.
3. Each existing subscription is evaluated independently against its own Phase 0 contract and safety gates: valid format, integrity, consumer compatibility, hard-validation eligibility, and its documented minimum-viability/fallback rules.
4. If a subscription's new output passes its gates, publish it atomically even if its count or measured quality is similar to, or modestly below, the prior snapshot within the approved operating range. Freshness alone is not a reason to bypass safety gates.
5. If a subscription's output is empty, corrupted, incompatible, below its established minimum, or otherwise fails a critical gate, keep that subscription's last-known-good output. Do not let that failure block other subscriptions whose outputs passed their gates.
6. Record per-subscription outcome: published, retained-last-known-good, or skipped, with a specific reason and relevant measurements. Avoid a single global pass/fail that masks independent results.
7. Do not invent new minimum thresholds during implementation. Phase 0 must inspect and document the existing per-subscription thresholds and fallback behavior; any proposed threshold change is a separate policy change requiring evidence and tests.

**B. Engine, model, threshold, or selection-policy change**

Every material behavior change must pass this sequence:

1. Unit, integration, contract, and regression tests appropriate to the change.
2. Review the complete diff for unintended behavior, secrets, compatibility, and security issues.
3. Compare against a saved baseline using equivalent data and test budgets.
4. Run shadow mode or canary for model/selection/policy changes.
5. Review overall and subgroup metrics, sample counts, uncertainty, and operational cost.
6. Activate only when there is measurable improvement (or a clearly justified safety/security fix) and no unacceptable critical regression.
7. Verify rollback to the previous known-good behavior.

Insufficient evidence means keep the behavior change in shadow mode or retain the existing fallback; it does not mean stop ordinary scheduled refreshes that pass their existing gates. Do not lower standards merely to publish more configs.

## 8. Anti-patterns to avoid

- Adding a new subscription to make progress look larger.
- Optimizing raw config count as the only success metric.
- Treating source-fetch success as proxy connectivity.
- Treating unknown or not-tested as fail, pass, or an arbitrary neutral score.
- Training pass/fail models only on fully successful records.
- Letting AI bypass validation or create unsupported confidence.
- Letting one cloud runner stand in for all countries or ISPs.
- Claiming Iran-specific or ISP-specific usability without independent evidence.
- Pruning proven sources only because newer sources have fresher timestamps.
- Eliminating exploration and diversity in favor of a few current winners.
- Activating a model without temporal and grouped holdouts.
- Storing raw credentials, proxy URIs, user browsing, or sensitive traffic.
- Equating connectivity with anonymity, privacy, or trustworthiness.
- Changing subscription names, paths, formats, or schedules without explicit authorization.
- Requiring every hourly refresh to outperform the immediately previous output.
- Letting one subscription's failed refresh block all other subscription refreshes.
- Treating a routine content refresh as though it were a new model or engine release.

## 9. Git and implementation discipline

Before any code edit:

1. Inspect the live branch, HEAD SHA, recent commits, working-tree status, diffs, and relevant workflow runs.
2. Confirm current `main` and its protection state. Do not rely on an old audit SHA without rechecking it.
3. Use the `test` branch. If it does not exist, create it from the latest verified `main` after checking the ref.
4. Do not edit `main` directly.
5. Preserve existing user changes. Never overwrite or discard unknown modifications.
6. Make one logical change at a time; test it; inspect the full diff; then continue.
7. Before pushing, inspect the final diff and test status. Do not claim success until checks actually complete.
8. Follow relevant commit CI checks. A CodeQL-only result is not proof that functional tests passed.
9. Do not open a PR, merge, or enable auto-merge unless explicitly requested.
10. At the end of each phase, record: branch, commit SHA, changed files, tests, CI run IDs/results, before/after metrics, known issues, rollback state, and next task.

If no local worktree or local status is available, say so plainly. Do not claim to have checked a local `git status` or local diff when only GitHub file/ref data was inspected.

## 10. Historical audit snapshot - re-verify before use

The following was observed in a read-only audit of `rekt0ro/ProxyRift` at main commit `dce0000404f6bdbabff2f9ece0f28ce59a3a46a3`, around 2026-12-20. These facts can become stale and must be rechecked before implementation.

**Repository state at that time**
- Main was protected.
- The `test` branch lookup returned 404; no test branch existed at that time.
- No code files were changed, no branch was created, and no PR was opened during that audit.
- No local checkout/worktree status was available in that audit.
- Workflow run `50619392582` was last observed in progress at the `Build Light subscription` step. A later log retrieval attempt returned `BlobNotFound`; full logs were therefore not available.

**Discovery and registry snapshot**
- Each run executed one of five rotating GitHub search query sets, up to 16 search requests, plus README and Git tree scanning.
- Limits observed in code included `MAX_DISCOVERY_REPOS=500`, `MAX_TREE_SCANS=150`, `MAX_TREE_FILES_PER_REPO=40`, `MAX_ACTIVE_SOURCES=600`, `MAX_NEW_SOURCES=800`, `MAX_REGISTRY_SOURCES=10000`, `MAX_NEW_ACTIVE_SOURCES=75`, and `MAX_PROVEN_ACTIVE_SOURCES=250`.
- The source registry contained 10,000 records and was at its cap.
- Of 5,347 checked entries, 3,241 had zero config yield and 2,106 had positive config yield. A further 4,653 records were unchecked. Do not count unchecked records as zero-yield.
- 1,563 sources had transport samples; across those samples, 353,116 configs were tested and 238,083 were reachable.
- 1,217 sources had strict samples; 7,695 strict tests and 4,449 strict passes were recorded.
- 52 sources were in quality quarantine. Approximately 393 appeared to meet the then-used proven-source criteria.
- Registry pruning used recency-oriented fields and could risk evicting valuable proven sources.
- Missing strict/transfer rates could default to 0.5 in source scoring, potentially overstating weakly measured sources.

**Validation and Light pipeline snapshot**
- The pipeline included parsing, compatibility screening, transport testing, HTTP handshake, strict validation, transfer tests, and sustained-stream Light selection.
- The main handshake target included `http://cp.cloudflare.com/`; validator code had additional targets including Google generate_204 and throughput targets.
- The Light polish path used sustained streaming with multiple segments and diversity controls. `build_light_subscription.py` used the Light polish binary and preserved the previous published subscription on error or an undersized candidate pool.

**Retired throughput-model snapshot**
- The retired throughput predictor estimated log stream throughput; it was not a general usability or regional-reachability model.
- It had 61 features at that time: 53 structural and 8 history features; no region/ISP/ASN vantage feature was present.
- The current speed-training path retained positive successful observations after strict, transfer, and stream checks. It was not a complete failure dataset.
- The existing model used recent observations and chronological/unseen-candidate evaluation safeguards. Preserve its behavior unless a later, separately evaluated replacement is justified.

**Important correction to historical counts**
An earlier rough calculation incorrectly stated that 7,894 sources had zero yield by counting unchecked records as zero-yield. The corrected checked zero-yield count is 3,241 of 5,347 checked records. This correction must be preserved if these snapshot numbers are ever reused.

---

## 11. Handoff state for a new chat

**Project decisions already made**
- The goal is to make ProxyRift as good as technically feasible, based on evidence rather than claims.
- No new subscriptions are to be added. Improve the existing subscription outputs only.
- Keep existing subscription names, paths, formats, schedules, and consumer contracts compatible.
- Routine hourly refreshes must continue when their own safety and minimum-viability gates pass; they do not need to beat the previous snapshot on every run.
- Each subscription is an independent publication unit. A failed refresh retains only that subscription's last-known-good output and must not block unrelated subscriptions.
- Measurable improvement is required for engine/model/selection-policy changes, not for every routine content refresh.
- Preserve the existing speed model while building complete observation data and additional predictors.
- First engineering milestone after baseline: Observation Data Architecture V2.
- Regional reliability, especially for filtered networks such as Iran, must be measured from independent regional probes. A central GitHub Actions runner is not enough.
- Hard validation stays authoritative; AI is a ranking and prediction layer, not a validation bypass.
- Preserve source, protocol, endpoint, and family diversity; protect proven sources while maintaining exploration.
- Do not conflate source-fetch quality, proxy connectivity, speed, stability, anonymity, privacy, and trust.
- No PR, merge, or auto-merge without explicit user instruction.

**Implementation status as of this roadmap**
- This roadmap is a plan, not an implementation. No code change was made as part of preparing this document.
- The last historical audit SHA and workflow status are listed above and must be rechecked.
- The existence and state of the `test` branch must be rechecked before work starts.

**Next action in the new chat**
Start Phase 0. Re-inspect the live repository and workflows, verify the current `main` SHA and `test` branch, inventory the existing subscription contracts, and refresh the baseline metrics. Do not jump directly into model code before the baseline and data contract are understood. After Phase 0 passes its acceptance gate, begin Phase 1 incrementally.

## 12. Ready-to-paste prompt for the next chat

Continue the `rekt0ro/ProxyRift` project using `docs/ProxyRift_Roadmap_and_Handoff.md` on `test` as the master roadmap and continuity record.

The target is to make ProxyRift as good as technically feasible, based on measurable evidence. A strict product constraint is that **no new subscription may be added**. Improve only the existing subscription outputs, preserving their current names, paths, formats, schedules, and consumer compatibility.

Important operational rule: distinguish routine scheduled content refreshes (including the hourly config update) from engine/model/selection-policy releases. A routine refresh does not need to outperform the previous snapshot; each existing subscription should publish independently whenever its own established safety, integrity, compatibility, hard-validation, and minimum-viability gates pass. If one subscription fails, retain only that subscription's last-known-good output and continue other eligible updates. Never make one subscription's failure block all subscriptions. Phase 0 must document the actual per-subscription gates and fallbacks before changing them. Measurable improvement is required for material engine/model/selection-policy changes, not every hourly refresh.

Start with Phase 0: inspect the live repository state, current branch, HEAD, recent commits, working-tree status and diffs, branch protection, relevant GitHub Actions runs, existing subscriptions, and baseline metrics. Re-verify all historical snapshot details; do not assume the previous SHA, branch state, or workflow status is still current.

Before editing, use the `test` branch; if it is missing, create it from the latest verified `main`. Never edit `main` directly. Preserve existing changes. Work incrementally, test each logical unit, inspect the full diff and relevant CI checks, and report exact commit SHAs and test outcomes. Do not create a PR or merge unless explicitly asked.

After Phase 0, prioritize Observation Data Architecture V2. It must retain successful and failed outcomes and distinguish `pass`, `fail`, `not_tested`, `unknown`, and `target_unavailable`; it must not store raw proxy credentials or user traffic; and it must not break the existing speed model or training compatibility. Continue phase by phase using each acceptance gate. At the end of each phase, update this handoff with completed work, commit SHA, tests/CI, before-and-after metrics, remaining risks, and the next action.


---

## 13. Live Phase 0 audit - 2026-12-20

**Audit scope:** read-only inspection of the live GitHub repository and five completed routine `Update Configs` runs. The only repository mutation was creation of `test` from the re-verified `main` HEAD. No production code, workflow, or subscription output was changed during this audit. This section supplements the historical snapshot above; it does not overwrite it.

### 13.1 Verified repository state

| Item | Live state at audit | Evidence / qualification |
|---|---|---|
| Repository | `rekt0ro/ProxyRift`, public, default branch `main` | GitHub repository metadata |
| `main` HEAD | `d840fc9f7fe964e97c286e1f0b2c155d07bff77a` | Commit timestamp `2026-12-20T12:01:50Z`; message `Update subscriptions and validation state` |
| Parent of HEAD | `dce0000404f6bdbabff2f9ece0f28ce59a3a46a3` | Commit timestamp `2026-12-20T11:02:57Z` |
| `test` | Created successfully from `d840fc9f7fe964e97c286e1f0b2c155d07bff77a` | Re-fetched ref confirmed same SHA; branch is not protected |
| `main` protection | `protected: true` | Active repository ruleset `24042978`, `Protect main` |
| Ruleset behavior | Applies to `~DEFAULT_BRANCH`; blocks deletion and non-fast-forward updates; no bypass actors; current user cannot bypass | Ruleset endpoint was readable; classic branch-protection endpoint returned 403, so classic settings were not independently inspected |
| Local worktree | **Not verified** | No local repository checkout was available. `git ls-remote` failed because the environment could not resolve `github.com`. Do not interpret this as a clean working tree; local status and diffs remain unknown. |
| Tags/releases | Releases endpoint returned an empty list; tags endpoint was not available through the connector | No release-based baseline used |

Recent `main` commits remain subscription/state refresh commits. A comparison from `55c01edab4cf02c1373b0956e7d22c98e478cd75` to current HEAD found 14 commits ahead and no commits behind; the intervening changed files were under `subscriptions/`. The latest source-code CI remains associated with `55c01edab4cf02c1373b0956e7d22c98e478cd75`, not with a new engine release.

**Branch discipline:** `main` was not edited. `test` currently points to the same SHA as `main`; no implementation commit, PR, or merge was made.

### 13.2 CI and scheduled-refresh state

The latest verified source-code checks on `main` were:

- CI run `50549638076`, `push`, head `55c01edab4cf02c1373b0956e7d22c98e478cd75`: **success**.
- CodeQL run `50549638217`, `push`, same head SHA: **success**.
- The CI workflow path filters include source, scripts, and workflow files, but not `subscriptions/**`. The 14 commits after the above source-code commit changed subscription/state snapshots only, so they did not trigger a new source CI run.
- The successful routine update run `50619392582` generated the current `main` snapshot at `d840fc9f7fe964e97c286e1f0b2c155d07bff77a`; its actual publication gate, sing-box checks, and Mihomo checks completed successfully.

`update.yml` uses `workflow_dispatch`, not a GitHub Actions `schedule` stanza. Its comment identifies cron-job.org as the external scheduler. Five observed starts were approximately hourly (07:30, 08:30, 09:30, 10:30, 11:30 UTC). This is a routine content refresh, not an engine/model/selection-policy release.

At the last live re-check, run `50625371057` (started `2026-12-20T12:30:30Z`, head `d840fc9f7fe964e97c286e1f0b2c155d07bff77a`) was still **in progress** at `Collect & transport-test configs`. No result is inferred for that run.

### 13.3 Existing subscription contract inventory

The README defines eight existing public outputs and their current raw URLs. No new subscription is proposed.

| Subscription | Path | Format / current count | Public URL |
|---|---|---|---|
| Light | `subscriptions/light.txt` | Plain-text proxy URIs; 142 unique entries | `https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/light.txt` |
| Light | `subscriptions/light-base64.txt` | Base64 of Light plain text; one non-empty encoded line | `https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/light-base64.txt` |
| Light | `subscriptions/light-clash.yaml` | Clash/Mihomo YAML; 141 proxy entries in current snapshot | `https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/light-clash.yaml` |
| Light | `subscriptions/light-singbox.json` | sing-box JSON; 142 outbounds in current snapshot | `https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/light-singbox.json` |
| All | `subscriptions/all.txt` | Plain-text proxy URIs; 2,000 unique entries | `https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/all.txt` |
| All | `subscriptions/all-base64.txt` | Base64 of All plain text; one non-empty encoded line | `https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/all-base64.txt` |
| All | `subscriptions/all-clash.yaml` | Clash/Mihomo YAML; 2,000 proxy entries in current snapshot | `https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/all-clash.yaml` |
| All | `subscriptions/all-singbox.json` | sing-box JSON; 1,954 outbounds in current snapshot | `https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/all-singbox.json` |

The observed cadence is hourly via the external `workflow_dispatch` scheduler. The repository does not define the external scheduler's configuration, so the exact cron-job.org account settings were not inspected.

README consumer compatibility notes:

- Supported protocols are VLESS, VMess, Trojan, Shadowsocks, Hysteria v1, Hysteria2, TUIC, SOCKS, HTTP, and WireGuard.
- Hysteria v1 and WireGuard are excluded from Light. WireGuard may appear in All plain text/Base64 but is not supported by the current Clash/Mihomo or sing-box exporters.
- Clash/Mihomo can omit configurations it cannot represent, including TUIC and SOCKS4/4a. All sing-box can contain fewer entries than All plain text where mapping is unsupported. Light sing-box is generated only when every Light entry is convertible.
- Passing validation is not a claim that a public proxy is trustworthy, private, anonymous, or secure.

Current plain-text protocol counts were parsed from the live outputs:

- Light (142): VLESS 70, VMess 32, Shadowsocks 35, Trojan 4, SOCKS4 1.
- All (2,000): VLESS 849, VMess 671, Shadowsocks 135, HTTP 152, SOCKS5 92, Trojan 17, Hysteria2 35, `hy2` 46, TUIC 1, Hysteria v1 2.

The current Base64 payloads were decoded and compared byte-for-byte with their corresponding plain-text files after removing terminal CR/LF: **both matched**. The decoded payload sizes were 461,134 bytes for All and 33,266 bytes for Light. Both plain-text files had unique, non-empty entries (2,000/2,000 and 142/142).

### 13.4 Actual per-subscription gates and fallbacks (before any changes)

These are the current implementation rules found in `update.yml`, `build_light_subscription.py`, `prepare_published_outputs.py`, `encode_subscriptions.rs`, `publish_common.py`, and `main.rs`. They are a baseline description, not an endorsement of the cross-subscription coupling.

| Output / stage | Existing gate | Existing fallback / coupling |
|---|---|---|
| Shared discovery and collection | GitHub discovery and persisted-source fallback; global collection cap 30,000; compatibility screening; transport reachability where supported; HTTP handshake with a latency limit | If no usable transport candidates remain, or no candidates pass HTTP handshake, collection returns an error. Downstream build/generation/publication steps are skipped, so **all** existing outputs retain their last published versions. |
| Light plain text | `LIGHT_MIN_PUBLISH=50`; `LIGHT_SELECTION_LIMIT=200`; Light builder uses strict validation, transfer and sustained-stream checks, plus endpoint/family caps | When the Light validator returns successfully but selects fewer than 50 (or no file), it leaves the previous `light.txt` in place and returns success, allowing later steps to continue. If the builder exits non-zero, later default-success steps are skipped, which also prevents All from publishing. |
| All plain text | Selected from the HTTP-passed working candidate pool; capped at 2,000 (`ALL_MAX_PUBLISH=2000`); `prepare_published_outputs.py` enforces `ALL_MIN_PUBLISH=1000` and maximum 2,000 | All has no isolated last-known-good decision in the current publication gate. An All count below 1,000 or above 2,000 fails the shared core gate and prevents publication of all six core outputs, including otherwise-valid Light outputs. |
| Light Base64 | Must decode successfully and exactly mirror `light.txt` after trailing CR/LF removal | A mismatch is a hard failure of `prepare_published_outputs.py`; it blocks the shared core publication group. |
| All Base64 | Same exact decode/mirror rule for `all.txt` | A mismatch is a hard failure of the shared core publication group. |
| Light sing-box | JSON object with a non-empty `outbounds` array; every outbound needs non-empty `type` and `tag`; generated render must be complete for Light; actual pinned `sing-box check` | Individual rejected outbounds can be isolated and filtered. If all outbounds are rejected, or the validator is unavailable, the shared preparation gate fails; all six core outputs are withheld. |
| All sing-box | Same structural and actual `sing-box check`; unsupported configs may be omitted, provided the output remains non-empty and internally accounted for | A malformed, empty, unaccounted, or wholly rejected All sing-box output fails the same shared core gate and blocks Light core outputs as well. There is no separate minimum sing-box count beyond non-empty/valid output. |
| All Clash and Light Clash | Structural YAML validator; count must match the generated count manifest; actual Mihomo `-t` validation | If either Clash output fails, or Ruby/Mihomo is unavailable, **both** Clash outputs are omitted from the publication manifest and their previous versions are retained. The other core formats may still publish if their gates pass. |
| Publisher | `.publication-manifest.json` must select all six `CORE_OUTPUT_FILES`; Clash is either selected as a pair or skipped as a pair; every selected file must exist and be non-empty | The Git publisher snapshots the selected output set and optional state files, then publishes them together in a commit. If preparation fails, publisher is skipped. When Light build succeeded but preparation failed, the separate state-only path can publish learning-state files, but it does not publish any subscription output. |

**Important product-contract gap found:** the live code does not yet satisfy independent publication for each subscription. The six core files (All/Light text, Base64, and sing-box) are one mandatory publication unit. A failure in either subscription's minimum count, Base64, or sing-box validation can block the other subscription. Clash is also coupled as an All/Light pair. Upstream collection or Light-builder hard failures can stop the entire workflow before All can publish. These findings must be preserved as Phase 0 baseline; do not silently fix them by changing thresholds during a routine refresh.

### 13.5 Five-run production baseline

The following five consecutive successful routine refreshes were inspected from workflow job logs and artifacts. Counts in different columns have different units and must not be added together.

| Update run | Start UTC | Repositories discovered by search | Unique source candidates | Active / source-health checked | Configs before 30k cap | Light candidates received | Light published | All published | Wall time |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `50596723344` | 07:30:30 | 752 | 805 | 326 / 426 | 59,892 | 4,564 | 105 | 2,000 | 28m20s |
| `50602142278` | 08:30:29 | 651 | 2,173 | 373 / 473 | 59,884 | 4,122 | 126 | 2,000 | 34m47s |
| `50607839058` | 09:30:30 | 699 | 1,293 | 370 / 470 | 59,880 | 3,901 | 121 | 2,000 | 35m27s |
| `50613635437` | 10:30:31 | 1,053 | 1,663 | 407 / 507 | 59,863 | 3,460 | 134 | 2,000 | 33m10s |
| `50619392582` | 11:30:28 | 937 | 1,803 | 380 / 480 | 59,902 | 3,578 | 142 | 2,000 | 32m17s |

Across those five runs:

- All remained at 2,000. Light ranged from 105 to 142 (mean 125.6; median 126), each above the existing minimum of 50. The 200 figure is the selection target/limit, not the minimum viable publication threshold.
- The five run-level `Full-path validation (10 MiB)` counters sum to 982 / 1,624 (60.47%). Keep this summary metric distinct from the separate 1 MiB and 9 MiB test counters below.
- The 1 MiB stability counters sum to 1,540 / 1,961 (78.53%). The 9 MiB sustained-transfer counters sum to 982 / 1,203 (81.63%). These describe tests actually run under the current pipeline; they are not regional or global availability rates.
- Unseen-family coverage summed to 446 / 628 published Light configs (71.02%). Per-run values were 80.0%, 65.9%, 70.2%, 70.9%, and 69.7%.
- Collection reported 59,863-59,902 configs before the 30,000 global cap. The Light candidate pool received 3,460-4,564 candidates per run.
- The source registry was at its 10,000-record cap before and after each observed discovery pass. Active sources were 326-407; source-health checks were 426-507; quarantined-source totals were 691-705.
- Discovery used 16 GitHub search requests per run and rotated query sets. Search returned 651-1,053 repositories; README/tree processing yielded 805-2,173 unique source candidates. These are repository/source units, not proxy-config units.
- All output diversity in the collection summary was 1,565-1,895 unique hosts and 510-728 IP networks among the 2,000 All configs. No geographic/ISP inference is supported by those central-runner measurements.
- End-to-end workflow time was 28m20s-35m27s (mean 32m48s; median 33m10s).

Per-run output format counts:

| Update run | All text | All Clash | All sing-box | Light text | Light Clash | Light sing-box |
|---|---:|---:|---:|---:|---:|---:|
| `50596723344` | 2,000 | 2,000 | 1,998 | 105 | 105 | 105 |
| `50602142278` | 2,000 | 2,000 | 1,973 | 126 | 126 | 126 |
| `50607839058` | 2,000 | 2,000 | 1,981 | 121 | 121 | 121 |
| `50613635437` | 2,000 | 2,000 | 1,938 | 134 | 134 | 134 |
| `50619392582` | 2,000 | 2,000 | 1,954 | 142 | 141 | 142 |

All five update runs completed successfully. Their output-preparation steps ran the Base64 mirror check, JSON/count checks, sing-box validation, Clash structural validation, and Mihomo validation. The current snapshot at `d840fc9...` is the output of the last successful run, `50619392582`.

### 13.6 Current learning-data and speed-model baseline

Live files at `main` HEAD:

| File | Current observations |
|---|---|
| `subscriptions/light-history.json` | Version 2; 10,000 candidate records. Summed `checks`: 99,161; summed `passes`: 54,427. The arithmetic remainder is 44,734 non-pass checks; it is **not** a reliable V2 failure label because this aggregate format cannot distinguish the required outcome states or test-target failures. |
| `subscriptions/light-candidate-ledger.json` | 1,996 entries; rows contain `config_id` and `validated_at`. |
| `subscriptions/light-training.jsonl` | Existing speed-training rows use schema version 3 and feature extraction version 4. A sampled row contains candidate fingerprint, observation/run identifiers, structural features, throughput/duration, and successful strict/transfer/stream labels. |
| `subscriptions/light-training-stats.json` | Schema version 3, feature extraction version 4; 15,154 speed samples, 206 new samples, 4,487 unique candidates, 71 runs; `speed_model_ready=true`; retention 259,200 seconds. |

The historical throughput predictor was model version 5, a 61-feature regression model whose target was `log(stream_throughput_kbps)`. The reader/training path accepted rows with strict, transfer, and stream all passing; it was not a complete negative-outcome dataset. The five sanitized model-evaluation artifacts reported acceptance in every run:

| Update run | Relative MAE improvement vs training-median baseline | Top-20% speed lift | Train / holdout rows | Speed samples |
|---|---:|---:|---:|---:|
| `50596723344` | 6.23% | 1.353x | 12,651 / 826 | 15,417 |
| `50602142278` | 5.67% | 1.378x | 12,492 / 827 | 15,381 |
| `50607839058` | 6.45% | 1.402x | 12,375 / 837 | 15,341 |
| `50613635437` | 2.96% | 1.387x | 12,311 / 846 | 15,288 |
| `50619392582` | 5.16% | 1.463x | 12,277 / 858 | 15,216 |

The 72-hour ranking counters in run summaries (15,216-15,417 measurements) differ from the current `light-training-stats.json` count (15,154); they are different report snapshots/definitions and must not be substituted for one another. The speed model is a baseline to preserve, not a proposal to replace.

### 13.7 Phase 0 findings and acceptance status

**Completed in this audit:**

- Re-verified live `main`, created `test` from the exact live main SHA, and re-verified both refs.
- Read current workflows, collection/build/export/publish entry points, publication tests, and CI trigger filters.
- Enumerated all eight current subscription outputs, URLs, formats, cadence, current output counts, protocol diversity, and README consumer notes.
- Documented actual current per-subscription and shared gates/fallbacks without changing them.
- Collected a five-run production baseline with run IDs, time window, denominators, stage counters, output counts, model metrics, duration, source/host/IP diversity, and API budget observations.
- Verified both current Base64 outputs exactly match their plain-text counterparts after the existing newline normalization.
- Confirmed the last completed update run successfully validated and published the current live outputs.

**Not complete / remaining acceptance work:**

- A local working-tree status and full local diff cannot be reported because a local clone was unavailable and DNS resolution for GitHub failed. No claim of a clean local worktree is made.
- Existing contract tests were inventoried (`test_publication_gate.py`, Clash structural tests, generated-publisher tests, and Light-state-only publisher tests), but this audit did not execute them locally or add dedicated golden fixtures for representative live consumer outputs on `test`.
- Source-code CI is green at `55c01ed...`; it is not a fresh CI run on `d840fc9...` because the intervening commits are subscription/state-only and the CI push path filter excludes `subscriptions/**`. The successful update run independently ran the production output validators against the current snapshot.

**Phase 0 status: baseline and gate documentation captured; formal acceptance remains pending the reproducible golden/contract test run on `test` and a verified local worktree/diff.** No production behavior changed.

### 13.8 Next action after Phase 0 acceptance

1. Obtain a network-accessible local checkout (or an equivalent CI-capable workspace) of the verified `test` branch. Record `git status --short`, `git diff`, `git diff --cached`, recent commits, and the exact `test` HEAD before editing.
2. Add/complete golden consumer-contract fixtures for the eight existing outputs and run the existing publication/validator tests plus the full CI-equivalent suite on `test`. Do not edit `main` and do not open a PR.
3. Close Phase 0 only after those checks are recorded. Then begin Phase 1, Observation Data Architecture V2, as a separate versioned schema/storage path. Keep the v3 speed-training schema and v5 speed model operational through a success-only compatibility adapter.
4. For V2, preserve all five outcomes (`pass`, `fail`, `not_tested`, `unknown`, `target_unavailable`), stage-level provenance and failure taxonomy, privacy-safe keyed candidate identity, explicit target health, retention/deduplication/volume controls, redaction tests, and the existing speed-model adapter. Do not write raw proxy URIs/credentials or user traffic.

### 13.10 Subsequent test-branch snapshot and divergence check

A later independent commit appeared on test after the fast-forward described in Section 13.9. It was inspected before this handoff write and preserved.

| Item | Verified state immediately before handoff write |
|---|---|
| main HEAD | a9a337df3349843df5a62de34423d06e0cc7a54e |
| test HEAD | 69978fff18a7d37c50f45140251aec1df8a2d842 |
| test commit parent | d840fc9f7fe964e97c286e1f0b2c155d07bff77a |
| test commit timestamp/message | 2026-12-20T13:12:21Z; "Update subscriptions and validation state" |
| test commit changed paths | 13 files, all under subscriptions/; no source, scripts, workflow, or handoff file changed |
| main/test relationship | Diverged from common parent d840fc9...; one unique commit on each side |
| test push workflow | Sign commits run 50629645702 completed success; this is not functional CI |
| handoff path | Absent from both main and test before this commit |

The test-only commit changed subscription and learning-state snapshots. It is retained as existing branch work; it was not overwritten, reset, cherry-picked, or merged with the sibling main snapshot. The current handoff write is based directly on this test HEAD using an expected-SHA lease. The branch divergence is intentional history to preserve and must be reconciled deliberately before any future code integration; do not assume test equals main.

No Update Configs workflow run or functional CI run was associated with test commit 69978fff... in the inspected run data. The successful Sign commits run is not evidence that subscription validators or functional tests passed. No source-code change was made by this snapshot commit. The master baseline for production behavior remains the independently verified main snapshot and run 50625371057 documented in Section 13.9.



### 13.11 Live Phase 0 re-audit — 2026-12-20

This section records the next session's live verification. It supersedes earlier branch/CI status snapshots where the live refs have advanced, but it does not change Phase 0 acceptance or production behavior.

**Live refs and divergence:**

| Item | Verified state |
|---|---|
| Repository default branch | `main` |
| `main` HEAD | `a9a337df3349843df5a62de34423d06e0cc7a54e` |
| `test` HEAD before this audit update | `c1e0750060eafc1de18a0fbe08bacf8a4aa9897b` |
| Canonical handoff blob on `test` | `6e09d5bb970dde89aceb544410d3d022196806ee` |
| Merge base | `d840fc9f7fe964e97c286e1f0b2c155d07bff77a` |
| Relationship | Diverged: `test` has two unique commits (`69978fff...` and this handoff commit); `main` has one unique subscription snapshot commit (`a9a337d...`). |
| Changed paths | The same 13 paths under `subscriptions/*` differ between the branch snapshots; the handoff is an additional file on `test` only. |
| Handoff on `main` | Confirmed absent (GitHub contents API returned 404). |

No branch was reset, force-updated, cherry-picked, or merged. The two subscription snapshots remain intentionally unreconciled.

**Branch protection:** the repository has one active ruleset, `Protect main`, scoped to `~DEFAULT_BRANCH`. Its enforced rules are deletion protection and non-fast-forward protection. The `test` branch is outside this ruleset. Direct branch-protection endpoint reads returned 403 for this connector, but the repository ruleset endpoint was readable and confirmed the scope above.

**Actions and CI:**

- Latest routine `Update Configs` run remains `50625371057`, on `main`, completed successfully. Its Collect & Validate, Cleanup Caches, and Complete Update Configs Status jobs all succeeded; output preparation and publishing succeeded; Light state-only publishing was skipped. The resulting production snapshot is `a9a337df...`, whose commit status is `Update Configs: success`.
- Its latest output counts remain All = 2,000 and Light = 122. The Light minimum publication threshold is 50; 200 is the selection limit/target. The run's sanitized evaluation accepted the then-current 61-feature throughput predictor, reporting 4.8193% relative MAE improvement and 1.4453x top-20% lift. Full run metrics and artifacts remain in Section 13.9.
- The most recent source-code CI run located is CI run `50549638076`, successful on `55c01ed...`. Comparing `55c01ed...` to `d840fc9...` shows 14 intervening commits whose changed paths are exclusively under `subscriptions/*`; no source, script, or workflow paths changed in that range.
- The current CI workflow `.github/workflows/validate.yml` runs on pushes to `main` only, with source/script/workflow path filters; pull requests use the same path filters. It also declares `workflow_dispatch`. No workflow-dispatch action is available through the current GitHub connector, so a fresh CI-equivalent run on `test` could not be initiated in this session.
- The current `test` handoff commit `c1e07500...` has only the Sign commits run `50630077157`, completed successfully. The signing job's actual sign-and-push step was skipped because the commit was already signed. This is not functional CI. The earlier Sign commits run for `c444cfd...` was cancelled; the current branch points to the verified signed commit `c1e07500...`.

**Publication contract re-verification:**

The current implementation still does not meet the desired independent-publication behavior:

1. `prepare_published_outputs.py` requires both `all.txt` and `light.txt`, validates both minimum/maximum counts, both Base64 mirrors, and both sing-box outputs in one invocation. Its publication manifest always requires six core files covering both subscriptions: All/Light text, Base64, and sing-box. A failure in either subscription can therefore block publication of the other subscription's six-file core group.
2. Clash validation is separately optional, but the current manifest selects or skips `all-clash.yaml` and `light-clash.yaml` together. When either Clash validation path fails, both previous Clash outputs are retained.
3. `publish_common.py` publishes the selected core output set and optional state files in one generated-publication commit. If output preparation fails after Light building, the workflow may publish Light learning-state files separately; that state-only path does not publish subscription outputs.
4. The Update Configs workflow is sequential: discovery, collection/transport, Light build, generation, combined preparation, and publication. A hard failure in an earlier stage may prevent later output generation/publication.
5. Existing publication tests use synthetic configs and mocked sing-box/Mihomo validators. The generated-publisher tests use temporary Git repositories and synthetic content. No dedicated checked-in golden consumer-contract fixtures for the eight live subscription formats were found in the current tracked tree.

These are audit findings, not authorization to change production behavior or thresholds before Phase 0 acceptance.

**Local checkout and test limitation:**

- No local Git checkout or `.git` directory is present in the available runtime. The mounted files are handoff/audit documents and workflow artifacts, not a repository worktree.
- `git ls-remote https://github.com/rekt0ro/ProxyRift.git` failed because this runtime cannot resolve `github.com`.
- Consequently, no current local branch, `git status`, staged/unstaged diff, or local test result can honestly be reported. Do not describe the worktree as clean.
- The publication gate's existing Python test contains 13 synthetic test methods, but it was inspected, not executed. The full CI suite and consumer golden fixtures remain unrun/unadded.

**Phase 0 remains IN PROGRESS; acceptance is NOT passed.** No source, workflow, subscription, threshold, model, or production behavior was changed in this audit. `main` remained untouched. The next required action is to obtain a network-accessible checkout of the exact current `test` HEAD or an equivalent CI-capable workspace, record full Git status/diffs, add sanitized golden fixtures for all eight existing outputs, and execute the existing publication/validator tests plus the full CI-equivalent suite. Only then may Phase 0 be closed and Phase 1 begin.

### 13.12 External hourly refresh scheduler — operator clarification

The existing `.github/workflows/update.yml` explicitly documents that an external scheduler, `cron-job.org`, triggers its `workflow_dispatch` event. The user has confirmed that this scheduler dispatches the routine Update Configs workflow every one hour.

Operational interpretation:

- The hourly refresh is automatic and externally scheduled. Do not ask the user to dispatch it manually, approve each hourly run, or reconfirm the one-hour cadence in future sessions.
- Routine refreshes are content refreshes, not engine/model/selection-policy releases. Do not require every hourly snapshot to outperform the previous snapshot.
- For each audit/session, inspect GitHub Actions history for the latest `Update Configs` run, its event, branch, head SHA, conclusion, job steps, artifacts, output counts, and publication result. Treat `workflow_dispatch` runs from the external scheduler as normal routine operations.
- The scheduler configuration itself is external to this repository. Do not claim to have inspected or modified the cron-job.org account/configuration unless separate authorized access is actually available.
- Existing scheduled production refreshes may create subscription/state-only commits on `main`. These are automation-owned production snapshots, not permission to edit application code or workflows directly on `main`. Development changes remain on `test`.
- Do not copy, cherry-pick, or merge hourly subscription snapshots between `main` and `test` merely to make the branch heads match. Compare their changed paths and preserve each branch's independent work.

This clarification records the user's explicit confirmation of the external one-hour cadence. It does not change the workflow, its schedule, publication policy, or any production behavior.

### 13.13 Live Phase 0 continuation attempt — 2026-12-20

This section records a fresh continuation attempt after the hourly scheduler clarification. It updates live refs and execution limitations; it does not change Phase 0 acceptance or production behavior.

**Live branch state:**

| Item | Verified state |
|---|---|
| `main` HEAD | `a9a337df3349843df5a62de34423d06e0cc7a54e` |
| `test` HEAD before this handoff update | `07d899739671879ce0c1e88b2e76d57324510209` |
| `test` parent | `8a8d5b4fb002a0d0c2a091847cd98c5fa3954c92` |
| `test` commit message | `Document hourly cron-job.org refresh schedule` |
| Commit signature | GitHub reports GPG verification valid. |
| Merge base | `d840fc9f7fe964e97c286e1f0b2c155d07bff77a` |
| Relationship | Diverged: `test` ahead by four commits and behind by one relative to `main`. |
| Unique `test` commits | `69978fff...`, `c1e07500...`, `8a8d5b4f...`, `07d89973...` |
| Unique `main` commit | `a9a337df...`, the routine subscription/validation-state snapshot. |
| Differing paths | The 13 subscription/state files under `subscriptions/*`, plus the canonical handoff which exists only on `test`. |
| Handoff on `main` | Confirmed absent. |

The most recent Sign commits run is `50630938517` for `07d89973...`; it completed successfully. Its `Sign and push commit` step was skipped because the commit was already signed. This is signing verification, not functional CI. Earlier signing attempts for the preceding handoff commits were cancelled and do not indicate functional test failures.

**Latest routine refresh:**

The latest `Update Configs` workflow run visible in Actions history remains `50625371057`, triggered by `workflow_dispatch` on `main`, completed successfully. Its production snapshot remains `a9a337df...`; Collect & Validate, Cleanup Caches, and Complete Update Configs Status succeeded; output preparation and publishing succeeded; Light state-only publishing was skipped. No newer hourly Update Configs run was present in the Actions history inspected at 2026-12-20 13:26 UTC. Continue to treat the hourly cron-job.org dispatch as automatic and inspect the actual latest run at each session; do not ask the user to dispatch or reconfirm it.

**Checkout and test execution attempt:**

- Re-checked available runtime paths. No ProxyRift repository clone or `.git` directory is present; only handoff documents and previously downloaded workflow artifacts are mounted.
- Retried `git ls-remote https://github.com/rekt0ro/ProxyRift.git refs/heads/main refs/heads/test`. It failed with `Could not resolve host: github.com`.
- A source archive could not be obtained in this runtime either. Therefore the exact local branch/worktree status, staged and unstaged diffs, and local test outcomes remain unavailable. No claim of a clean worktree is made.
- The GitHub connector can read files, refs, commits, rulesets, Actions runs, jobs, and artifacts, but does not expose a workflow-dispatch operation in this session. Although `.github/workflows/validate.yml` declares `workflow_dispatch`, a fresh CI-equivalent run on `test` could not be started through the available connection.
- No golden fixtures were added and no tests are claimed as executed. This avoids committing unexecuted changes while the repository workspace and test execution path are unavailable.

**Acceptance state:** Phase 0 remains IN PROGRESS / NOT ACCEPTED. Existing output contracts and current shared-gate behavior remain documented in Sections 13.3–13.4 and 13.11. The remaining blockers are unchanged: obtain an executable checkout or CI-capable workspace at the verified `test` HEAD; capture Git status and full diffs; add sanitized golden consumer-contract fixtures for the eight existing output formats; run the publication/validator tests and full CI-equivalent suite; record real results. No source, workflow, subscription, threshold, model, or production behavior was changed in this continuation. `main` remained untouched.

### 13.14 Repeated connectivity and code-equivalence verification — 2026-12-20

A second attempt was made after the prior session reported repository connectivity failure.

**Fresh refs and commit:**

| Item | Verified state |
|---|---|
| `main` HEAD | `a9a337df3349843df5a62de34423d06e0cc7a54e` |
| `test` HEAD before this handoff update | `9e0f94e62bf75dda5e0b720351dacbf93469c651` |
| `test` tip parent | `07d899739671879ce0c1e88b2e76d57324510209` |
| Tip signature | GitHub commit API reports `verified=true`, reason `valid`. |
| Latest Sign commits run | `50631208844`, completed successfully for `9e0f94e...`; the actual signing step was skipped because the commit was already signed. |
| Branch relationship | `test` ahead by five commits and behind by one from common base `d840fc9...`. |
| Differing paths | Canonical handoff plus 13 `subscriptions/*` snapshot files. |
| Handoff on `main` | Confirmed absent (contents API 404). |

No refs were reset or merged. No subscription snapshots were copied between branches.

**Source-code equivalence to the latest successful CI baseline:**

Compared `55c01edab4cf02c1373b0956e7d22c98e478cd75` (successful CI run `50549638076`) with current `test` tip `9e0f94e...`:

- Compare result: `ahead`, 19 commits, 0 behind.
- The complete changed-path set consists only of `ProxyRift_Roadmap_and_Handoff.md` and the 13 files under `subscriptions/*`.
- No `src/**`, `scripts/**`, `Cargo.toml`, `Cargo.lock`, or `.github/workflows/**` path changed since that CI-green commit.
- Therefore the application/source/workflow code at current `test` is unchanged from the code tree that passed CI run `50549638076`. This is a verified code-equivalence argument, not a claim that CI ran on current `test` HEAD.

The prior CI run `50549638076` completed successfully on `55c01ed...` at 2026-12-19 22:45:33–22:48:20 UTC. The separate CodeQL run is not used as a substitute for CI.

**Repeated runtime connectivity test:**

At 2026-12-20 13:29 UTC, in the container runtime:

- `getent ahostsv4 github.com` returned no address.
- `getent ahostsv4 api.github.com` returned no address.
- `curl -I https://api.github.com/repos/rekt0ro/ProxyRift` failed with `Could not resolve host: api.github.com`.
- `git ls-remote https://github.com/rekt0ro/ProxyRift.git refs/heads/main refs/heads/test` failed with `Could not resolve host: github.com`.
- No `.git` directory or repository clone is mounted under `/mnt/data`; only audit documents and workflow artifacts are present.

The GitHub connector can inspect remote Git objects and workflow records but is read-only for workflow dispatch in this session. The CI workflow declares `workflow_dispatch`, but no dispatch operation is exposed. The most recent Update Configs run visible in Actions remains `50625371057`, successful on `main`; no newer hourly refresh run was listed at the time of this check. The external one-hour cron-job.org schedule remains automatic, as recorded in Section 13.12.

**Phase 0 acceptance remains pending.** The current source code has a recent successful CI-equivalent baseline by exact changed-path comparison, but this does not add the missing sanitized golden consumer-contract fixtures or provide an exact current worktree status. No local tests were executed in this attempt; no golden fixture was added; no production code, workflow, output, threshold, or model was changed. Do not mark Phase 0 complete until a checkout/CI-capable workspace is available and the remaining acceptance evidence is produced.

### 13.15 Renewed Phase 0 audit — GitHub connector access restored, local checkout still unavailable — 2026-12-20

A fresh continuation attempt was made. GitHub API access through the connected GitHub integration is currently working, allowing read-only inspection of refs, commits, files, comparisons, and Actions. This does **not** mean the shell/runtime has network access or a usable local checkout.

**Live refs and handoff ownership:**

| Item | Verified state |
|---|---|
| `main` HEAD | `a9a337df3349843df5a62de34423d06e0cc7a54e` |
| `test` HEAD before this handoff update | `f02cb56f2c8ebe3f300600e6e6f1e2fbbedb83a7` |
| Current `test` tip signature | GitHub commit API reports `verified=true`, reason `valid`. |
| Current handoff blob before this update | `a6bd769ad7615bf4effeadecb556c0a3c454581e` |
| `main` vs `test` | Diverged: `test` ahead by 6 and behind by 1; merge base `d840fc9f7fe964e97c286e1f0b2c155d07bff77a`. |
| Changed paths | The handoff plus 13 paths under `subscriptions/*`; no `src/**`, `scripts/**`, Cargo manifest/lock, or workflow path is present. |
| Handoff on `main` | Confirmed absent: GitHub contents API returned 404 for this exact path on `main`. |

No branch was reset, force-updated, cherry-picked, merged, or reconciled. The 13 subscription/state snapshot paths remain independently owned by their respective branch histories.

**Current test commit and workflow evidence:**

- Commit `f02cb56f2c8ebe3f300600e6e6f1e2fbbedb83a7` changes only `ProxyRift_Roadmap_and_Handoff.md` (45 additions, 1 deletion).
- Sign commits run `50631707389` for that exact SHA completed successfully. Its job succeeded; the sign-and-push step was skipped because the commit was already signed. GitHub independently reports the commit signature as valid.
- This is not a functional CI run. No functional CI run was observed for the current `test` HEAD.
- Comparing the successful CI baseline `55c01edab4cf02c1373b0956e7d22c98e478cd75` (run `50549638076`) with current `test` returned 20 commits ahead, 0 behind. The entire changed-path set remains the handoff plus the same 13 `subscriptions/*` snapshot/state files. Therefore application, scripts, manifests, lockfile, and workflow code remain path-equivalent to that CI-green baseline. This is code-equivalence evidence only; it is not a claim that CI executed on current `test`.

**Latest automatic hourly refresh at the latest Actions observation:**

- Latest `Update Configs` run: `50631504244`, event `workflow_dispatch`, branch `main`, head `a9a337df3349843df5a62de34423d06e0cc7a54e`.
- Its observed status was `in_progress`. Job `Collect & Validate` had completed setup, checkout, environment preparation, and GitHub source discovery successfully; `Collect & transport-test configs` was still in progress. Light build, generation, output preparation, publication, and state persistence had not yet run. No success/failure or new output count is inferred.
- Previous completed routine run `50625371057` remains `success`; its recorded outputs were All=2,000 and Light=122. This previous result is not substituted for the currently running refresh.
- The hourly dispatch remains automatic via the user's confirmed cron-job.org schedule. No manual dispatch was requested or performed.

**Local execution limitation re-tested:**

- `getent ahostsv4 github.com` and `getent ahostsv4 api.github.com` returned no addresses.
- `curl -I https://api.github.com/repos/rekt0ro/ProxyRift` failed with curl exit 6, `Could not resolve host: api.github.com`.
- No `.git` directory was found under `/mnt/data`, `/workspace`, `/workspaces`, or `/root`.
- Consequently, no local branch/worktree status, staged or unstaged diff, repository test command, golden fixture generation, or full CI-equivalent suite could be run. Do not describe the worktree as clean or tests as passing.

**Acceptance state:** Phase 0 remains IN PROGRESS / NOT ACCEPTED. The GitHub connector restores read-only repository and Actions audit capability, but does not provide a writable local checkout or a way to dispatch the validation workflow for the current `test` SHA. Remaining acceptance items are unchanged: obtain a real checkout or CI-capable workspace, inspect its exact status and diffs, create sanitized golden consumer-contract fixtures for the eight existing outputs, run the publication/validator tests and full CI-equivalent suite, and record exact results. No source, workflow, threshold, model, subscription, or production behavior was changed in this attempt. Phase 1 remains NOT STARTED; do not begin it.


## 14. Mandatory handoff continuity, branch ownership, and phase verification

This section is an operational rule for every future chat, agent, or contributor working on ProxyRift. It overrides any stale "next action" wording in an older handoff snapshot.

### 14.1 Canonical location and branch restriction

1. The sole canonical project handoff is `docs/ProxyRift_Roadmap_and_Handoff.md` on branch `test`.
2. Read and update it on `test` only. Keep the whole `docs/` directory and this file out of `main`; never create either on `main`, copy either to `main`, or cherry-pick or merge a handoff-only commit to `main`.
3. All implementation and workflow changes are developed on `test`. No roadmap changes may be promoted to `main` before **each of Phase 0, Phase 1, Phase 2, Phase 3, Phase 4, Phase 5, Phase 6, Phase 7, and Phase 8 has individually passed its complete acceptance gate**, and the final Phase 8 report is recorded. Do not run production Update Configs against code from `test` before that point.
4. Routine scheduled Update Configs runs on `main` may continue against the already-deployed `main` implementation while the roadmap is in progress. Their output/state-only commits are normal refreshes and must be preserved; they do not authorize deployment of `test` code.
5. After all nine phase gates pass, perform a controlled promotion of reviewed implementation/workflow changes only. Re-inspect the then-current main/test divergence and every unique commit/path. Preserve the latest production-generated `subscriptions/*` snapshots; do not overwrite or replace them with test-branch snapshots. Exclude the entire `docs/` directory, including `docs/ProxyRift_Roadmap_and_Handoff.md`, from all promotion commits. Respect current main branch protection; never force-push, disable protections, or use an unreviewed blanket merge.
6. Verify functional CI on the exact promoted `main` SHA. Only after it passes, run/allow production Update Configs on `main` with the promoted implementation and verify the run conclusion, artifacts, output gates, and resulting subscription snapshot. If a gate fails, retain that subscription's own last-known-good output; do not rerun with relaxed thresholds.
7. The handoff and its `docs/` directory are intentionally temporary and test-only. Keep them on `test` throughout Phases 0–8 and all required verification. Only after all nine phase gates have individually passed and the final Phase 8 report is recorded may the handoff be deleted from `test`; remove `docs/` as part of that cleanup if it is empty. Neither the file nor the directory may ever be moved to `main`.

### 14.2 Mandatory start-of-session procedure

At the start of every new chat/session, before editing code or interpreting the next task:

1. Fetch `docs/ProxyRift_Roadmap_and_Handoff.md` from `test` and read it in full, including the latest continuity update.
2. Re-check the live repository: main and test HEAD SHAs, current branch, latest commits, working-tree status, staged and unstaged diffs, tags/releases where relevant, branch protection/rulesets, and relevant Actions/CI runs.
3. Confirm that the active work branch is test. If using a local worktree, record git status --short, git diff, git diff --cached, and the recent commit log. If no local worktree is available, state that explicitly; do not claim a clean tree.
4. Re-verify every phase marked complete in this document against the actual code, tests, commit SHA, CI run IDs/results, and any required artifacts. A previous assistant's assertion or a checkbox alone is not proof.
5. If any earlier acceptance gate no longer passes, its evidence is stale, or a regression is found, reopen that phase and resolve it before progressing to a dependent phase.
6. Continue the first phase whose acceptance gate is not yet fully verified. Never skip an incomplete phase because the previous chat ended or because later implementation appears attractive.

### 14.3 Mandatory end-of-phase update

At the end of each phase, update this same file on test before declaring the phase complete or moving to the next phase. Include:

- Phase status and a checklist mapping every acceptance criterion to concrete evidence.
- Exact test HEAD / implementation commit SHA(s), changed files, and whether main remained untouched.
- Test commands, test counts, pass/fail results, fixtures, and any skipped tests with reasons.
- Relevant GitHub Actions/CI run IDs, commit SHAs, final conclusions, and links or artifact identifiers.
- Before/after metrics with definitions, denominators, observation windows, measurement vantage, and uncertainty where relevant. Keep routine refresh metrics separate from engine/model/selection-policy release metrics.
- Compatibility, security/privacy review, known risks, rollback/fallback state, and unresolved acceptance items.
- The next phase/action, including any dependency that must be satisfied first.

After updating the file, fetch it back from `test`, verify the full content and commit SHA, and confirm that both `docs/` and the handoff are absent from `main`. Do not call a phase complete until its acceptance gate is demonstrably satisfied. If a phase is incomplete, record the remaining work and resume it in the next session.

### 14.4 Current phase gate state

- Phase 0 — COMPLETE / acceptance passed on 2026-12-20, subject to final release-time re-verification. Section 13.16 contains the baseline, golden consumer-contract, and exact-SHA CI evidence.
- Phase 1 — COMPLETE / ACCEPTED on 2026-12-21. Section 14.12 is authoritative. Observation V2 schema/storage, HMAC identities, five distinct outcomes, privacy/data-quality checks, runtime stage recording, and the success-only backward-compatible historical-speed adapter were accepted. This acceptance does not prove that the production HMAC secret is provisioned or authorize production activation.
- Phase 2 — COMPLETE / ACCEPTED on 2026-12-21 for its controlled implementation and regression-acceptance scope. Section 14.15 is authoritative. The acceptance covers target-health quorum, typed per-attempt evidence, bounded concurrency/retry/resource behavior, supported transport-specific probes, and controlled repeatability/failure-classification fixtures. It is not a production-population benchmark and does not authorize deployment.
- Phase 3 — COMPLETE / ACCEPTED on 2026-12-22. Section 14.26 is authoritative. The existing Light selection minimum is 50; 200 is a target/cap, not an acceptance floor. The source-discovery, lifecycle, attribution, and measured-yield evidence met the master Phase 3 gate.
- Phase 4 — IN PROGRESS / acceptance NOT passed. The ML Intelligence V2 evaluator and opt-in same-branch Observation V2 capture run on test in shadow-only mode. The live corpus contains signed positive and negative observations, but classifier/regressor/stability splits and independent holdout coverage remain insufficient. Sections 14.35–14.36 contain the latest Phase 4 engineering, runtime, and retention evidence. No ML output may influence candidate ranking, eligibility, quotas, validation, or publication.
- Phase 5 — NOT STARTED. It remains gated on formal Phase 4 acceptance. Do not begin adaptive selection implementation or benchmark work before that gate passes.
- Phase 6 — IN PROGRESS / acceptance NOT passed, narrowed to GitHub-hosted runner-placement attribution only. The original independent regional operator/ISP design, operator enrollment, remote client, intake, and separate local/remote store are cancelled as incompatible with the GitHub-hosted-only constraint. The replacement and its exact implementation evidence are recorded in Section 14.39. No consumer-region or ISP claim is authorized.
- Phases 7–8 — NOT STARTED. Follow the dependencies and acceptance gates in Sections 4–5.
- The all-phases deployment freeze remains ACTIVE. All nine phase gates (0–8) must independently pass and the final Phase 8 report must be recorded before any roadmap implementation or workflow change is promoted to main. Routine main subscription/state refreshes remain production operations and do not count as promotion.

### 14.5 Final cleanup rule

After Phase 8 is independently verified complete, update this handoff one final time on `test` with the final commit, tests/CI, scorecard, risks, and rollback status. Then delete `docs/ProxyRift_Roadmap_and_Handoff.md` and the now-empty `docs/` directory from branch `test`, in a separate clearly identified cleanup commit. Verify that both are absent from `test` and `main`. Do not delete them earlier, and do not retain or publish either on `main`.


### 14.6 Routine hourly scheduler rule

The existing Update Configs workflow is dispatched automatically by the external `cron-job.org` scheduler every hour, as confirmed by the user. Do not ask the user to manually trigger or reconfirm routine hourly refreshes. At each session, inspect the latest GitHub Actions `Update Configs` workflow_dispatch run and report its actual status/result. Treat subscription/state-only commits produced by the existing scheduled workflow on `main` as normal production automation; never use that as permission to edit code or workflows on `main`. The external cron-job.org configuration is not stored in this repository, and must not be claimed as inspected or modified without authorized external access.


### 13.16 Phase 0 acceptance evidence — CI-capable workspace, golden fixtures, and seventh hourly refresh — 2026-12-20

This section supersedes stale execution limitations in Sections 13.11–13.15 where the current GitHub Actions CI-capable workspace has now satisfied the remaining Phase 0 test requirements. It does not claim that a local shell checkout became available.

**Live repository state at acceptance:**

| Item | Verified state |
|---|---|
| test HEAD used for full CI | 2ad730d8020403fe24c78d3ec09b8b1361bae901 |
| test signature | GitHub reports verified=true, reason valid. |
| Full functional CI | Run 50634205297, event push, branch test, exact head SHA above, completed success at 2026-12-20 13:59:03 UTC. |
| Signing workflow | Run 50634205170, same SHA, completed success at 2026-12-20 13:58:30 UTC. |
| main HEAD after the hourly refresh | 54afaa9a8a0b4094a0fcc09d64a664131d0f590f, the automation-produced Update subscriptions and validation state commit at 14:04:07 UTC. |
| main vs test | Diverged: test ahead 11, behind 2, merge base d840fc9f7fe964e97c286e1f0b2c155d07bff77a. |
| Changed path groups in the comparison | CI workflow/policy, golden fixture/verifier files, the handoff on test, and 13 subscription/state snapshot paths. The subscription snapshot differences are preserved independently; they were not copied or reconciled. |
| Handoff on main | Confirmed absent by GitHub contents API (404). |
| Main protection | Active ruleset Protect main (ID 24042978), scoped to ~DEFAULT_BRANCH, with deletion and non-fast-forward protections. test is outside that default-branch ruleset. |

No direct code or workflow edit was made on main. Its new 54afaa9... commit contains only 13 paths under subscriptions/* and was produced by the routine Update Configs workflow. Do not copy this refresh snapshot onto test or merge the branch histories to remove the divergence.

**What was added on test to make validation reproducible:**

- `.github/workflows/validate.yml` now runs the same source/script validation CI on pushes to both `main` and `test`. The pull-request path filters remain aligned. The workflow builds the subscription encoder without a native scoring-runtime installer, runs the golden fixture verifier, validates the expected sing-box and Clash files with the pinned consumer binaries, and checks that the CI worktree is clean after removing generated Python bytecode caches.
- scripts/update/test_ci_trigger_policy.rb was updated to assert the main plus test push policy.
- scripts/update/verify_consumer_contract_fixtures.py runs the real encode_subscriptions binary in a temporary directory, compares each generated file byte-for-byte against the expected golden output, and rejects fixture sources that do not use reserved .invalid hostnames or that contain URI credentials.
- Ten checked-in fixture files provide two synthetic source inputs (All and Light) and eight expected output files: all.txt, all-base64.txt, all-clash.yaml, all-singbox.json, light.txt, light-base64.txt, light-clash.yaml, and light-singbox.json. The fixtures contain no real proxy endpoints, secrets, or user traffic.
- Implementation commits in the validated sequence: 2bca7e70598a3183d0830daa7cfd8f481f26b7c0 (enable CI on test), 69f5cc113619fb0ee28e4f4dbfb28279f37d1936 (add synthetic golden fixtures), ffd769d5033853860eefd835dfc650017436eca1 (build the encoder and run the golden verifier), and 2ad730d8020403fe24c78d3ec09b8b1361bae901 (remove generated Python caches before the final clean-worktree assertion). All four commits are on the test history; the final implementation head is signed and passed CI.

**Exact CI evidence on test HEAD 2ad730d...:**

Run 50634205297 completed successfully. Its validate job completed all required checks:

- Python syntax compilation and six Python unit-test modules covering publication policy, toolchain pinning, and run-summary generation — 65 Python unit tests passed.
- Existing publisher retry, runner network retry, and Light learning-state-only publishing tests all passed.
- Ruby source syntax and Clash validator tests, shell syntax, workflow/action YAML validation, Dependabot policy tests, CI-trigger policy, Update Configs status workflow, Light timeout settings, and pinned core-release checks all passed.
- The retired native scoring runtime was installed before `cargo build --release --bin encode_subscriptions`; the encoder build succeeded. That historical ordering was only needed by the removed native binding.
- python3 scripts/update/verify_consumer_contract_fixtures.py reported: all 8 synthetic consumer-contract golden outputs matched the real encoder byte-for-byte.
- The pinned sing-box validator accepted both golden JSON fixtures and both current published sing-box outputs. The pinned Mihomo validator accepted both golden YAML fixtures, the smoke-test config, and both current published Clash outputs.
- cargo fmt --all -- --check passed.
- cargo test --release --all-targets passed all reported Rust test groups: 335 + 74 + 3 + 0 + 6 + 97 = 515 passed, 0 failed.
- cargo clippy --release --all-targets -- -D warnings passed.
- git diff --check passed.
- The CI clean-worktree step removed only scripts/__pycache__/ and scripts/update/__pycache__/, then ran git status --short, git diff --stat, git diff --cached --stat, and test -z "$(git status --porcelain=v1 --untracked-files=all)". The assertion passed; no modified, staged, or untracked paths remained in the CI checkout.
- Rust registry/build cache-save steps were skipped on cache hits; the legacy x64 restore was skipped by its architecture/cache condition. These were expected skips, not failures.

This is the required equivalent CI-capable workspace at the exact active test HEAD. The local container still has no .git checkout and getent returned no addresses for either github.com or api.github.com; no local-shell branch/worktree status or local tests are claimed. The CI checkout status is separately evidenced above.

**Seventh consecutive routine hourly refresh — production baseline extension:**

The latest automatic Update Configs run at this audit was:

| Item | Result |
|---|---|
| Run | 50631504244 |
| Event / branch | workflow_dispatch / main |
| Triggering SHA | a9a337df3349843df5a62de34423d06e0cc7a54e |
| Started / completed | 2026-12-20 13:30:29–14:04:58 UTC |
| Final conclusion | success |
| Jobs | Collect & Validate: success; Cleanup Caches: success; Complete Update Configs Status: success |
| Published snapshot commit | 54afaa9a8a0b4094a0fcc09d64a664131d0f590f |

Production run observations (counts retain their distinct units):

- Discovery: 766 repositories returned by 16 GitHub search requests; 1,558 unique source candidates; 351 active sources; 451 sources health-checked; 59,905 configs before the 30,000 collection cap.
- Collection/transport: 15,766 reachable configs out of 30,000 under the run's transport test; 15,767 unique HTTP-handshake probe identities; 3,854 candidate configs passed the HTTP handshake.
- Light: 4,588 candidates entered the Light pipeline; 365 HTTP prechecks; 277/365 passed the 1 MiB stability stage; 193/237 passed the 9 MiB sustained stage. Freshness policy selected 115 configs from the 200 selection target. The output passed the existing minimum of 50; no threshold was changed.
- All: 2,000 configs published, with 1,738 hosts and 628 IP networks in the collection summary. These are central-runner diversity measures, not country/ISP reachability evidence.
- Output formats: All text 2,000; All Clash 2,000; All sing-box 1,993 (7 unsupported mappings omitted); Light text 115; Light Clash 115; Light sing-box 115. The Base64 mirror, count-manifest, sing-box, Clash structural, and Mihomo gates passed.
- The seven omitted All sing-box configs were identified as one Hysteria2 certificate-pin mapping unsupported by the validator backend and six XHTTP configs unsupported by the standard sing-box build. Light had no sing-box omissions; both Clash exports had no omissions.
- Light protocol distribution: Hysteria2 2, Shadowsocks 28, Trojan 4, VLESS 60, VMess 21. Backends: fallback 53, sing-box 62. Seventy-two fresh families were recorded.
- Existing speed model remained ready: 193 new observations, 15,051 retained 72-hour observations, 71 runs, 4,455 candidate identities. No model or training schema was replaced.

Across the seven consecutive hourly runs 50596723344, 50602142278, 50607839058, 50613635437, 50619392582, 50625371057, and 50631504244, All remained at 2,000 and Light counts were 105, 126, 121, 134, 142, 122, and 115 respectively (mean 123.6; median 122). The latest Light count was lower than the selection target but remained safely above the pre-existing minimum. This is a routine refresh result, not a model/selection-policy release and not evidence that every hour must outperform the prior snapshot.

Artifacts for run 50631504244: throughput-model evaluation 17369940838; compatibility rejections 17369821247; Light validation report 17369258897. The run's generated publication commit changed only the 13 expected `subscriptions/*` snapshot/state paths on `main`.

**Phase 0 acceptance checklist:**

| Acceptance criterion | Evidence | Result |
|---|---|---|
| Live repository/branch state, recent commits, branch protection, and ownership reviewed | Live refs, commit history, ruleset 24042978, main/test compare above | PASS |
| Existing subscription contracts, paths, formats, thresholds, gates, coupling, and fallbacks documented | Sections 13.3–13.4; no output contract change | PASS |
| Multi-run baseline has explicit denominators, run IDs, time window, and measurement vantage | Section 13.5 plus seven-run extension above; central-runner limitations stated | PASS |
| Eight existing output contracts have reproducible golden tests | Ten credential-free synthetic fixtures; real encoder byte-for-byte checks; actual sing-box/Mihomo validation | PASS |
| Existing publication/validator tests and full CI-equivalent suite run on test | CI 50634205297 on exact SHA 2ad730d...; 65 Python, 515 Rust, Ruby/shell/workflow, publisher, and consumer validators | PASS |
| Exact CI worktree status and diffs recorded | CI checkout clean assertion passed; GitHub commit/branch diffs reviewed; local checkout unavailable and disclosed | PASS using the equivalent CI workspace |
| No production behavior, thresholds, subscription contracts, model, or training path changed | Only CI workflow/policy, test verifier, synthetic fixtures, and handoff changed on test; main changes limited to scheduled snapshot automation | PASS |

**Phase 0 status: COMPLETE / ACCEPTANCE PASSED.** No production behavior or publication policy was changed to obtain this evidence. The known cross-subscription publication coupling and optional Clash pair coupling remain exactly as documented in Section 13.4; addressing them requires a separately scoped implementation phase and tests, not an undocumented Phase 0 adjustment.

**Next phase:** Phase 1 — Observation Data Architecture V2. Start by inspecting the existing `light-history.json`, `light-training.jsonl`, `light-training-stats.json`, candidate ledger, Rust/Python readers and writers, and training compatibility tests at the current test implementation base. Design a separate versioned observation store and adapter before changing production ingestion. Keep all five outcome states distinct, record target unavailability separately from proxy failure, add privacy/redaction tests, and preserve the historical speed-training data path. Phase 1 was NOT started by this acceptance update.



### 14.7 Live Phase 1 continuation audit — 2026-12-20

This section supersedes the older Phase 1 NOT STARTED status in Section 14.4 and records the verified live state after the first Observation V2 hardening change. It does not declare Phase 1 complete and does not authorize activation of observation collection in the scheduled production workflow.

**Live repository state immediately before this handoff-only update:**

| Item | Verified state |
|---|---|
| test source/CI HEAD | 10af811f3484fb43581c93ae393b0e1ebda6d170 |
| test HEAD signature | GitHub reports verified=true, reason=valid. |
| main HEAD | 3510696ba6b645c4cd8644ee36200e9eeb368a5c |
| Merge base | d840fc9f7fe964e97c286e1f0b2c155d07bff77a |
| Divergence | test is 34 commits ahead of main; main is 4 commits ahead of test's merge base. |
| Main-only commits | a9a337df3349843df5a62de34423d06e0cc7a54e; 54afaa9a8a0b4094a0fcc09d64a664131d0f590f; 43db6edb753b1ab1b64d155f3a4b291703f058fc; 3510696ba6b645c4cd8644ee36200e9eeb368a5c. All four are routine Update subscriptions and validation state commits. |
| Main-only changed paths | Exactly 13 paths, all under subscriptions/: all-base64.txt, all-clash.yaml, all-singbox.json, all.txt, light-base64.txt, light-candidate-ledger.json, light-clash.yaml, light-history.json, light-singbox.json, light-training-stats.json, light-training.jsonl, light.txt, source-registry.json. |
| Main protection | Active ruleset Protect main, ID 24042978, scoped to the default branch, with deletion and non-fast-forward protections. test is not protected by this ruleset. |
| Handoff before this update | Blob SHA 0169f17b150f1069449ff5c97c469248e478fdd8 on test; confirmed absent from main by GitHub contents API (404). |
| Local checkout | No local .git checkout is available in this runtime. No local branch, worktree, staged-diff, or unstaged-diff status is claimed. |

Both unique commit ranges and all changed paths were inspected. The four main-only commits modify only the 13 subscription/state snapshot paths listed above. They were not merged, copied, reset, or overwritten. No direct source or workflow changes were made on main. The source change recorded below is on test only; no PR or merge was created.

**Phase 0 status and current publication baseline:**

Phase 0 remains COMPLETE / ACCEPTANCE PASSED as evidenced in Section 13.16. This continuation rechecked the live workflow implementation and extended the routine-refresh evidence; it did not alter the Phase 0 acceptance result or change publication gates.

The actual publication architecture still has the cross-subscription coupling documented in Sections 13.3–13.4. The current prepare step requires the All and Light core text/Base64/sing-box representations together and any All or Light core gate failure blocks the generated publication unit. A Clash/Mihomo validation failure omits both Clash files as a pair while the six core formats may publish, leaving the previous Clash pair in place. The state-only recovery path can persist Light learning state if Light building succeeds but output preparation fails. The shared discovery and collection steps remain upstream dependencies for both subscriptions. No independent per-subscription publication change was made.

Three recent successful main Update Configs workflow_dispatch runs, all on 2026-12-20, extend the baseline:

| Run | Started–completed UTC | All published | Light published / target | Discovery unique candidates | HTTP handshake | 1 MiB stability | 9 MiB sustained | Throughput-model evaluation |
|---|---|---:|---:|---:|---:|---:|---:|---|
| 50631504244 | 13:30:29–14:04:58 | 2,000 | 115 / 200 | 1,558 | 3,854 candidates passed; 15,767 unique probe identities | 277 / 365 | 193 / 237 | MAE 0.584 vs 0.624 baseline; top-20% holdout speed lift 1.45x |
| 50637727752 | 14:30:29–15:07:06 | 2,000 | 122 / 200 | 1,793 | 4,063 candidates passed; 16,744 unique probe identities | 312 / 399 | 216 / 258 | MAE 0.576 vs 0.624 baseline; top-20% holdout speed lift 1.44x |
| 50644151395 | 15:30:29–16:04:34 | 2,000 | 127 / 200 | 1,627 | 3,822 candidates passed; 16,783 unique probe identities | 284 / 369 | 148 / 197 | MAE 0.574 vs 0.626 baseline; top-20% holdout speed lift 1.48x |

The two denominator-bearing Light stages are distinct pipeline populations and must not be combined: the 1 MiB stability denominator is the candidates tested at that stage, while the 9 MiB sustained denominator is the separate subset reaching that stage. The Light selection target remains 200 and the pre-existing minimum publication floor remains 50; no threshold changed. Each run's All output remained at 2,000. These are routine refreshes, not engine/model releases, and no per-hour improvement requirement applies.

Measurement vantage is the central GitHub Actions runner. Discovery counts, host/IP-network diversity, handshake, stability, throughput, and throughput-model evaluation do not establish regional/ISP availability, privacy, anonymity, trustworthiness, or target reachability from other vantage points.

Artifacts remain available for the three refresh runs:
- 50631504244: throughput-model evaluation artifact 17369940838; compatibility rejections 17369821247; Light validation report 17369258897.
- 50637727752: throughput-model evaluation artifact 17372098555; compatibility rejections 17372088623; Light validation report 17372371612.
- 50644151395: throughput-model evaluation artifact 17374377593; compatibility rejections 17374342716; Light validation report 17373719366.

The latest main refresh run 50644151395 published main snapshot HEAD 3510696ba6b645c4cd8644ee36200e9eeb368a5c. The three recent runs all completed successfully. Their artifacts contain the workflow's evaluation, rejection, and validation reports; no raw proxy URI, credential, token, or user traffic was used as a metric or copied into this handoff.

**Phase 1 implementation evidence on test:**

Phase 1 Observation Data Architecture V2 work was already present in the test history before this continuation. The module src/observation_v2.rs is exported from src/lib.rs and implements schema version 2, keyed candidate/source/target fingerprints, HMAC-signed records, append-style JSONL storage, seven-day retention, a 20,000-record cap, a 32 MiB store-size cap, duplicate/collision handling, future-timestamp rejection, and atomic replacement of the JSONL file. It defines separate pass, fail, not_tested, unknown, and target_unavailable outcomes plus stage, target-health, backend, protocol, failure-category, provenance, and measurement fields. Existing tests exercise signature verification, tampering, privacy-safe serialization, state distinctions, retention/deduplication, record limits, and malformed outcomes.

This continuation made the following source change on test:
- a40ffa6e443f38a442a7698b38ce8f09c0e48e93 — Harden Observation V2 key rotation boundaries. Changed only src/observation_v2.rs. HMAC key validation now rejects any whitespace or control character and still requires at least 32 bytes. Added key_scoped_store_path so callers can partition observation files by the HMAC key ID, and added tests for key separation, path handling, and embedded whitespace.
- 10af811f3484fb43581c93ae393b0e1ebda6d170 — Format Observation V2 key rotation changes. Rustfmt-only correction in src/observation_v2.rs. This is the current signed source/CI HEAD.

Both commits report verified signatures. The key-scoped path helper is only a primitive: no production call site currently uses it, so key rotation is not yet integrated into a live writer. The HMAC secret environment variable is PROXYRIFT_OBSERVATION_HMAC_KEY. The current .github/workflows/update.yml does not reference or provision this secret.

**Exact CI and test evidence:**

- Functional CI run 50650476571, run number 2432, event push, branch test, exact HEAD 10af811f3484fb43581c93ae393b0e1ebda6d170, completed success. Validate job 156290720423 completed successfully.
- Signing workflow run 50650476542 on the same HEAD completed success. GitHub commit verification for the HEAD is verified=true, reason=valid.
- Python unit tests covering publication policy, toolchain pinning, and run-summary generation: 65 passed.
- Rust cargo test --release --all-targets passed all reported groups: 363 + 74 + 3 + 0 + 6 + 97 = 543 passed, 0 failed, 0 ignored. One target contains zero tests.
- cargo fmt --all -- --check passed; cargo clippy --release --all-targets -- -D warnings passed; whitespace validation passed.
- Ruby source syntax and Clash validator tests, shell syntax, workflow/action YAML validation, Dependabot checks, CI trigger policy, Update Configs status workflow, Light timeout checks, pinned core checks, publisher retry, runner network retry, and Light learning-state-only publishing tests all passed.
- Native scoring-runtime setup succeeded before building `encode_subscriptions`. The encoder matched all eight synthetic consumer-contract golden outputs; pinned sing-box and Mihomo accepted the golden and current published outputs.
- The clean CI worktree step removed only scripts/__pycache__/ and scripts/update/__pycache__/, then ran git status --short, git log -5, git diff --stat, git diff --cached --stat, and test -z "$(git status --porcelain=v1 --untracked-files=all)". The assertion passed on the exact CI HEAD. This is CI-workspace evidence only; it is not a claim about a local shell checkout.
- Expected non-test skips: the legacy x64 Rust cache restore was skipped by its architecture/cache condition and the Rust registry-cache save was skipped on a cache hit. The Rust test groups report zero ignored tests.
- An earlier CI attempt on the unformatted implementation commit failed at cargo fmt --all -- --check, before Rust tests or Clippy ran. The formatting-only commit was then applied; an intermediate unsigned-commit CI run was cancelled when the signing workflow replaced that commit with the signed HEAD. The final exact-HEAD run 50650476571 passed. Do not count the failed/cancelled attempts as passing test evidence.
- The CI run produced no downloadable artifacts.

**Phase 1 gaps and safety review:**

Phase 1 is IN PROGRESS / ACCEPTANCE NOT PASSED. The existing schema/store tests are not evidence of production ingestion. At that time, `src/main.rs`, `src/bin/polish_light.rs`, and `src/light_training.rs` had no call site for `ObservationKey`, `ObservationInput`, `append_jsonl`, or `observation_v2`. The current Light pipeline still writes its existing positive/eligibility training rows through the legacy training path. The historical speed predictor remained version 5 with 61 input features (53 structural plus 8 speed-history features); this continuation did not change that model, feature vector, training file, or compatibility contract.

Outstanding Phase 1 work:
1. Implement a runtime writer at a stage boundary using observed per-candidate evidence. The current validator often collapses candidate failures into missing metadata or generic errors; do not convert those missing results into proxy Fail without independent target-health evidence. Use Unknown or TargetUnavailable when evidence does not justify a deterministic proxy failure.
2. Provision PROXYRIFT_OBSERVATION_HMAC_KEY as a GitHub Actions secret through an authorized secret-management path. Do not hardcode it, print it, or add it to files. Until it is provisioned and tested, the scheduled Update Configs workflow must not activate observation storage.
3. Use key_scoped_store_path at the actual writer boundary, document rotation/retirement and migration behavior, and test failure handling when a key is absent or rotated. The existing append path has atomic replacement but no demonstrated inter-process locking; add a concurrency safeguard/test or prove single-writer serialization before production use.
4. Expand and validate the failure taxonomy (for example DNS, refused connection, TLS, authentication, protocol mismatch, upstream block, proxy reset, malformed response, rate limiting, target failure, and measurement error) using actual structured validator signals.
5. Add opt-in coarse probe-vantage metadata only; do not add exact IP addresses, coordinates, proxy URIs, credentials, or user traffic.
6. Validate stage transitions, duplicate and future timestamps, incomplete measurements, sample counts, target-health evidence, retention, bounded storage, and concurrent writes.
7. Extend privacy tests to cover runtime logs, telemetry, build artifacts, and the unchanged training pipeline end to end. Existing record-serialization tests alone do not satisfy this.
8. Add a success-only compatibility adapter to the historical speed-training path. Prove training compatibility and prove failed, untested, unknown, or target-unavailable observations cannot become eligible through ranking scores.
9. Populate the store during a small controlled run only after key provisioning, writer tests, redaction tests, and rollback behavior have passed.

No new subscription was added. This continuation changed no subscription outputs, names, paths, formats, schedules, publication locations, selection thresholds, validation gates, production workflow behavior, Light history/training state, or speed-ranking behavior. No raw proxy URI, credential, token, or user traffic was written by the new helper; end-to-end runtime telemetry remains unverified because the writer is not integrated.

Rollback/fallback: the source change is isolated to src/observation_v2.rs on test and is not activated in production. Reverting the two source commits would remove this hardening helper without changing current subscriptions. Keep existing main snapshots and the last-known-good publication behavior untouched. No unresolved production rollback action is required because no runtime activation occurred.

**Next action:** continue Phase 1 on test by extending schema tests for optional coarse vantage metadata and stage-specific failure evidence, then improve validator result reporting so candidate failures can be separated from target failures. Only after that, wire a key-scoped writer and success-only historical-speed adapter behind explicit secret provisioning and a controlled-run gate. Do not start Phase 2 until all Phase 1 acceptance criteria have concrete tests, CI evidence, privacy review, and compatibility proof.

## 14.8 Live continuation audit — 2026-12-20

This section records a fresh live audit after the earlier Phase 1 integration work. It supersedes any older statement in sections 14.5–14.7 that the Observation V2 writer is not connected to the Light build. It does not mark Phase 1 complete.

### Live repository and branch state

- The canonical handoff was fetched from `test` before this update. Previous handoff blob: `c6ad2bbf72cc87d7c44011a8881a760e8f3448db`.
- Live `main` HEAD at update time: `00f7368da23264367551aac6fb66419096b29687`.
- Live `test` HEAD at update time: `6a62e5e586fa08850adacb138fe414a82f94942e`.
- Common ancestor: `d840fc9f7fe964e97c286e1f0b2c155d07bff77a`. GitHub compare reports `test` ahead by 83 commits and behind by 8. The eight commits unique to `main` are routine subscription/state snapshots under `subscriptions/`; they were not copied, cherry-picked, merged, or overwritten. The most recent is `00f7368`, created by the scheduled update run below. The `test`-only range includes the handoff, Phase 0 fixtures/CI, Observation V2 work, and the security correction recorded below.
- GitHub reports `main` protected (active ruleset 24042978); `test` is not protected. The handoff path is present on `test` and absent on `main`. No PR, merge, or main-branch edit was made.
- A local repository checkout and local `.git` worktree are not available in this execution environment. Therefore no local `git status` or local diff is claimed. The exact-head GitHub Actions CI checkout is the available CI-capable workspace; its clean-worktree check passed on the commit recorded below.

### Phase 0 — live verification and baseline

Phase 0 remains accepted based on the earlier acceptance evidence recorded in this file and the live checks below. No subscription names, paths, formats, schedules, publication locations, selection thresholds, or runtime publication behavior were changed by this continuation.

The existing consumer contract remains the same eight outputs:
`subscriptions/all.txt`, `light.txt`, `all-base64.txt`, `light-base64.txt`, `all-clash.yaml`, `light-clash.yaml`, `all-singbox.json`, and `light-singbox.json`. On the latest live `main` snapshot, Light contains 121 unique entries and All contains 2,000. Both Base64 files decode to byte-for-byte copies of their corresponding text files (excluding trailing CR/LF). Clash contains 121/2,000 proxies. sing-box contains 121/1,999 outbounds: one All outbound was omitted by rendering/validation in the latest run. This passed the current publication gate and was published as 1,999; it must not be reported as 2,000/2,000. These are counts and format-consistency checks, not claims about privacy, anonymity, ISP coverage, or regional availability.

The live production publication gates were re-read from `scripts/update/prepare_published_outputs.py` and `scripts/update/publish_common.py` on `main`:

- Light is required to contain 50–200 entries; All is required to contain 1,000–2,000. Both subscriptions are checked in the same gate.
- The six core files (Light and All text, Base64, and sing-box) plus the format-count manifest are required. Base64 must decode to the exact text content. sing-box JSON schema/counts must match the manifest; the pinned sing-box validator is run. Incompatible outbounds may be filtered, but an empty remaining subscription is a hard failure.
- Clash validation checks YAML structure, manifest counts, and Mihomo acceptance. If either Clash output fails, both Clash files are excluded together and their previous published versions are retained. The other six core files may still publish when their shared core gate passes.
- The publisher snapshots selected files, fetches current `origin/main`, stages only the selected subscription and optional state paths, and pushes a normal commit with bounded retries. There is no remote force-push. Missing/invalid required outputs, a Light or All count failure, Base64 mismatch, an invalid manifest, or zero valid sing-box outbounds aborts the core publication and leaves the previous remote outputs untouched.
- The current publication unit is therefore the six core outputs together, plus the Clash pair as an all-or-nothing optional group and optional learning/source state files. Source discovery, collection/transport testing, Light construction, encoding, the combined gate, and publishing are shared upstream dependencies. A failure in either Light or All currently blocks the six core outputs for both. The requested independent per-subscription gates and last-known-good fallbacks are not implemented; this is a documented architecture gap, not a Phase 0 compliance claim.

Five recent successful `main` refreshes provide a reproducible baseline. All were successful workflow runs from the GitHub Actions runner vantage. Denominators below are the observed stage attempts, not the number of all discovered candidates.

| Run ID | Light published / target 200 | HTTP precheck | 1 MiB stability | 9 MiB sustained | All Clash / sing-box | Pipeline | Temporal holdout MAE vs baseline | Top-20% holdout speed lift |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| 50644151395 | 127/200 | 369 | 284/369 | 148/197 | 2000/2000; 1997/2000 | 33.4 min | 0.574 vs 0.626 (8.3% lower) | 1.48x |
| 50650616559 | 106/200 | 412 | 312/412 | 220/261 | 2000/2000; 1985/2000 | 30.2 min | 0.582 vs 0.632 (7.9% lower) | 1.40x |
| 50657040482 | 152/200 | 414 | 339/414 | 215/250 | 1999/2000; 1942/2000 | 31.0 min | 0.575 vs 0.642 (10.5% lower) | 1.41x |
| 50663482269 | 142/200 | 352 | 285/352 | 159/202 | 2000/2000; 2000/2000 | 27.1 min | 0.565 vs 0.645 (12.4% lower) | 1.50x |
| 50669892671 | 121/200 | 349 | 272/349 | 144/198 | 2000/2000; 1999/2000 | 28.8 min | 0.587 vs 0.668 (12.1% lower) | 1.58x |

Metric definitions: Light published is the number surviving hard validation, freshness, and selection, against the 200 target (publication minimum 50); HTTP precheck is the number tested; 1 MiB stability and 9 MiB sustained are successful probes over the recorded tested denominator; All Clash/sing-box values are validated/rendered output counts against 2,000 source configs; MAE is the temporal holdout model error versus the corresponding baseline model; top-20% lift is the holdout speed ratio for the highest-scored fifth. Holdout/training rows respectively were 846/12,081; 810/12,070; 769/12,005; 734/11,967; and 717/11,918. These metrics describe only the Actions-runner measurement vantage and do not establish service reliability from other regions or networks. Routine hourly refreshes are not expected to beat the previous snapshot on every run.

The latest routine update was run `50669892671` (workflow head SHA `b2185a8b5b00b1372a2fd5bb0e7550a31c360e03`), completed successfully at `2026-12-20T20:00:02Z`. Its publication commit is `00f7368da23264367551aac6fb66419096b29687`. Artifacts: `light-validation-report-50669892671-1` (ID `17385146506`), throughput-model-evaluation artifact (ID `17384149609`), and compatibility rejections (ID `17385340216`); all were present and unexpired at verification. The run summary reported 11,918 training rows / 717 temporal holdout rows, model MAE 0.587 vs 0.668 baseline (12.1% lower), and 1.58x top-20% holdout lift.

### Phase 1 — live implementation status

Phase 1 remains **IN PROGRESS**. The current `test` code has progressed beyond the previous handoff snapshot:

- `src/observation_v2.rs` defines the five distinct outcomes (Pass, Fail, NotTested, Unknown, TargetUnavailable), HMAC-keyed candidate/source/target identities, optional validated coarse vantage metadata, record signing/verification, retention, bounded storage, lock and atomic-write behavior. The configured limits are seven days, 20,000 records, and 32 MiB.
- `src/bin/polish_light.rs` now calls the Observation V2 writer during the Light build, writes a key-scoped JSONL store, verifies it by reading it back, and adapts eligible records into the existing Light training path. The test-branch workflow passes the HMAC secret only to the Light build step; its artifact upload includes only the key-scoped JSONL file, excludes its lock file, is optional when no file exists, and has seven-day retention.
- The current writer still cannot preserve actual validator failure causes. `ProxyMetrics` is success-only; validator entry points return no metrics for unsuccessful candidates. The writer maps a tested stage with no successful metrics to `Unknown`, an unattempted stage to `NotTested`, and emits `Fail` only when all preceding hard stages passed but selection policy rejected publication eligibility. It does not currently emit `TargetUnavailable` from an independently measured target-health result. Therefore the schema supports all five states, but runtime capture of failed outcomes and target unavailability is not yet complete.
- The success-only adapter requires the relevant hard stages to be Pass with healthy target evidence and complete speed metrics before producing a legacy training row. Non-pass, untested, unknown, and target-unavailable observations cannot be promoted by ranking scores. The then-current speed predictor and its training feature compatibility remained unchanged.
- The test-branch writer is not evidence of production activation. The live `main` update workflow does not wire the Observation V2 key or writer, the existence/value of the repository secret cannot be verified through this API, and no controlled Observation V2 artifact was observed. Do not infer cross-run data retention or a working production observation pipeline from the test-branch code.

### Privacy/security correction

The live code audit found two Xray error paths in `src/validator.rs` that printed a raw log tail. The existing helper redacted UUIDs and selected key/value secret fields but not complete proxy URIs. The correction was made only on `test`:

- Implementation commit: `81ff57a0ecc18b97085417de7d2257749528d237` (signed and verified). It adds generic URI redaction to the helper, retains UUID and selected key/value redaction, and replaces both raw-tail call sites with the redacting helper.
- Regression-format commit: `6a62e5e586fa08850adacb138fe414a82f94942e` (signed and verified), removing the only rustfmt discrepancy.
- Regression test: `xray_log_tail_redacts_proxy_uris_and_secret_fields`, using reserved `.invalid` hosts and fake credentials only. It asserts that URI contents, host, user ID, token, UUID, and sample secrets do not remain in the returned diagnostic string.
- Functional CI run `50672533548` on exact HEAD `6a62e5e586fa08850adacb138fe414a82f94942e`: success. Separate signing workflow `50672533470`: success. Commands included `cargo fmt --all -- --check`, `cargo test --release --all-targets` (559 passed, 0 failed, 0 ignored; one target reported zero tests), `cargo clippy --release --all-targets -- -D warnings`, whitespace check, and clean CI worktree check. CI also passed 65 Python tests, Ruby syntax/Clash validation, Observation V2 runtime-wiring validation, and all 8 consumer-contract golden fixtures. No CI artifacts were produced by this run.
- The first unsigned attempt failed the format check only; Rust tests and Clippy were skipped on that attempt. The correction was formatted and the exact signed HEAD passed the full CI run above. Superseded/cancelled runs are not counted as successful evidence.
- `main` still has the pre-correction `src/validator.rs` and the old raw-tail call sites. Do not claim production logs are protected until an authorized release carries this fix to production. No main change was made.
- Remaining privacy risk: `compatibility-rejections.jsonl` records a BLAKE2b digest of the full candidate string without a secret key. It does not store the URI itself and its diagnostic fields are allowlisted/presence-only for credential fields, but an unkeyed digest is more susceptible to dictionary matching than the Observation V2 HMAC identity. Review this before expanding or reusing the artifact as telemetry.

### Change management, fallback, and next action

- This continuation changed only `src/validator.rs` on `test`; the two commits above are the complete source-change set. No subscription file, workflow schedule, output format, throughput-ranking logic, or `main` ref was modified.
- Rollback: the log-redaction correction is isolated to the `test` branch. Reverting the implementation commit removes the helper use and regression test; no production rollback is required because the patch has not shipped to `main`. The current production LKG files remain untouched.
- Phase 1 remains open. Next action: introduce structured per-candidate probe results and independent target-health evidence so the writer can reliably record Fail versus TargetUnavailable (and preserve failure categories) without guessing from a missing `ProxyMetrics`. Add tests for all five runtime transitions, verify target failure isolation, then run a small explicitly opted-in controlled test-branch run and inspect the redacted artifact before considering Phase 1 acceptance. Keep the historical-speed adapter success-only and do not begin Phase 2 until every Phase 1 acceptance criterion has evidence.



### 14.9 Live continuation audit — 2026-12-21

#### Live repository state and branch preservation

- Verified live `main`: `ac031558d04117beb718ec38600b87a4b2aafaf4`; branch protection is active. Ruleset `24042978` ("Protect main") targets the default branch.
- Verified live `test`: `6c7ac0608fa0849058d825358cd1d9435f57562c`; `test` remains unprotected. This file remains canonical on `test` only; fetching it from `main` returns 404.
- Live compare: `test` is 102 commits ahead of `main` and 9 commits behind. The nine `main)-only commits are all routine `Update subscriptions and validation state` snapshots; each changes only the 13 files under `subscriptions/*` (subscription text/Base64/Clash/sing-box outputs, Light history/ledger/training state, and source registry). No main-only source, workflow, or roadmap change was found.
- No changes were made to `main`, subscription outputs, routine schedules, release behavior, or the then-current speed-ranking implementation. No PR, merge, cherry-pick, or auto-merge was performed.
- No local repository checkout was available in this environment, so no local working-tree cleanliness claim is made. The exact-head GitHub Actions runner completed its clean-worktree check successfully.

#### Observation V2 target provenance and stage-order corrections

- `src/validator.rs): `TargetHealthEvidence` now carries a deterministic target-pool identity. It is calculated from the sorted target set (so order does not change the identity, while membership changes do). Direct health tests assert that healthy, unavailable, and unknown non-empty target pools carry an identity. The raw target URLs are not written to the observation record.
- `src/bin/polish_light.rs`: the Observation V2 writer takes that transient identity and passes it through the existing `ObservationKey` target-fingerprint function, so the persisted `target_fingerprint` remains HMAC-keyed. Failed, unknown, and target-unavailable observations can now retain target-pool provenance even when there are no successful proxy metrics. Successful measurements retain the existing target fallback when independent pool evidence is absent.
- The compatibility wrapper used only by tests is now `#[cfg(test)]`, removing a production dead-code warning without suppressing Clippy.
- `src/observation_v2.rs`: stage-transition groups are keyed by candidate, source, run, and attempt, not by target fingerprint. A candidate therefore cannot evade monotonic stage ordering merely because the target pool changed between stages. Regression coverage uses different target identities across transport/handshake and failure/later-stage observations.
- `src/light_training.rs`: the out-of-order cross-target adapter test accepts either validation `Err` or `Ok(None)` as rejection. Both outcomes prevent a training row from being emitted; validation was not loosened.
- The 1 MiB stability and 9 MiB sustained-stream stages currently share the same configured transfer-target set. The implementation uses one independent health probe for that shared set rather than issuing duplicate network probes.
- The target-pool identity is a transient unkeyed digest only in process memory; the serialized identity is the HMAC-derived target fingerprint. No raw target URL is intended to be persisted.

#### Exact-head CI and synthetic artifact evidence

- Final signed and verified `test` HEAD: `6c7ac0608fa0849058d825358cd1d9435f57562c`.
- Signing workflow `50684928430`: success. Functional CI run `50684928431` on that exact SHA: success.
- CI passed `cargo fmt --all -- --check`; `cargo test --release --all-targets` (562 passed, 0 failed, 0 ignored across Cargo targets: 380 + 74 + 3 + 0 + 6 + 99); and `cargo clippy --release --all-targets -- -D warnings`. The zero-test Cargo target is retained in the breakdown and is not counted as a pass.
- CI also passed 65 Python tests, eight consumer-contract golden fixtures, subscription encoder build, Ruby syntax/version-pin and pinned-core validation, publisher-retry and runner-network-retry tests, Light learning-state-only publishing checks, whitespace validation, and clean CI worktree verification.
- Synthetic Observation V2 artifact `observation-v2-controlled-50684928431-1`: artifact ID `17389638965`, 1,891 bytes, retained until `2026-12-27T21:55:13Z`. The upload step succeeded. This is a CI-generated synthetic fixture artifact; it is not evidence of a real proxy controlled run and has not been used to claim live candidate outcomes.
- Earlier failed or cancelled CI attempts are not acceptance evidence. The exact final SHA above is the successful run.

#### Phase 1 status and remaining acceptance gaps

- Phase 1 remains **in progress**. The schema, HMAC-keyed candidate/source/target identities, bounded storage, outcome-state validation, target-health separation, success-only historical-speed adapter, stage-order validation, and synthetic artifact path have stronger CI evidence after this continuation.
- The production Light observation writer still records only the Light precheck, 1 MiB stability, 9 MiB sustained-stream, and publication-eligibility stages. Runtime records for discovery, parse, compatibility, transport reachability, HTTP handshake, and reconnect are not yet wired end-to-end. Enum definitions and unit tests alone do not satisfy runtime ingestion.
- Validator failure details are still too coarse in the runtime writer. The existing `ProxyMetrics` path remains success-oriented; lower-level DNS, connection, TLS, authentication, protocol, timeout, reset, and malformed-response causes are not yet consistently returned as structured per-candidate failures. Do not infer a proxy failure from absent metrics or infer target outage from connectivity alone.
- The uploaded artifact is synthetic. A small, explicitly controlled test-branch run with redacted records, followed by artifact-content inspection, is still outstanding. The production `main` workflow has not been wired to the Observation V2 HMAC secret/writer by this continuation; do not assume production telemetry is active.
- Existing speed-training compatibility remains success-only, and the then-current ranking implementation is unchanged. No ranking score bypasses hard validation or publication gates.
- Existing residual privacy risk remains: `compatibility-rejections.jsonl` contains an unkeyed BLAKE2b fingerprint of the full candidate string. It does not contain the raw URI, but the digest is more susceptible to dictionary matching than the Observation V2 HMAC fingerprints. Review this before expanding or reusing the artifact as telemetry.

#### Next actions

1. Introduce structured per-candidate results for discovery/parse/compatibility/transport/handshake/reconnect, preserving failure categories independently from successful-only `ProxyMetrics`.
2. Feed independently measured health evidence and target-pool identity into each relevant observation stage; retain `pass`, `fail`, `not_tested`, `unknown`, and `target_unavailable` as distinct states.
3. Add deterministic tests for each runtime transition and verify a failed candidate cannot advance or become eligible through model scores.
4. Run an explicitly controlled test-branch validation that uses safe synthetic requests and the opt-in HMAC key; inspect the redacted artifact before considering Phase 1 acceptance.
5. Keep the existing speed-ranking behavior and consumer gates unchanged. Do not begin Phase 2 until every Phase 1 acceptance criterion has real runtime and privacy evidence.


### 14.10 Live continuation audit — 2026-12-21

#### Live repository state and branch preservation

- Verified live `main`: `c11fc520907f2307c3350eeb5274a94837bab5f7`; branch protection is active under ruleset `24042978` ("Protect main").
- Verified live `test`: `0ff607572abb045ace342e4adfab60d02d9a10cd`; `test` remains unprotected.
- Live comparison: `test` is 113 commits ahead of `main` and 10 commits behind, with common ancestor `d840fc9f7fe964e97c286e1f0b2c155d07bff77a`.
- All 10 commits unique to `main` were inspected. Each is a routine "Update subscriptions and validation state" snapshot, and each touches only files under `subscriptions/*` (the existing text/Base64/Clash/sing-box outputs and Light/source state). No main-only source, workflow, or roadmap commit was found.
- The canonical handoff remains present on `test` only; fetching it from `main` returns 404. No PR, merge, cherry-pick, or main update was performed.
- No local checkout is available in this environment, so no local working-tree status claim is made. The exact-head CI runner's clean-worktree check passed.

#### Native transport observation writer

- The transport collector now invokes the Observation V2 writer immediately after `test_transport_configs(&configs)` completes. It records only candidates for which a transport probe key exists and skips explicitly deferred/non-applicable transport candidates.
- A successful direct probe produces `TransportReachability / Pass` with its measured latency. A candidate for which an attempted probe returns no latency is kept as `Unknown` with `MeasurementError`; absence of a successful `ProxyMetrics` value is not re-labelled as a deterministic proxy failure.
- Native transport probe profiles now identify the actual probe method:
  - TCP endpoint connect: `transport_tcp_connect`.
  - Hysteria/Hysteria2/TUIC QUIC handshake: `transport_quic_handshake`.
  - WireGuard handshake: `transport_wireguard_handshake`.
  - KCP and deferred VLESS/VMess QUIC transport candidates are not counted as tested by this collector and are skipped.
- These probes are performed directly by ProxyRift's Rust collector, not by the Sing-box or Xray candidate validators. Accordingly, the transport observation records use `backend: null`; they do not attribute native TCP/QUIC/WireGuard measurements to Sing-box or Xray.
- The source-set identity is built from a deterministic sorted source set and then HMACed by the Observation V2 store. Candidate and source identities remain HMAC-keyed; no raw source URL, proxy URI, username, password, UUID, or proxy host is intended to be serialized.
- Transport target health is left `not_evaluated` because this collector does not yet have independent target-health evidence. It does not infer `TargetUnavailable` from a failed proxy transport probe. Structured per-candidate probe causes are still needed before the runtime can distinguish DNS failure, refused connection, timeout, reset, protocol failure, and measurement error.

#### Production workflow HMAC wiring

- The `Collect & transport-test configs` step in `.github/workflows/update.yml` now receives `PROXYRIFT_OBSERVATION_HMAC_KEY`, `PROXYRIFT_TMP_DIR`, and the same optional coarse-vantage variables as `Build Light subscription`.
- The runtime wiring validator `scripts/update/test_observation_v2_runtime.rb` now requires the HMAC environment to appear on exactly those two execution steps, checks that their values match, confirms the collector runs the expected binary, rejects use of `GITHUB_TOKEN` as the HMAC key, and retains the existing JSONL-only artifact path/7-day/optional-upload checks.
- This fixes the previous code/configuration mismatch where the collector's Observation V2 writer existed but the production update workflow exposed the HMAC key only to the Light builder.
- The repository API does not expose whether `PROXYRIFT_OBSERVATION_HMAC_KEY` is provisioned or what its value is. Do not claim that a real production observation stream is active solely because the workflow now passes the secret expression. If the secret is unset, the writer safely returns without persisting observations.
- Signing caveat: workflow commit `ee0fcf09d00450142f4bb22a7afa9ffbb6937106` (the `update.yml` environment wiring) is an unsigned parent commit. The following validator commit `0ff607572abb045ace342e4adfab60d02d9a10cd` is signed and verified, and its CI run passed. The repository's signer workflow amended the latest commit, not that earlier parent. Do not describe the entire two-commit range as fully signed.

#### Exact-head CI and synthetic artifact evidence

- Final source/workflow HEAD: `0ff607572abb045ace342e4adfab60d02d9a10cd`; signature verification is true.
- Signing workflow `50689949914`: success. Functional CI run `50689949854` on that exact SHA: success.
- CI passed `cargo fmt --all -- --check`; `cargo test --release --all-targets` (565 passed, 0 failed, 0 ignored across Cargo targets: 380 + 77 + 3 + 0 + 6 + 99); and `cargo clippy --release --all-targets -- -D warnings`. One Cargo target reported zero tests and is not included in the pass total.
- CI also passed 65 Python tests (groups 7 + 5 + 14 + 8 + 29 + 2), shell/YAML and Ruby checks, Observation V2 runtime wiring validation, workflow/publisher/network retry tests, pinned Sing-box and Mihomo validation, Light learning-state-only publishing checks, encoder build, all eight consumer-contract golden fixtures, whitespace validation, and clean CI worktree verification.
- Synthetic Observation V2 artifact `observation-v2-controlled-50689949854-1`: artifact ID `17391941248`, 1,873 bytes, retained until `2026-12-27T22:42:57Z`. The artifact was downloaded and inspected as one JSONL file with 10 records, no JSON parse failures, and 64-hex-character candidate/observation identifier shapes.
- The 10 records cover only Light-side stages: `light_precheck` (4), `stability_1_mib` (4), `sustained_stream_9_mib` (1), and `publication_eligibility` (1). Outcomes were `pass` (3), `fail` (2), `not_tested` (3), `unknown` (1), and `target_unavailable` (1). Target-health values were `healthy` (4), `not_evaluated` (4), `unknown` (1), and `unavailable` (1).
- No `TransportReachability` record appears in this artifact. Its `backend` values are `sing_box` because these are synthetic Light-writer fixtures; they are not output from the new native transport collector. Do not use this artifact as evidence that the transport writer ran in production.
- The artifact scan found no raw proxy URI, UUID, credential, or raw proxy-host markers. This is inspection of the artifact contents, not independent re-verification of each record's HMAC signature with the repository secret (which is not exposed).
- Earlier failed or cancelled CI attempts are not acceptance evidence. The successful exact-head run above is the validation evidence.

#### Phase 1 status and remaining acceptance gaps

- Phase 1 remains **in progress**. The production workflow now passes HMAC/vantage configuration to both the collector and Light builder, and CI verifies that scope. Native TCP/QUIC/WireGuard transport observations are implemented with typed probe profiles and conservative outcome handling.
- A real controlled run has not yet been performed. The inspected artifact is synthetic and Light-only. The existence/value of the repository HMAC secret cannot be verified through the repository API. Do not initiate the normal `update.yml` publisher as a test because its routine publish step targets the production subscription path; a dedicated test-only execution path is needed to validate transport records without risking `main` outputs.
- Runtime observations for discovery, parse, protocol compatibility, HTTP handshake, strict candidate eligibility, and reconnect are still not wired end-to-end.
- Runtime failure details remain too coarse. Introduce structured per-candidate outcomes at the probe boundary so deterministic local rejection and proxy failures against independently healthy targets can produce explicit failure categories. Keep target outages distinct, and preserve `unknown` when evidence cannot support a stronger conclusion.
- The direct transport collector currently records `Unknown` when an attempted probe yields no latency and leaves target health `not_evaluated`. This is intentionally conservative, but it does not yet distinguish connection refused, DNS failure, timeout, reset, malformed response, and measurement/setup error.
- Existing speed-training remains success-only, and the ranking implementation itself is unchanged. No ranking score bypasses hard validation or publication gates.
- Existing residual privacy risk remains: `compatibility-rejections.jsonl` contains an unkeyed BLAKE2b fingerprint of the full candidate string. It does not include the raw URI, but the digest remains more susceptible to dictionary matching than Observation V2 HMAC fingerprints.

#### Next actions

1. Add an isolated, test-only execution path that exercises the real collector writer with a local synthetic endpoint and a test HMAC key, without invoking production subscription publishing or touching `main`.
2. Inspect the resulting TransportReachability JSONL record and assert the TCP/QUIC/WireGuard probe profile, `backend: null`, HMAC identity shape, redaction, and `Unknown` versus `Pass` behavior.
3. Introduce structured per-candidate probe results and independent target-health evidence so DNS/connection/TLS/authentication/protocol/timeout/reset outcomes are represented without guessing from absent metrics.
4. Wire discovery, parse, protocol compatibility, HTTP handshake, candidate eligibility, strict validation, and reconnect observations from actual runtime events; add deterministic transition tests for all five outcomes.
5. Keep existing speed-ranking behavior, subscription contracts, hard-validation gates, and publication gates unchanged. Do not begin Phase 2 until Phase 1 has real runtime and privacy evidence.


### 14.11 Explicit all-phases deployment freeze — 2026-12-21

This section records the operator's clarification: the deployment gate applies to **all phases, not Phase 8 alone**. It is mandatory for every future session and contributor.

**Required completion before promotion**

- Phase 0, Phase 1, Phase 2, Phase 3, Phase 4, Phase 5, Phase 6, Phase 7, and Phase 8 must each be completed and independently verified against their own acceptance criteria. A later phase being complete does not waive an earlier gate. Phase 0 is currently recorded as accepted in Section 13.16, but its evidence must still be re-verified at final release time.
- Each phase must have its evidence recorded in this canonical handoff: implementation commit(s), changed paths, exact test commands/counts/results, skipped tests and reasons, exact-SHA CI run IDs and outcomes, artifacts, before/after metrics with denominators/windows/vantage, compatibility and privacy review, rollback/fallback, risks, and unresolved items.
- If any phase is incomplete, regresses, or lacks verifiable evidence, the deployment freeze remains active. Keep all roadmap code/workflow changes on `test`; do not promote any subset of them to `main` and do not use them in production Update Configs.
- Phase 8's final report is an additional final-release record; it does not replace the requirement that **every phase from 0 through 8** has separately passed.

**What may continue during the freeze**

- The existing automatic hourly Update Configs workflow on `main` may continue against the already-deployed `main` implementation. Its routine refreshes and subscription/state-only commits are production operation, not a rollout of the roadmap changes. Preserve those commits and snapshots.
- No source, workflow, model, validator, threshold, or selection-policy change developed on `test` may be included in those production runs before the complete Phase 0–8 gate. Do not dispatch the production workflow as a test of code on `test`; its publisher targets the production subscription paths.
- Do not add a subscription or alter existing names, paths, formats, schedules, publication locations, or consumer contracts during the rollout.

**Post-gate release sequence**

1. Verify the acceptance evidence for Phase 0 and every phase through Phase 8 individually, then record the final Phase 8 report and an explicit all-gates-passed release checklist in this handoff on `test`.
2. Re-fetch the handoff and live refs. Re-inspect the current main/test HEADs, both unique commit ranges, every changed path, current production subscription snapshots, branch protection, and CI. Do not rely on the current divergence snapshot for a future release.
3. Promote only the reviewed implementation/workflow changes via the approved protected-main process. Preserve the latest production-generated `subscriptions/*` snapshots; do not promote test subscription snapshots or overwrite production learning/registry state. The handoff remains test-only and must be excluded from promotion.
4. Run functional CI on the exact promoted `main` SHA and require success. Do not treat signing-only or administrative workflows as functional CI.
5. Only after exact-SHA CI passes, allow/run production Update Configs on `main` with the promoted code. Verify the run SHA, workflow result, artifacts, all existing subscription-specific safety/integrity/compatibility/hard-validation/minimum-viability gates, and published snapshot commit. Keep a subscription's own last-known-good output if its gate fails; unrelated subscriptions should not be blocked unnecessarily.
6. Record the promotion SHA, CI run IDs, production Update Configs run ID/result, artifacts, resulting subscription counts/contracts, rollback status, and confirmation that `main` received no handoff file. Only then complete the production-release record.
7. Delete the canonical handoff from `test` only in the separate Phase 8 cleanup commit after the full release report is recorded; verify it is absent from both branches. Never move it to `main`.

**Live branch snapshot when this rule was recorded**

- `main`: `1f8ab751c4a03dcf593b740ed12b8190820afa1d`, protected.
- `test`: `2e96e53c95ceb8871fd3f63ec08df93ad3e18848`, unprotected.
- Merge base: `d840fc9f7fe964e97c286e1f0b2c155d07bff77a`; `test` is 114 commits ahead and 11 behind `main`.
- The 11 commits unique to `main` were reviewed; the live comparison lists 13 changed paths, all under `subscriptions/*`, and the latest main commit `1f8ab751...` changes only those subscription/state snapshots. They were not merged, copied, reset, or overwritten.
- The canonical handoff path is present on `test` and returns 404 on `main`.
- The latest inspected production Update Configs run at this audit was run `50688851718`, event `workflow_dispatch`, triggered at `c11fc520907f2307c3350eeb5274a94837bab5f7`, completed successfully; its Collect & Validate, Cleanup Caches, and Complete Update Configs Status jobs succeeded. Its latest main snapshot commit is `1f8ab751...`. This is a routine main-branch refresh using the existing production code; it is not evidence that any test-branch roadmap changes were deployed.
- Latest exact test CI inspected in this audit: run `50689949854`, branch `test`, SHA `0ff607572abb045ace342e4adfab60d02d9a10cd`, functional CI success. The current handoff-only HEAD `2e96e53...` has a successful signing workflow, but this audit has not established a new functional CI run on that exact later HEAD. Do not misstate the older CI as exact-HEAD evidence.
- No local `.git` checkout is available in this environment. No local branch, staged/unstaged diff, or clean-working-tree claim is made; GitHub refs, commit diffs, and the recorded exact-head CI workspace evidence are the available verification sources.

**Current rollout decision:** deployment freeze ACTIVE. Phase 0 is recorded complete, Phase 1 remains in progress, and Phases 2–8 remain not started unless a later evidence-backed handoff section explicitly changes their status. No roadmap implementation change is authorized on `main` before every phase gate passes.


### 14.12 Phase 1 acceptance — 2026-12-21

#### Exact implementation and protected-branch state

- The source implementation was verified on `test` at signed, verified HEAD `379507abd63c4813297d517ec31cf062d4301ca4`. Its source diff is limited to `src/main.rs`: remove an unnecessary `mut` from `light_eligible_http_keys`. The previous source commits in this continuation include the compatibility-artifact privacy correction (removing the unkeyed full-config fingerprint) and the rustfmt-only correction.
- Functional CI run `50773607812` on that exact SHA completed successfully. Signing run `50773607861` also completed successfully. The CI job had 56 successful steps, zero failed steps, and two skipped cache steps; no test step was skipped.
- `main` remained at `b3074abd73443223fae9e090843dee40bea2e6a1` and is protected. No source, workflow, subscription, model, or state change was made on `main`. No PR, merge, production workflow dispatch, or publication was performed.

#### Exact-SHA verification

- `cargo fmt --all -- --check`: passed.
- `cargo test --release --all-targets`: passed — 571 tests passed, zero failed, zero ignored; one target contained zero tests.
- `cargo clippy --release --all-targets -- -D warnings`: passed.
- `git diff --check` and the CI clean-worktree check: passed.
- Python test scripts: 65 tests passed across the six reported suites. Ruby source syntax and the Ruby workflow/validator checks passed.
- Observation V2 runtime-wiring validation passed. All eight consumer-contract golden fixtures passed; Sing-box and Mihomo export validation passed.

#### Controlled Observation V2 evidence

- CI artifact: `observation-v2-controlled-50773607812-1`, artifact ID `17426416621`, compressed size 2,941 bytes, retained through `2026-12-28T09:50:23Z`.
- The archive contains exactly two JSONL files: `observations-v2-controlled.jsonl` (10 records, 10,284 bytes) and `observations-v2-transport-controlled.jsonl` (4 records, 3,853 bytes).
- Light records: 3 Pass, 2 Fail, 3 NotTested, 1 Unknown, and 1 TargetUnavailable. The fixtures cover Light precheck, stability, sustained-stream, and publication-eligibility outcomes.
- Transport records: 1 Pass, 1 Fail (`connection_refused`), 1 Unknown (`dns_failure`), and 1 NotTested. All are `transport_reachability`, with `backend: null`; the passing and refused cases use local ephemeral TCP sockets. DNS-Unknown and NotTested are deliberately typed controlled cases, not claims about a live proxy or a live DNS outage.
- An independent artifact scan parsed all 14 records and checked schema version 2, hexadecimal identity/key-ID shapes, outcome invariants, target-unavailable health consistency, and transport metadata. It found zero invariant failures and zero matches for the fixture's raw URI, host, UUID, credential, or label markers. The exact CI job log was also scanned for those fixture markers and had zero matches. The runtime tests append and read the stores through the keyed store verification path before copying the controlled files into the artifact.
- The controlled artifact is synthetic test evidence, not production telemetry or a measurement of public proxy candidates. It demonstrates the writer, privacy boundary, outcome semantics, and artifact path without invoking the production subscription publisher.

#### Phase 1 acceptance decision

**Phase 1 — Observation Data Architecture V2: COMPLETE / ACCEPTED.**

The Phase 1 acceptance criteria are met: positive and negative observations are retained; Pass, Fail, NotTested, Unknown, and TargetUnavailable remain distinct; the controlled dataset and CI logs contain no raw candidate URI or fixture credentials; the existing speed-training adapter remains success-only and backward-compatible; and schema, validation, retention, privacy, and data-quality tests pass.

Runtime stage records are wired across source discovery, parse, protocol compatibility, transport reachability, candidate eligibility, HTTP handshake, Light consumer compatibility, Light precheck, stability, sustained stream, reconnect, and publication eligibility. A stage that the current Light path does not execute (StrictValidation or Reconnect) is explicitly recorded as NotTested; it is not represented as a successful measurement. Where validator internals do not provide a defensible candidate failure cause, the writer preserves Unknown rather than guessing. Extending detailed per-candidate DNS/TLS/authentication/reset failure reporting and executing reconnect as part of the Light validation path belong to the subsequent Validation Engine V2 work, not to this observation-schema acceptance gate.

HMAC key rotation uses key-scoped store paths and rejects mixed-key appends. There is no automatic cross-key migration or re-signing; records from a prior key remain in that key's separate store and must not be silently merged. The presence/value of the repository's production HMAC secret is not observable through the repository API. The artifact above uses test-only keys, so it does not prove that production telemetry is active. Production activation remains frozen until the complete Phase 0–8 release gate passes.

No local `.git` checkout was available in this environment, so no local working-tree status is claimed. The exact-SHA CI runner's clean-worktree check passed.

#### Rollout decision

- Phase 0 remains recorded as accepted, subject to final release-time re-verification.
- Phase 1 is now accepted as complete with the evidence above.
- Phases 2–8 remain not started.
- The all-phases deployment freeze remains ACTIVE. Keep all roadmap work on `test`; do not promote anything to `main`, do not dispatch the production Update Configs workflow as a test, and preserve the existing production subscription snapshots.


### 14.13 Phase 2 kickoff and first verified increments — 2026-12-21

#### Scope and implementation snapshot

Phase 2 — Validation Engine V2 — is **IN PROGRESS**. Phase 1 remains complete and accepted under §14.12. This section is authoritative over the earlier statements that Phase 2 had not started.

The first implementation increment is on `test` at signed, verified source HEAD `6d280a3d95ae180c12324d144aef64ada4c2765c`. Functional CI run `50780492669` completed successfully on that exact SHA; signing run `50780493872` also completed successfully. The signed implementation commits in this increment are `6f31f17269604e6304968e550899770eb1c1de35`, `7d609b63d73cd279679d54246bb5caeec5003081`, `a1c23d48f3f3fa999321c83e422a5db578113562`, `aba932487e19a64e173d4d34ed47406c9339df88`, `9e8088b4610bda353d852809183e7fbcf5ffc597`, `dbbf277b9404f7c0b11bdf0c515a724ccced17f8`, `0e6829a562877b6da31bd3ad19ec05be992adef0`, and `6d280a3d95ae180c12324d144aef64ada4c2765c`.

The Phase 2 source diff from the pre-Phase-2 `test` HEAD `cd8c0f20980ad036ee4c1bdc9f68848ad7210129` is limited to:
- `src/validator.rs`: independent-origin quorum, origin-pool identity, and target-outage category logic with regression tests.
- `src/observation_v2.rs`: central validator version constant.
- `src/main.rs`: shared target-outage category classification for HTTP handshake observation and aligned regression expectation.
- `src/bin/polish_light.rs`: shared target-outage category classification and aligned regression expectations.

#### Verified behavior

- Target health is now evaluated against a minimum quorum of two independent target origins. Two successful origins can establish `Healthy` even when other origins in the pool are unavailable or unknown. A single target, or a pool without a successful quorum and without conclusive all-target unavailability, remains `Unknown`.
- Origin identity is normalized by scheme, host, and effective port. Different paths on the same origin do not inflate the target count; different ports remain independently testable. The keyed target-pool identity is derived from these normalized origin keys rather than persisting raw target URLs.
- The target health result remains distinct from candidate/proxy failure. An unavailable target pool is not reported as a hard proxy failure.
- `TargetRateLimited` is emitted only when every unavailable target origin in the evidence is rate-limited (HTTP 429). A mixed outage, such as a pool containing both 429 and non-rate-limit failures, is classified as `TargetUnavailable`.
- Observation V2 writers now use validator version `2.1.0`. The Observation V2 schema version and pipeline version are unchanged.
- Existing consumer eligibility, hard validation requirements, speed-training semantics, output formats, subscription paths, schedules, and publication gates were not changed.

#### Exact-SHA verification

Functional CI run `50780492669` on exact source SHA `6d280a3d95ae180c12324d144aef64ada4c2765c` completed successfully:
- `cargo fmt --all -- --check`: passed.
- `cargo test --release --all-targets`: passed — 574 tests passed, zero failed, zero ignored; one target contained zero tests.
- `cargo clippy --release --all-targets -- -D warnings`: passed.
- `git diff --check` and the CI clean-worktree check: passed.
- Python suites: 65 tests passed across the six suites (7, 5, 14, 8, 29, and 2 tests).
- Ruby source syntax, Ruby workflow/validator checks, and pinned-core validation checks passed.
- Observation V2 runtime-wiring validation passed.
- All eight consumer-contract golden fixtures passed; Sing-box and Mihomo export validation passed.
- CI artifact `observation-v2-controlled-50780492669-1`, artifact ID `17428711993`, compressed size 2,931 bytes, retained through `2026-12-28T10:30:15Z`. The artifact is controlled CI evidence, not production telemetry or a measurement of public proxy candidates.

Earlier CI attempts in this increment exposed formatting-only issues and stale test expectations. The final exact-SHA run above includes the formatting corrections and the updated mixed-outage expectations; all required checks then passed. In particular, the mixed-outage fixtures now represent their evidence accurately, while a dedicated validator test continues to verify the all-429 `TargetRateLimited` case.

#### Remaining Phase 2 work

This increment does not complete Phase 2. Remaining work includes:
1. Preserve typed per-candidate failure diagnostics for DNS, TCP connect, TLS/SNI, authentication, timeout, reset, and protocol-handshake failures instead of collapsing validator errors into generic failures or success-only maps.
2. Wire actual strict-validation and reconnect stages into the Light path where required, and continue recording stages that are not executed as `NotTested`, never as successful evidence.
3. Record and validate per-candidate latency, jitter, throughput, sustained-stream, reconnect, timeout, and stability measurements with explicit units, sample counts, and stage provenance.
4. Add controlled target benchmarks and repeatability/baseline checks; assess threshold behavior and false-positive changes without relaxing consumer or publication gates.
5. Complete bounded retry/backoff/concurrency/resource-budget tests and protocol/transport coverage, without inferring UDP/QUIC capability from TCP reachability.

#### Rollout decision and protected-branch state

- Phase 0 remains recorded as accepted, subject to final release-time re-verification.
- Phase 1 remains complete/accepted.
- Phase 2 is in progress; it is not accepted or complete.
- Phases 3–8 remain not started.
- Live `main` HEAD at this audit is `5a34af979d2a49118110c8f3542cde3714654032`, protected. Its latest independent commit is a generated subscription/state snapshot update; no Phase 2 source or workflow changes from this work were applied to `main`.
- All Phase 2 implementation remains on `test`. No PR, merge, promotion, production Update Configs dispatch, or production publication was performed. No subscription names, paths, output formats, or consumer contracts were changed.
- The all-phases deployment freeze remains ACTIVE. Do not promote any roadmap changes to `main` until Phase 0–8 have each independently passed their acceptance criteria and the final release checklist is explicitly recorded.
- No local `.git` checkout was available in this environment, so no local branch or working-tree status is claimed. The exact-SHA CI runner clean-worktree check passed.


### 14.14 Phase 2 failure taxonomy and controlled per-attempt evidence — 2026-12-21

#### Scope and implementation snapshot

Phase 2 — Validation Engine V2 — remains **IN PROGRESS**. This section supersedes the older Phase 2 version numbers, execution snapshot, and remaining-work wording in §14.13 where they conflict with the newer verified code below. Phase 1 remains complete/accepted under §14.12.

The latest signed source HEAD is `f46041274d5475f7c99286cc57dcc5da7cdb6576` on `test`. Relative to the immediately preceding verified Phase 2 source HEAD `2e3ca849a30b6c5464eef583564fab4f16ead68c`, this increment changes only:
- `src/validator.rs`: more specific failure categorization and regression/integration tests.
- `src/observation_v2.rs`: validator version `2.4.0`.

The Observation V2 schema remains version 2; no pipeline schema, consumer output, speed-history feature vector, eligibility rule, subscription path, publication threshold, or production workflow was changed.

#### Verified failure taxonomy

- DNS classification also recognizes common resolver messages such as “no such host” and “could not resolve”.
- TCP connection timeout is distinct from a request/response timeout. A reqwest error flagged as both connect and timeout is classified as `ConnectionTimeout`; an ordinary request timeout remains `ProxyTimeout`.
- TLS classification recognizes certificate, TLS/SSL, SNI, and server-name mismatch evidence.
- Reset classification recognizes connection reset, reset-by-peer, broken-pipe, unexpected-EOF, aborted, and remote-close evidence.
- Proxy authentication (HTTP 407 and proxy/SOCKS authentication errors) remains distinct from upstream authorization/blocking (HTTP 401/403).
- Protocol-handshake, unsupported-protocol, and protocol-mismatch messages map to `ProtocolMismatch`.
- HTTP status, message-classification, and real reqwest error paths now have dedicated regression tests. The reqwest integration test uses loopback sockets to verify a connection-refused failure separately from an HTTP response timeout; it does not depend on a public proxy or external target.
- Failure messages are classified in memory; raw error text is not added to Observation V2 records.

#### Controlled per-attempt evidence

The Light strict-validation function is currently run as a **bounded shadow sample**. It invokes the detailed Sing-box/Xray validators, including the configured fresh reconnect attempt, and explicitly logs that shadow evidence does not change eligibility. It does not replace or relax the existing precheck, stability, sustained-stream, consumer, or publication gates.

Per-attempt strict/reconnect evidence is converted to separate Observation V2 records. Attempt-level target identities are HMAC fingerprints; raw target URLs, candidate URIs, credentials, and tokens are not persisted. Failed individual probes retain typed failure evidence with `Unknown` outcome unless independent target-health evidence justifies a candidate-level conclusion. Summary rows use `attempt_index = 0`; individual attempt rows use their positive attempt indices.

Functional CI artifact `observation-v2-controlled-50855036596-1`, artifact ID `17461616072`, compressed size 3,490 bytes, retained through `2026-12-28T17:14:22Z`:
- `observations-v2-controlled.jsonl`: 15 records, including the strict pass (attempt 1), TLS failure (attempt 2), and reconnect pass (attempt 3), plus stage summaries and the existing synthetic Light fixtures.
- `observations-v2-transport-controlled.jsonl`: 4 controlled transport records.
- An independent parse of all 19 records found no raw candidate URI, raw target URL, credential, token, or fixture marker in either JSONL file. The strict/reconnect target fingerprints are present and the attempt-level outcomes/categories match the controlled evidence.
- This remains synthetic CI evidence. It proves writer behavior, typed outcomes, HMAC redaction, and artifact wiring; it is **not** a benchmark of public proxy candidates or production telemetry.

#### Exact-SHA verification

Commit-signing run `50855036588` and functional CI run `50855036596` both completed successfully on exact signed SHA `f46041274d5475f7c99286cc57dcc5da7cdb6576`:
- `cargo fmt --all -- --check`: passed.
- `cargo test --release --all-targets`: passed — 582 tests passed, zero failed, zero ignored (Rust test-target totals: 388, 82, 3, 0, 6, and 103).
- `cargo clippy --release --all-targets -- -D warnings`: passed.
- `git diff --check` and the CI clean-worktree check: passed.
- Python suites: 65 tests passed across the six suites.
- Ruby source syntax and workflow/validator checks, pinned-core checks, Observation V2 runtime wiring, all eight consumer-contract golden fixtures, Sing-box export validation, and Mihomo export validation passed.
- The controlled artifact above uploaded successfully.

#### Remaining Phase 2 work

This increment improves typed diagnostics but does **not** complete Phase 2. Remaining work includes:
1. Extend defensible per-attempt diagnostic coverage beyond the bounded strict shadow sample to the Light precheck, 1 MiB stability, and sustained-stream paths where their probe implementations can expose true per-attempt samples. Preserve explicit stage provenance, units, sample counts, and the distinction between candidate failure and target unavailability.
2. Add controlled target benchmarks and repeatability/baseline checks with clear denominators and equivalent test budgets. The synthetic CI artifact above is not a performance benchmark. Assess threshold behavior and false-positive changes without relaxing consumer or publication gates.
3. Finish the retry/backoff/concurrency/resource-budget test matrix and protocol/transport coverage. Keep the retry, timeout, body-size, worker, batch, and core-failure budgets bounded; do not infer UDP/QUIC capability from TCP reachability.
4. Keep strict validation/reconnect in shadow mode until their baseline and acceptance evidence is sufficient. Do not silently turn shadow results into eligibility or publication gates.

#### Rollout decision and protected-branch state

- Phase 0 remains recorded as accepted, subject to final release-time re-verification.
- Phase 1 remains complete/accepted.
- Phase 2 remains in progress; it is not accepted or complete.
- Phases 3–8 remain not started.
- Live `main` HEAD at this audit is `121e42343e4aec09e3677b383528b32852b077c6`, protected. It is a generated subscription/state refresh; no Phase 2 source or workflow changes from this continuation were applied to `main`.
- All Phase 2 work remains on `test`. No PR, merge, promotion, production Update Configs dispatch, or production publication was performed. Existing subscription snapshots and contracts were left unchanged.
- The all-phases deployment freeze remains ACTIVE. Do not promote roadmap changes to `main` until Phase 0–8 have each independently passed their acceptance criteria and the final Phase 8 report is explicitly recorded.
- No local `.git` checkout was available in this environment, so no local branch/worktree status is claimed. The exact-SHA CI runner clean-worktree check passed.

### 14.15 Phase 2 acceptance and verification — 2026-12-21

This section supersedes the older Phase 2 status, remaining-work list, and implementation snapshots in §14.13–§14.14. **Phase 2 — Validation Engine V2 — is complete and accepted on `test` for the controlled implementation and regression-acceptance scope.** This is not a production rollout and is not a claim about a live public-proxy population.

#### Completed validation stages and evidence

- The validator exposes versioned stage and failure evidence. Observation V2 remains schema `2`, validator version `2.5.0`.
- Light precheck, 1 MiB stability, and 9 MiB sustained-stream validation now retain per-attempt evidence. Summary rows use `attempt_index = 0`; individual attempts use positive indices. Strict validation and reconnect evidence remain a bounded shadow sample and do not alter eligibility or publication decisions.
- Candidate and target-health outcomes remain distinct. Independent target-health quorum, target unavailability, rate limiting, measurement incompleteness, and candidate transport/protocol failures retain separate classifications. A failed target attempt is kept in attempt history even when an alternate target succeeds.
- Observation V2 candidate and target identities are HMAC fingerprints. Controlled artifact tests reject serialization or storage of raw candidate URIs, raw target URLs, credentials, labels, fixture markers, and tokens. Vantage metadata remains opt-in.
- Consumer compatibility, existing hard validation requirements, selection quotas, publication limits, subscription paths, file formats, and golden consumer contracts were not relaxed or changed.

#### Measurement and controlled benchmark

The controlled loopback benchmark now uses equal repeated budgets for both transfer stages:

- 1 MiB stability: 5 samples, each requiring the full 1 MiB response; latency min/median/max, population-standard-deviation jitter, spread, and median throughput are recorded. Repeatability tolerance: 100 ms.
- 9 MiB sustained stream: 5 samples, each requiring nine 1 MiB segments; latency min/median/max, jitter, spread, total bytes, median throughput, and elapsed time are recorded. Maximum idle gap: 4 seconds; request timeout: 15 seconds. Repeatability tolerance: 250 ms.
- Positive denominator: 10 controlled samples (5 at 1 MiB and 5 at 9 MiB). Negative denominator: 3 fixed fixtures — HTTP 407 authentication failure, HTTP 503 upstream blocked, and an incomplete 64,000-byte response against a 100,000-byte minimum.
- The CI benchmark asserts 10/10 positive samples, zero false negatives, zero false positives, zero failure-category mismatches, and repeatability within the stated tolerances. The benchmark report contains no loopback address, raw URL, or fixture hostname.

This is a deterministic golden-fixture baseline, not a historical or production proxy-cohort comparison. No live proxy pool or user traffic was used. The existing latency, success-count, consumer, and publication thresholds were left unchanged; no threshold was lowered to improve these fixture results. Any future production rollout must still perform its separately approved live-population baseline and release-time verification.

#### Retry, concurrency, resource, and transport acceptance

- Target-pool concurrency has a loopback integration test with 8 candidates and a 2-worker budget; observed in-flight requests equal the configured budget and never exceed it.
- Target failover has a controlled 503-then-success test. The candidate passes on the alternate target while both the failed upstream attempt and successful attempt remain in the detailed evidence.
- Existing bounded-budget tests cover Retry-After values (1–300 seconds, 5-second default), host-specific rate-limit circuit behavior (8 events within a 30-second window and a 90-second cooldown), adaptive target chunks (8–32), transfer-worker backoff to 2 on rate limits, core startup timeout (5 seconds), and a bounded core-failure budget (12).
- Transport reachability uses native TCP, QUIC handshakes for supported Hysteria/Hysteria2/TUIC paths, and WireGuard UDP handshakes. KCP and VLESS QUIC transport configurations that lack a matching native probe remain `NotTested`; an ordinary TCP connection cannot make them appear transport-capable. QUIC target concurrency remains capped at 8 and WireGuard address concurrency at 4.
- Existing IPv4/IPv6 address filtering, DNS, TLS/SNI, timeout, proxy-authentication, protocol-mismatch, reconnect, response-size, and independent-target-health regression tests remain active.
- Strict validation/reconnect remains shadow-only. No shadow outcome feeds candidate eligibility, selection, or publication.

#### Exact-SHA CI evidence

Final signed source HEAD: `eeae9963f7072eceb1c0b61d7c5e668f46535dd1`.

- Signing workflow run `50886449701`: success.
- Exact-SHA CI run `50886449749`: success.
- `cargo fmt --all -- --check`: passed.
- `cargo test --release --all-targets`: passed — 589 tests, zero failures (Rust test-target totals: 393, 83, 3, 0, 6, and 104).
- `cargo clippy --release --all-targets -- -D warnings`: passed.
- `git diff --check` and the CI clean-worktree check: passed.
- Observation V2 controlled artifact `observation-v2-controlled-50886449749-1`, artifact ID `17475650755`, 4,286 bytes; benchmark artifact `validator-benchmark-controlled-50886449749-1`, artifact ID `17475756352`, 800 bytes. Both were uploaded successfully and retained through `2026-12-28T20:01:27Z`.
- The controlled Light Observation V2 fixture asserts 21 stored records, including the per-attempt 9 MiB pass and incomplete-stream records; the controlled transport fixture asserts four distinct pass/fail/unknown/not-tested records. Their tests verify HMAC identities and scan the serialized artifacts for raw fixture secrets.

#### Rollout and branch state

- Phase 0 remains recorded as accepted, subject to final release-time re-verification. Phase 1 remains complete/accepted. Phase 2 is complete/accepted for the controlled implementation scope above. Phases 3–8 remain not started.
- The live `main` branch at this audit is `4d19da52be5a18d4be00b327425c3604ef36916d` (`Update subscriptions and validation state`). This continuation wrote only to `test`; no Phase 2 source or workflow changes were applied to `main`.
- No PR, merge, promotion, production Update Configs dispatch, or production publication was performed. Subscription snapshots and consumer contracts were left unchanged.
- The all-phases deployment freeze remains ACTIVE. Phase 2 acceptance does not authorize promotion: do not promote to `main` until Phases 3–8 independently pass their acceptance criteria and the final release checklist is explicitly recorded.
- No local `.git` checkout was available in this environment, so no local branch/worktree status is claimed. The exact-SHA CI runner clean-worktree check passed.


### 14.16 Phase 3 initial implementation tranche and exact-SHA verification — 2026-12-21

This entry supersedes the older Phase 3 status in §14.15 only. **Phase 3 — Source Discovery and Registry Intelligence V2 — is IN PROGRESS.** The first implementation tranche is committed and CI-verified on `test`; Phase 3 is not yet accepted or complete, and this is not evidence of improved live-source yield.

#### Implemented on `test`

- Discovery now schedules all five existing GitHub repository-search lenses within each run: three requests per lens plus one rotating extra request. Query indices rotate between runs; the freshness/low-star lens continues to sort by `updated`. The total remains capped at 16 repository-search requests per run, with the existing pacing and README/tree probing. No new GitHub API family or broader scope was enabled.
- Light's 9 MiB sustained-stream results now feed per-source usable-yield attribution. URLs are deduplicated within each config; configs shared by multiple sources receive fractional credit; exclusive/shared passes and the final selected/published output are tracked separately. Last-run and cumulative metrics are added to the existing schema-v1 registry; the registry seed file was not rewritten, and raw config payloads are not added to the registry.
- Source ranking now uses measured-only dimensions and Wilson lower bounds with sample-confidence weighting. Missing measurements remain unknown rather than receiving a neutral positive default. Sustained usable yield, final selected yield, transport reachability, fetch reliability, and strict evidence remain separate inputs; the 9 MiB result is not double-counted as another independent dimension.
- Registry pruning now places proven and historically productive sources ahead of recency-only candidates, then ranks using measured source quality, attributed usable yield, published-selection yield, and existing history. New-source selection also applies an initial 40% path-family cap when other families are available, relaxing the cap when needed to fill the requested slots.
- Quarantine diagnostics distinguish permanent not-found, repeated fetch failure, repeated empty result, and low-quality states. A `manual_override` can bypass reversible quarantine/quality gates but cannot bypass a permanent not-found state. Selection logs report measured versus unknown sources, evidence sample depth, retained productive sources, overrides, family distribution, and quarantine reasons.

The implementation and formatting commits are `bf5e1eadffbf932d0bb00deea4466b8baa6da422` and `35089ad5bd124208000bf7f3b6e9b8fceeda88a4`. Final signed `test` HEAD: `35089ad5bd124208000bf7f3b6e9b8fceeda88a4`.

#### Exact-SHA CI verification

- CI run [`50895312252`](https://github.com/rekt0ro/ProxyRift/actions/runs/50895312252) completed successfully on the final signed HEAD.
- `cargo fmt --all -- --check`: passed.
- `cargo test --release --all-targets`: passed — 600 tests, zero failures (Rust test-target totals: 404, 83, 3, 0, 6, and 104).
- `cargo clippy --release --all-targets -- -D warnings`: passed.
- `git diff --check` and the CI clean-worktree check: passed.
- The CI workflow's Python/Ruby, workflow syntax, Light publishing/retry, core-export, and golden consumer-contract checks also completed successfully.

#### Remaining Phase 3 acceptance work

1. Run the balanced schedule over multiple real scheduled discovery runs and compare per-lens incremental candidate and usable yield per API request. Confirm that no protocol/source category materially loses coverage.
2. Establish before/after source-level denominators for unique sustained-stream usable configs, fractional attribution, and the conversion from tested/pass to final selected output. The code and CI fixtures verify attribution mechanics; they do not prove a live-pool yield improvement.
3. Build a labeled candidate-path fixture set and measure README/tree precision and noise rejection before tuning source-path weights.
4. Extend diversity measurement beyond the initial path-family quota to protocol, transport, repository, and source-age coverage. Benchmark the registry cap, active-source cap, tree-scan cap, and per-run budgets for runner cost and discovery yield.
5. Continue validating source freshness/content-change and recovery/pruning behavior against live multi-run evidence. Code search, releases/assets, gists, and other API families remain deferred until their quota, cost, and incremental yield are demonstrated.

**Acceptance is pending.** No live multi-run yield/diversity benchmark has been recorded, and no claim is made that Phase 3 has improved the production source population.

#### Rollout and branch state

- All Phase 3 implementation remains on `test`; `main` was not changed. No PR, merge, promotion, production Update Configs dispatch, or production publication was performed.
- The all-phases deployment freeze remains ACTIVE. Phase 3 must independently pass its acceptance gate before Phase 4 starts; Phases 4–8 remain not started.
- No local `.git` checkout was available in this environment. Exact-SHA CI's clean-worktree verification passed.


### 14.17 Phase 3 read-only five-run discovery benchmark — 2026-12-21

This entry supersedes the Phase 3 statement in §14.16 that no multi-run discovery benchmark had been recorded. **The first live, read-only five-run GitHub discovery benchmark completed successfully. Phase 3 remains IN PROGRESS; the benchmark does not establish improved usable-config yield.**

#### Benchmark scope and API budget

- Workflow run [`50901965214`](https://github.com/rekt0ro/ProxyRift/actions/runs/50901965214), job `phase3-source-discovery-benchmark`, completed successfully on `710a479f8e3fb266ae24978922b2cc6d1bb863a1`.
- Artifact `phase3-discovery-benchmark-50901965214-1`, artifact ID `17480589347`, 4,588 bytes; retained through `2026-12-28T21:31:12Z`.
- The benchmark ran aligned scheduled-run numbers 2795–2799: five runs, 16 repository-search requests per run, 80 requests total. Each run completed all 16 requests without a rate-limit stop; GitHub Search API remaining was 14 after every run.
- The five-run query cycle delivered all 16 configured query indices for each of the five lenses. The freshness/low-star lens remained sorted by `updated`; total request budget was unchanged.
- The job used the discovery binary only. It did not collect proxy configs, execute Light validation, write publication outputs, dispatch Update Configs, or publish subscriptions. Generated source files were restored and the CI worktree check was clean.

#### Measured incremental repository yield

Per-lens incremental repositories are counted once at the first scheduled lens that returns a repository within a run. Totals below combine the five runs; each lens received 16 requests across the cycle.

| Search lens | Incremental repositories | Requests | Incremental repositories/request |
|---|---:|---:|---:|
| protocol | 960 | 16 | 60.00 |
| sources | 1,164 | 16 | 72.75 |
| fresh-low-star | 1,318 | 16 | 82.38 |
| Chinese | 1,116 | 16 | 69.75 |
| Persian | 1,071 | 16 | 66.94 |
| **Total** | **5,629** | **80** | **70.36** |

Across the five rounds, the search returned 7,846 eligible result rows; 1,562 were same-lens repeats and 655 were cross-lens overlaps, leaving 5,629 incremental repositories. Run-level unique source candidate yield was 13,323 URLs: 9,811 from README scanning and 3,512 from recursive tree scanning. Per-run candidate yield varied from 1,669 to 4,194, so the results are discovery-volume evidence, not proof of quality.

#### Active selection and registry baseline

- Active selection across the five rounds totalled 1,323 source URLs, ranging from 172 to 375 per run against the 600-source cap. The registry remained at its 10,000-record cap after each round.
- Path-family labels across those selections totalled: Clash/Mihomo 554, generic 427, sing-box 124, VLESS 55, VMess 47, Reality 32, Trojan 28, Hysteria 24, TUIC 17, and Shadowsocks 15. Clash/Mihomo plus generic accounted for 981 of 1,323 selected URLs (74.2%). These are filename/path heuristics, not protocol verification.
- All 1,323 selected URLs were reported as unscored/unknown in this discovery-only run. No Light pass or unique usable-config metric was produced; productive-retained count was zero in the benchmark's active selection.
- A separate read of the 10,000-record schema-v1 registry found 1,110 distinct source repositories. Path-family counts were generic 5,054, Clash/Mihomo 2,826, sing-box 523, VLESS 497, VMess 312, Trojan 277, Hysteria 192, Shadowsocks 121, Reality 105, and TUIC 93. Registry first-seen age buckets were 7,161 under 7 days, 669 between 7 and 30 days, and 2,170 over 30 days.
- Transport evidence in the registry was still sparse: 8,314 unmeasured, 641 insufficient-sample, 781 acceptable, and 264 low under the existing minimum-sample/rate rules. These are registry-level counts, not counts from the active set.

The read-only workflow's sibling `validate` job did not pass on this SHA: `cargo fmt --all -- --check` reported a single formatting difference in the five-run query-window assertion, so Rust tests and Clippy were skipped in that run. The dedicated discovery benchmark job itself succeeded. A format-only correction and the next exact-SHA CI run are recorded separately.

#### Follow-up implementation

- Labeled source-path fixtures are now present: 17 expected-positive and 22 expected-negative paths, with explicit precision, recall, and false-positive-rate gates. Their assertions are controlled fixture coverage, not an independently sampled real-world corpus.
- The measured path-family skew and sparse transport evidence justify diagnostics before policy changes. The next increment adds active-selection counts for unique repositories, path families, registry-age cohorts, and transport-evidence states. It does not lower quality thresholds or claim that path names identify actual protocol support.
- Do not impose new repository, family, age, or transport quotas solely from this discovery-only benchmark. First measure those dimensions in the actual active selection and retain a separate Light/9 MiB usable-yield denominator before changing ranking or quotas.

**Phase 3 acceptance remains pending.** The five-run benchmark validates query rotation, bounded API usage, and repository/candidate discovery yield. It does not validate unique sustained-stream usable yield, final selected usable output, or a production proxy population.

#### Rollout and branch state

- These changes remain on `test`; no Phase 3 changes were applied to `main`. No PR, merge, production dispatch, subscription publication, or deployment was performed.
- The all-phases deployment freeze remains ACTIVE. Phase 4 remains blocked on Phase 3 acceptance.


### 14.18 Phase 3 active-source diversity benchmark and exact-SHA verification — 2026-12-22

This entry supersedes the Phase 3 follow-up statement in §14.17 that active-selection repository, family, age, and transport diagnostics were still to be added. Those diagnostics are now implemented and measured. **Phase 3 remains IN PROGRESS and is not accepted.** The results below measure discovery and active-source composition only; they do not prove an increase in usable proxy output.

#### Five-run active-source diversity benchmark

- The dedicated `phase3-source-discovery-benchmark` job in workflow run [`50904711346`](https://github.com/rekt0ro/ProxyRift/actions/runs/50904711346) succeeded on implementation SHA `8cef5a5de18e2f3523f8c374710bf15331a32a11`. It covered aligned discovery rounds 2800–2804, five rounds and 80 repository-search requests (16 per round).
- All five search lenses received exactly 16 requests across the cycle. No round stopped for a rate limit; the Search API remaining quota was 14 after each round.
- Aggregate incremental repositories, attributed once to the first lens that returned them in each round:

| Search lens | Incremental repositories | Requests | Incremental repositories/request |
|---|---:|---:|---:|
| protocol | 965 | 16 | 60.312 |
| sources | 1,151 | 16 | 71.938 |
| fresh-low-star | 1,110 | 16 | 69.375 |
| Chinese | 1,133 | 16 | 70.812 |
| Persian | 1,082 | 16 | 67.625 |
| **Total** | **5,441** | **80** | **68.013** |

- The five rounds found 9,181 unique source candidates in total: 4,488 from README scanning and 4,693 from recursive tree scanning.
- Active selection contained 1,537 source URLs across the five rounds (375, 224, 284, 279, and 375). The selections contained 274 unique repositories in total (85, 33, 50, 42, and 64 per round).
- Path-family heuristics classified the 1,537 active URLs as Clash/Mihomo 496, generic 632, sing-box 140, VLESS 79, VMess 43, Hysteria 37, Trojan 37, Reality 30, Shadowsocks 22, and TUIC 21. Clash/Mihomo plus generic represented 1,128/1,537 (73.4%). These are path-family labels, not protocol verification.
- Every active URL in these five selections was in the `under_7d` registry-age bucket, and every active URL had `unmeasured` transport evidence. The selection diagnostics reported 0 scored sources, 1,537 unknown sources, 0 productive retained sources, and 0 mean evidence samples.
- The registry remained at its 10,000-record cap after each round. The five-run job used the discovery binary only. It did not collect proxy configs, execute Light validation, publish subscriptions, or change persistent subscription state; generated files were restored and the CI worktree check was clean.

#### Comparison with the preceding five-run window

The preceding window in §14.17 (rounds 2795–2799) measured 5,629 incremental repositories over 80 requests (70.36/request). This window measured 5,441 over 80 (68.013/request). Per-lens values changed from 60.00 to 60.312 (protocol), 72.75 to 71.938 (sources), 82.38 to 69.375 (fresh-low-star), 69.75 to 70.812 (Chinese), and 66.94 to 67.625 (Persian). The fresh-low-star result is lower in this window and warrants another observation window. These are two different time windows against a changing GitHub index; the comparison does not establish that the schedule caused a yield regression or improvement.

#### Exact-SHA CI repair

- The latest test helper import exposed a Clippy `needless_range_loop` in the five-run query-window test. The loop now uses `SEARCH_QUERY_SET_NAMES.iter().enumerate()`; the test behavior and discovery policy are unchanged.
- Final signed `test` HEAD for this implementation fix: `d0d16fe3e28ad050191963be6620cc9767568c2c`.
- Signing run [`50909196839`](https://github.com/rekt0ro/ProxyRift/actions/runs/50909196839) succeeded and GitHub reports a valid commit signature.
- Exact-SHA functional CI run [`50909196824`](https://github.com/rekt0ro/ProxyRift/actions/runs/50909196824) succeeded:
  - `cargo fmt --all -- --check`: passed.
  - `cargo test --release --all-targets`: passed — 606 tests, zero failures (Rust test-target totals: 410, 83, 3, 0, 6, and 104).
  - `cargo clippy --release --all-targets -- -D warnings`: passed.
  - `git diff --check` and the CI clean-worktree check: passed.
  - Python, Ruby, workflow, Observation V2, pinned-core, export, and consumer-contract checks completed successfully.

#### Remaining Phase 3 acceptance work

1. Run the separate read-only end-to-end benchmark workflow across comparable windows. The workflow is now implemented in `.github/workflows/phase3-usable-yield-benchmark.yml`; the first signed-SHA run is recorded in §14.19. One run is diagnostic only. Capture unique usable configs, fractional source credit, exclusive/shared pass, and final selected yield with explicit denominators across multiple runs. Do not invoke the production Update Configs workflow, generate a publication commit, or publish subscriptions.
2. Run comparable multi-round windows and retain separate denominators for discovery candidates, tested configs, 9 MiB passes, and final selected outputs. Do not infer usable yield from repository or path counts.
3. Validate source freshness/content-change probes, reversible quarantine and recovery, pruning, and source/repository diversity using measured multi-run evidence. Do not add repository, family, age, or transport quotas from discovery-only data.
4. Keep Phase 4 blocked until Phase 3 independently satisfies its acceptance gate with usable-yield and source-quality evidence.

#### Rollout and branch state

- All work remains on `test`. At the initial audit, live `main` HEAD was `b1da253f4cf2b52916669c2ade17d5425d2945d8`. During this continuation, the existing production refresh advanced `main` to `de76869a97a1189fc70586fac0cbcd273ca313c7` with commit message `Update subscriptions and validation state`; its diff contains only generated `subscriptions/*` files. No `test` implementation or handoff changes were promoted to `main`.
- No PR, merge, promotion, production Update Configs dispatch, or subscription publication was initiated by this continuation. The independent automatic production refresh described above updated generated `subscriptions/*` state on `main`; this continuation neither initiated nor modified that process. Existing consumer contracts were not changed.
- The all-phases deployment freeze remains ACTIVE. Phase 3 is not accepted; Phase 4 remains blocked.
- No local `.git` checkout was available in this environment, so no local branch/worktree status is claimed. The exact-SHA CI runner clean-worktree check passed.


### 14.19 Read-only end-to-end Phase 3 benchmark workflow — 2026-12-22

#### Workflow and isolation

- Added `.github/workflows/phase3-usable-yield-benchmark.yml` on `test`. A push run requires the explicit commit-message marker `[phase3-usable-yield-benchmark]`; a `workflow_dispatch` event is also declared and the job is constrained to `refs/heads/test`.
- The job has `contents: read` permission only. It prepares the pinned validation environment, checks out the exact run SHA into a separate scratch worktree, copies only the required binaries, then runs `discover_sources`, `ProxyRift` collection/transport tests, and `scripts/update/build_light_subscription.py` with the 200-config Light target and existing 50-config minimum.
- All discovery, collection, registry, candidate-map, training/history, and Light output writes occur in the scratch worktree or `/tmp/proxyrift`. The job does not invoke `prepare_published_outputs.py`, `publish_generated_changes.py`, or the production Update Configs workflow. It has no repository write permission and creates no commit.
- The only uploaded artifact is an aggregate JSON report with run SHA, run number, funnel counts, Light validation counts, unique sustained tested/passed counts, and per-source fractional/exclusive/shared attribution totals. It explicitly rejects URI/credential-like output and has seven-day retention. Raw logs, source URLs, source/config maps, registry contents, proxy configs, and subscription files are not uploaded. Scratch and temporary data are removed at job end.
- Concurrency is scoped to the benchmark job (commit `23b5fe56c703d37c3eadefeddccca4fb05a4e288`), so ordinary non-marker pushes that skip the job do not cancel an active benchmark. A later explicit benchmark run supersedes an earlier one.

#### First end-to-end run

- Workflow run [`50911626027`](https://github.com/rekt0ro/ProxyRift/actions/runs/50911626027) is running on signed, verified implementation SHA `07860ec8e326ccebc0759a2514e91186970aa5b6`.
- Environment preparation and isolated-worktree creation passed; `discover_sources` completed successfully. The collection/transport-test step was still running at the time of this handoff update; Light validation and aggregate-report creation had not yet run.
- No end-to-end usable-yield measurements are claimed yet. This is a single run, not multi-run Phase 3 acceptance evidence.
- Standard CI for the concurrency-scope commit `23b5fe56c703d37c3eadefeddccca4fb05a4e288` completed successfully in run [`50912230909`](https://github.com/rekt0ro/ProxyRift/actions/runs/50912230909). Workflow/composite-action YAML, shell syntax, Python tests, Rust tests, Clippy, export/consumer-contract checks, and the clean-worktree gate all passed.

#### Acceptance state

- Keep Phase 3 IN PROGRESS until the aggregate report is available and several comparable end-to-end runs establish discovery-to-9-MiB yield, fractional source attribution, exclusive/shared pass behavior, and final selected yield.
- Keep source freshness/content-change probes, reversible quarantine/recovery, pruning, and multi-run source/repository diversity validation outstanding. Do not tune quotas or ranking using a single run.
- Phase 4 remains blocked. The rollout freeze and no-promotion rule remain unchanged.



### 14.20 Quota-bounded five-round discovery benchmark — 2026-12-22

#### Exact-SHA validation and run

- Signed implementation SHA: `501532faf3d4067771147a0fb09edc3d38636792`.
- Functional CI run [`50920180327`](https://github.com/rekt0ro/ProxyRift/actions/runs/50920180327) succeeded. `cargo fmt --all -- --check`, all 610 Rust tests, Clippy, whitespace, clean-worktree verification, Python/Ruby tests, and all eight consumer-contract golden fixtures passed.
- The dependent read-only `phase3-source-discovery-benchmark` job in the same run succeeded and uploaded aggregate-only artifact `phase3-discovery-benchmark-50920180327-1`.
- The benchmark covered aligned discovery rounds 2820–2824: five rounds and 80 repository-search requests (16 per round). Every lens received exactly 16 requests across the five-round cycle.

#### Discovery yield and API budget

| Search lens | Incremental repositories | Requests | Incremental repositories/request |
|---|---:|---:|---:|
| protocol | 929 | 16 | 58.062 |
| sources | 1,106 | 16 | 69.125 |
| fresh-low-star | 1,077 | 16 | 67.312 |
| Chinese | 1,144 | 16 | 71.500 |
| Persian | 1,052 | 16 | 65.750 |
| **Total** | **5,308** | **80** | **66.350** |

- The five rounds yielded 11,692 unique source candidates: 8,786 README candidates and 2,906 tree candidates. Candidate-producing repository counts by round were 277, 235, 271, 222, and 285; these are per-round counts and may include the same repository in multiple rounds.
- README probes completed 500/500 in every round (2,500 total); recursive Tree probes completed 150/150 in every round (750 total). There were zero probe failures, no raw-content or Core API rate limits, and no search round stopped for rate limiting.
- Core API preflight reported 4,995/5,000 remaining before each scan, reserved 1,200 requests, and allowed the 150 Tree probes. Search API remaining was 14 after each round.
- Active-source selection totalled 1,375 URLs across the five independent rounds (375, 218, 324, 220, and 238). The per-round selections represented 85, 42, 63, 43, and 43 unique repositories, respectively. The registry stayed at its 10,000-record cap in every round.

#### Quality-evidence gap and interpretation

- All 1,375 selected source entries were in the `under_7d` registry-age cohort and had `unmeasured` transport evidence. Selection diagnostics reported zero scored sources, zero productive retained sources, and zero mean evidence samples. The path-family breakdown is heuristic metadata, not proof of protocol or connectivity.
- This window measured 5,308 incremental repositories over 80 requests (66.350/request), compared with 5,441 over 80 (68.013/request) in §14.18. That is a modestly lower discovery rate in this sample; different GitHub search windows do not establish a causal ranking or schedule regression.
- The discovery-only workflow does not collect proxy configs, run Light validation, or measure 9 MiB sustained usability. Do not treat repository, candidate, or active-source counts as usable proxy yield. Do not change quotas or ranking on this discovery-only evidence.

#### Remaining acceptance and rollout state

- Re-run the separate read-only source-to-Light benchmark on this implementation across comparable windows. Capture unique candidate configs, transport-tested configs, 9 MiB tested/passed configs, fractional source credit, exclusive/shared passes, and final selected yield with explicit denominators across multiple runs.
- Validate source freshness/content-change probes, reversible quarantine and recovery, pruning, and source/repository diversity using the E2E multi-run evidence. Keep unmeasured transport evidence as a visible gap until the collection/Light funnel populates it.
- **Phase 3 remains IN PROGRESS and is not accepted. Phase 4 remains blocked.** The all-phases deployment freeze remains ACTIVE.
- All implementation and handoff changes remain on `test`. Live `main` HEAD at this update is `de76869a97a1189fc70586fac0cbcd273ca313c7`; no PR, merge, promotion, production Update Configs dispatch, subscription publication, or main-branch change was initiated.



### 14.21 Phase 3 comparable end-to-end usable-yield runs 23–24 — 2026-12-22

Both read-only E2E runs used the same implementation tree (the signed tree at `7cafd9db9c1f6dabb867fd0238bb39c6ba0fd2ea`). Each run independently discovered and collected sources, mapped candidate configs to source URLs, exercised transport, and ran Light's 9 MiB sustained-stream validation and selection. Both ran in isolated scratch worktrees; neither published or changed repository subscription files.

#### Per-run funnel

| Metric | Run 23 — workflow `50922677010` | Run 24 — workflow `50922906342` |
|---|---:|---:|
| Active source URLs | 248 | 346 |
| HTTP-eligible collected configs | 2,000 | 2,000 |
| Light input candidate configs | 6,981 | 8,659 |
| Candidate configs with multi-source attribution | 3,169 | 5,937 |
| Candidate configs without source attribution | 0 | 0 |
| HTTP-prevalidated configs | 6,708 | 8,150 |
| Full-path tested / verified | 286 / 228 | 268 / 231 |
| Transfer-stability tested / passed | 450 / 438 | 450 / 437 |
| 9 MiB sustained tested / passed | 274 / 228 | 255 / 231 |
| Sustained pass rate | 83.2% | 90.6% |
| Fractionally attributed sustained passes | 223.0 | 225.0 |
| Exclusive sustained passes | 113 | 58 |
| Shared sustained-pass source occurrences | 288 | 523 |
| Final selected / target | 194 / 200 | 195 / 200 |
| Selection shortfall | 6 | 5 |
| Fractionally attributed selected configs | 189.0 | 189.0 |
| Sources with sustained tests | 31 | 83 |

#### Two-run aggregate

- 529 unique configs entered the 9 MiB sustained test denominator; 459 passed (86.8% combined).
- 389 configs were selected against a combined target of 400; the remaining shortfall is 11. Neither run reached the target.
- Fractional source credit totals 448.0 sustained passes and 378.0 selected configs across the two runs. There were 171 exclusive pass counts and 811 shared pass-source occurrences. These are additive per-run attribution observations, not unique cross-run source counts.
- The measured-source count sums to 114 run-level source observations (31 + 83), not 114 proven distinct URLs across both runs.
- Both runs mapped every Light candidate config to at least one source URL. The multi-source mapping counts are per run; a config shared by several source URLs is counted once in the unique config denominator and fractionally among its sources.

#### Interpretation and remaining evidence

- Run 24 had a higher sustained pass rate (90.6% vs 83.2%) and one more selected config (195 vs 194), but both runs remained 5–6 below the 200 target. Two observations are not enough to claim stable yield improvement or to tune thresholds.
- The large difference in candidate count and measured-source count shows material run-to-run variation in source composition. Keep explicit denominators and fractional attribution; do not use raw source URL totals as usable yield.
- These E2E artifacts do not expose source-level freshness transitions, reversible-quarantine recovery counts, or registry-pruning decisions. Those remain separate source-registry evidence requirements; unit tests alone do not prove live recovery/pruning behavior.
- A third comparable E2E run is triggered by this handoff update. Continue the same read-only workflow and aggregate-only artifact policy. Do not lower the selection minimum, relax validation, increase quotas, or publish to improve the 200-config target.

**Phase 3 remains IN PROGRESS.** The current E2E sample has two runs and a combined 459/529 sustained-pass result, but the 200-config target was missed in both runs and live source-freshness/quarantine-recovery/pruning evidence is still incomplete. Phase 4 remains blocked; the all-phases deployment freeze remains ACTIVE.

#### Rollout and branch state

- Implementation and benchmark evidence remain on `test`. Live `main` HEAD at this update: `fd59d05e31883fc42c787f81bade7c491281e370`. No PR, merge, promotion, production Update Configs dispatch, or subscription publication was initiated.
- No local Git worktree is mounted in this environment; the GitHub `test` ref and exact commit diff were inspected before this handoff-only change.

### 14.23 Instrumented source-lifecycle and usable-yield run 49 — 2026-12-22

#### Exact-SHA verification

- Signed implementation SHA: `22e0f52bdc9ea9cc44068f29f0faa8919e2ba030`.
- Read-only E2E workflow run [`51021774664`](https://github.com/rekt0ro/ProxyRift/actions/runs/51021774664), run number 49, completed successfully. Environment preparation, isolated scratch worktree, discovery, collection/transport, 9 MiB sustained validation, aggregate-only report creation, artifact upload, and scratch cleanup all passed.
- Aggregate-only artifact: `phase3-usable-yield-51021774664-1`. No raw proxy URIs, credentials, source maps, registry, or subscription outputs were included; no publication or repository worktree mutation occurred.
- Exact-SHA functional CI run [`51021774577`](https://github.com/rekt0ro/ProxyRift/actions/runs/51021774577) succeeded on the same signed SHA. `cargo fmt --all -- --check`, all 613 Rust tests, Clippy with `-D warnings`, Python/Ruby tests, workflow-policy checks, and the eight consumer-contract golden fixtures passed.
- The dependent five-round source-discovery benchmark was **skipped by its opt-in workflow condition**: this push message did not contain `[phase3-discovery-benchmark]`. This was not an API-budget failure. The next handoff-only commit uses the required marker to run that separate read-only benchmark.

#### Source-to-Light usable-yield funnel

| Metric | Run 49 |
|---|---:|
| Active source URLs | 214 |
| Repositories searched | 500 |
| New source URLs | 193 |
| HTTP-eligible collected configs | 2,000 |
| Light candidate configs | 7,197 |
| Candidate source URLs mapped | 52 |
| Candidates with multiple source URLs | 3,967 |
| Candidates without source attribution | 0 |
| HTTP-prevalidated configs | 6,897 |
| Full-path tested / verified | 229 / 198 |
| Transfer-stability tested / passed | 450 / 444 |
| 9 MiB sustained tested / passed | 223 / 198 |
| Sustained pass rate | 88.8% |
| Fractionally attributed sustained passes | 198.0 |
| Exclusive sustained passes | 117 |
| Shared sustained-pass source occurrences | 188 |
| Final selected / target | 159 / 200 |
| Selection shortfall | 41 |
| Fractionally attributed selected configs | 159.0 |
| Sources with sustained tests | 24 |

- The final selection of 159 is above the existing Light publication minimum of 50, but it did not reach the 200 selection target. Do not lower the minimum or relax hard validation to close the 41-config shortfall.
- The selected output distribution was VLESS 102, VMess 38, Shadowsocks 18, and Trojan 1; backend routing was sing-box 61 and fallback 98. These protocol/backend counts sum to the 159 selected configs.
- Transport coverage used a separate denominator: 16,977 configs planned and probed, including 16,298 TCP configs across 9,734 unique TCP endpoints and 679 non-TCP configs; 12,781 configs were reachable (75.3%). This is not the 9 MiB sustained denominator.
- Source attribution covered all 52 mapped source URLs. The 198 unique sustained passes received 198.0 fractional source credits; shared-source occurrences are not additional unique passing configs.

#### Live source freshness, diversity, and registry lifecycle

- Discovery selected 214 active sources from a registry at its 10,000-record cap. The registry had 800 known refresh candidates, pruned 193 records, and remained at 10,000 records after replacement/refresh. The active-source cap was 600.
- Active sources represented 37 unique repositories. All 214 were in the under-7-day registry-age bucket; all 214 still had unmeasured source-level transport evidence. None qualified as a proven-core source or a productive retained source in this run; all 214 remained unscored/unknown at source-selection time.
- Search-lens evidence was present for 138/214 active sources; 76 had no recorded lens evidence. Per-lens source counts were protocol 51, sources 20, fresh-low-star 44, Chinese 14, Persian 46. These lens counts overlap because one source can carry multiple lens labels; they are not meant to sum to the active-source denominator.
- The registry reported 701 quarantined sources: 697 repeated-empty and 4 low-quality. No manual overrides were used.
- Collection checked 314 sources, initialized 209 fingerprints, observed 74 changed fingerprints, recorded 3 transient fetch failures and zero permanent failures. Of 100 stale-content probes, 26 were unchanged and 74 changed and were re-enabled for collection.
- No reversible-quarantine recovery or retired-source reactivation was observed in this run. That is a measured zero for this sample, not proof that recovery is absent or broken. The live recovery/pruning behavior still needs repeated observations under different source outcomes.

#### Labeled path-classifier fixture

- The curated path-classifier fixture contains 17 positive source paths and 22 labeled noise paths.
- Exact fixture result: 17 true positives, 0 false positives, 0 false negatives, and 22 true negatives; fixture precision 100%, recall 100%, and false-positive rate 0%.
- This satisfies the fixture gates (precision at least 95%, recall at least 90%, false-positive rate at most 5%). These are curated fixture results, not estimates of precision/recall over all GitHub repositories.

#### Baseline comparison and acceptance interpretation

- Earlier comparable usable-yield runs 23–25 used the same selection/validation implementation tree; the only tree change between runs 24 and 25 was this handoff document. Their aggregate baseline was 691/791 sustained passes (87.4%) and 589/600 selected against three 200-config targets (11 total shortfall). These baseline measurements remain separate from run 49's instrumented-build observation; the run 49 source-lifecycle counters were not present in the older artifacts.
- Run 49 provides the first complete live measurement of the newly exported lifecycle fields, search-lens coverage, transport coverage, and selected protocol/backend distribution. It is one observation of those new counters, not yet multi-run lifecycle evidence.
- The result shows useful stale-content refresh: 74/100 stale probes had changed content and were re-enabled. It also shows important gaps: 76 active sources lacked search-lens evidence, all active sources were unmeasured for source-level transport, there were no proven-core sources, and no reversible-quarantine recovery was observed.
- Continue at least two more comparable E2E observations on this instrumentation, with explicit denominators for changed content, stale-probe reactivation, reversible-quarantine recovery, retired-source reactivation, registry pruning, source/repository diversity, transport outcomes, sustained passes, and final selection. Compare per-lens discovery yield/request using the separate five-round discovery benchmark.
- Do not aggregate additive source-attribution counts across runs as unique global sources, and do not infer a production-wide population from one Actions-runner vantage.

**Phase 3 remains IN PROGRESS and is not accepted.** Run 49 completed end-to-end with 198/223 sustained passes and 159/200 selected, but the current instrumentation has only one live lifecycle observation and the five-round discovery benchmark on this SHA was not opted in. Phase 4 remains blocked. The all-phases deployment freeze remains ACTIVE.

#### Rollout and branch state

- All changes remain on `test`. Live `main` HEAD at this update: `2c75c2d0c8a8b8b610f196d03195535c64d7847f`. No PR, merge, promotion, production Update Configs dispatch, subscription publication, or `main` change was initiated.
- No local Git worktree is mounted in this environment; the GitHub `test` ref and exact commit diff were inspected before this handoff-only update.


### 14.24 Phase 3 benchmark source-state correction — 2026-12-22

#### Cause of the invalid discovery-only evidence

- The five-round discovery benchmark run 2845–2849 completed its API/search/probe work, but seeded the test branch's subscriptions/source-registry.json rather than the current production registry. The test snapshot was older than the production snapshot; the active set consequently reported all selected entries as under-seven-day and transport-unmeasured, with zero scored/productive-retained sources.
- Those search and candidate counts remain valid observations of that run's discovery volume and API-budget behavior. Its active-source composition and selection-quality diagnostics are **not valid acceptance evidence** for the current production registry lifecycle. Do not treat this as proof that source ranking is broken.

#### Read-only production snapshot correction

- Both Phase 3 benchmark workflows now fetch the latest main commit at run time, archive only its tracked subscriptions/ directory into a runner-temporary directory, and validate source-registry.json before using it. They do not check out, write, commit, or publish to main.
- The validator requires schema version 1, a non-empty source object, a valid 40-character production commit SHA, a positive integer updated_at, no future timestamp, and registry age no greater than 7,200 seconds. If the production snapshot is stale or malformed, the benchmark fails closed rather than silently reverting to stale test state.
- The E2E benchmark replaces only its isolated scratch worktree's subscriptions/ directory with the production snapshot and removes any test-branch sources.txt before discovery. The five-round discovery benchmark temporarily seeds the production registry and stale-probe state, removes the test-branch source list, then restores every generated test-worktree file on exit.
- Both aggregate reports record production commit SHA, registry timestamp, registry age at benchmark start, and source-record count. No raw source URI, proxy config, credential, source map, registry contents, or subscription payload is added to the artifact.
- Added unit cases for fresh, boundary-age, stale, future, malformed-schema, empty-source, invalid-timestamp, and malformed-commit inputs; extended workflow assertions for read-only permissions, main-snapshot seeding, restoration, and report provenance.

#### Acceptance state and branch safety

- This correction repairs the evidence input; it does not itself pass Phase 3 acceptance. Continue with comparable E2E observations on the same implementation tree, and evaluate sustained usable yield, final selected yield, stale-content transitions, quarantine recovery, retired-source reactivation, pruning, and source/repository diversity using explicit denominators.
- Phase 3 remains **IN PROGRESS** until those live multi-run acceptance requirements pass. Phase 4 remains blocked.
- Phase 0, Phase 1, and Phase 2 remain accepted under the later superseding entries; this update does not reopen them.
- All changes remain on test. The production snapshot is read-only benchmark input; no production Update Configs dispatch, subscription publication, PR, merge, or main-branch change is authorized or performed.
- No local Git worktree is mounted in this environment; GitHub branch/ref state and the exact changed-file set were inspected before mutation.


### 14.25 Phase 3 selection-floor clarification and instrumented run 59 — 2026-12-22

#### Selection target versus acceptance floor

- The Light benchmark's `selection_target: 200` / `LIGHT_SELECTION_LIMIT=200` is a benchmark target/cap for reporting headroom. It is **not** a Phase 3 acceptance gate and is not a requirement that every run select 200 configs.
- The existing Light minimum-viability / publication floor is **50 selected configs**. A read-only E2E run selecting more than 50 is above the required floor. Do not mark Phase 3 failed, hold acceptance open, or schedule extra runs solely because the run selected fewer than 200.
- The selection count remains a diagnostic metric and must always be reported with the target and actual value. Keep hard validation, existing quality rules, and all quotas unchanged; do not lower gates or inflate output to chase 200.
- This clarification supersedes any earlier interpretation in §14.21, §14.23, or §14.24 that treated missing 200 as a Phase 3 acceptance failure. The historical per-run counts and shortfalls remain factual measurements, not acceptance failures.
- Phase 3 acceptance is governed by the master Phase 3 gate: protocol/source diversity is not materially lost; proven sources remain protected from timestamp-only eviction; unknown data does not become an artificial positive score; API quota and runner cost remain bounded and observable; and source ranking improves unique usable yield **or provides a justified exploration benefit**. The multi-run source-lifecycle evidence requested in §14.23–§14.24 remains necessary. The 50 floor is necessary for minimum viability but does not, by itself, waive those source-intelligence criteria.

#### Instrumented E2E run 59

- Signed implementation SHA: `7db649c66c0c576d6876ce6c46e827ce927d67be`.
- Read-only E2E workflow run [`51046534493`](https://github.com/rekt0ro/ProxyRift/actions/runs/51046534493) completed successfully and uploaded aggregate-only artifact `phase3-usable-yield-51046534493-1`. Production source-state input was `main` SHA `8382c18d03082f1589b29dc512623bd3e06093f6`, registry age 1,553 seconds, 10,000 records.
- Funnel: 294 active sources; 2,000 HTTP-eligible collected configs; 4,656 Light candidates; 4,261 HTTP-prevalidated; 253 sustained tests, 242 passes (95.65%); **171 selected**, above the required 50 floor. The 200 figure is shown only as the diagnostic target; the 29 difference is not an acceptance failure.
- Attribution: 223 mapped source URLs; 0 candidates without attribution; 162 sources with sustained tests; 176.0 fractional sustained-pass credits; 15 exclusive passes; 1,703 shared pass-source occurrences; 149.0 fractional selected-config credits.
- Source lifecycle: 100 stale probes, 73 content changes/reactivations; 210 changed fingerprints; 394 sources checked; 74 new sources; 74 registry records pruned while the registry remained at 10,000; 88 proven-core sources; 168 scored / 126 unknown active sources; 149 productive retained sources; 70 distinct repositories across 294 active sources.
- Active-source age mix: 213 under 7 days, 38 in 7–30 days, 43 over 30 days. Transport evidence: 168 acceptable, 126 unmeasured. Search-lens evidence: 165/294 active sources had coverage. The registry reported 736 quarantined sources (718 repeated-empty, 5 low-quality shown in the selection diagnostic; the remaining aggregate categories are retained in the artifact).
- Recovery counters: reversible quarantine `checked=0, recovered=0, not_recovered=0`; retired sources `checked=0, reactivated=0, not_reactivated=0`. These are zero-denominator observations: no recovery attempt was selected in this run. They are not evidence of a failed recovery, and they do not prove live recovery behavior. The cooldown/recovery regression test remains required CI evidence.
- The E2E workflow succeeded, but CI run [`51046534496`](https://github.com/rekt0ro/ProxyRift/actions/runs/51046534496) for the same SHA failed to compile the new retirement-recovery test because two selector functions were missing from its `use super` imports. The import fix is now included in the following commit; it does not change production behavior.
- The first retry on the corrected import block failed in E2E setup because rustfmt required the import list to be reflowed. No source collection or Light validation was run in that failed attempt; it contributes no E2E observation.

#### Remaining Phase 3 work and run policy

- Keep run 59 as the second instrumented lifecycle observation after run 49; obtain at least one further comparable successful E2E run on the corrected, signed instrumentation tree. Do not count setup failures as observations.
- Use the next successful E2E report to confirm source freshness/content-change behavior, pruning, source/repository diversity, transport outcomes, sustained-pass rates, and selected output remains above the 50 minimum. Treat recovery denominators as unavailable when no recovery candidate was checked; validate recovery mechanics with CI regression tests and do not invent nonzero live attempts.
- Complete the separate five-round discovery benchmark on the corrected tree and compare per-lens incremental repositories/request with the prior valid production-seeded window. Discovery counts are not usable-config counts.
- Do not require 200 selected configs. Do not relax hard validation, lower the 50 minimum, increase quotas, or modify the production Update Configs path. Phase 4 remains blocked only until the actual Phase 3 source-intelligence acceptance criteria above are evidenced and verified.
- All implementation and handoff updates remain on `test`; `main` remains `8382c18d03082f1589b29dc512623bd3e06093f6`. No PR, merge, promotion, production Update Configs dispatch, or publication was initiated.



### 14.26 Phase 3 acceptance closeout — 2026-12-22

#### Decision and scope

- **Phase 3 is accepted and closed on `test` based on the existing implementation, regression coverage, and completed evidence below.** This closeout supersedes prior “Phase 3 remains IN PROGRESS” statements and the additional-run requests in §14.23–§14.25.
- The Light selection floor is **50 selected configs**. The `selection_target: 200` / `LIGHT_SELECTION_LIMIT=200` value is only a target/cap for reporting headroom, not an acceptance requirement. Run 49 selected **159** and run 59 selected **171**; both satisfy the 50 minimum. No quality threshold, quota, publication floor, or validation rule is lowered to reach 200.
- No additional E2E or discovery benchmark is required to close Phase 3. Do not schedule benchmark runs solely to approach 200, repeat already-passing results, or satisfy the former self-imposed run count. The current evidence is sufficient for the actual master Phase 3 acceptance gate.
- **Phase 4 has not started.** Do not begin Phase 4 planning, implementation, model work, or workflow changes until the user clarifies the separate prerequisite they explicitly reserved for discussion before Phase 4.
- The final ordinary CI check on the signed closeout SHA remains a repository correctness gate; it is not a request for another Phase 3 benchmark. Do not report that CI passed until that check actually completes.

#### Evidence against the master Phase 3 gate

- **Usable yield and minimum viability:** signed E2E run 49 completed with 198/223 sustained 9 MiB tests passing (88.8%) and 159 selected. Signed E2E run 59 completed with 242/253 sustained tests passing (95.65%) and 171 selected. Both outputs are comfortably above the 50 minimum; the 200 target shortfall is not a failure.
- **Source attribution and ranking:** run 49 and run 59 export source attribution and fractional/exclusive/shared pass accounting. Run 59 mapped 223 source URLs, had zero candidates without source attribution, and recorded 149.0 fractional selected-config credits. The benchmark keeps unique passing configs separate from shared-source occurrences.
- **Discovery breadth and exploration:** the five-round discovery run 2820–2824 covered 80 repository-search requests, with 16 requests allocated to each of five lenses. It found 5,308 incremental repositories across those rounds (protocol 929, sources 1,106, fresh-low-star 1,077, Chinese 1,144, Persian 1,052). This is discovery yield, not usable-config yield. The older 2845–2849 run's search-volume observations remain valid, but its test-registry-seeded active-source composition is excluded from lifecycle-quality conclusions as documented in §14.24.
- **Freshness and content changes:** run 49 observed 74 changed/reactivated sources among 100 stale-content probes. Run 59 observed 73 among 100 stale probes and 210 changed fingerprints. These are observed content transitions, not inferences from timestamps alone.
- **Registry protection, pruning, and diversity:** run 49 pruned 193 registry records while the registry remained at its 10,000-record cap and covered 37 repositories. Run 59 pruned 74 records while retaining the 10,000-record cap; it measured 88 proven-core sources, 149 productive retained sources, and 70 distinct repositories across 294 active sources. The active-source report separates measured evidence from unknown state rather than treating unmeasured sources as proven positive.
- **Transport and discovery coverage:** run 59 recorded 168 active sources with acceptable transport evidence and 126 unmeasured, plus search-lens evidence for 165/294 active sources. Unmeasured remains explicitly unknown; it is not promoted to a positive score.
- **Quarantine and recovery:** retired-source recovery after its cooldown is covered by the regression test `permanently_retired_sources_reenter_active_selection_after_cooldown`. A file-backed integration test also executes the actual collection-result recording path against a temporary registry: it verifies recovery of a retired source, recovery from reversible quarantine, persistence of cleared quarantine state, and a failed retry remaining quarantined; it asserts the checked/recovered/not-recovered counters for both classes. The historical lifecycle-metrics parser tests validated denominator reconciliation at closeout; that benchmark-only parser suite is removed with its unused reporting helper in this cleanup. Run 59 selected no live recovery candidates (zero denominator), so it is not claimed as a live recovery success or failure. That measurement limitation is explicit and does not invalidate the tested recovery path.
- **Path classification:** the curated path-classifier fixture recorded 17 true positives, zero false positives, zero false negatives, and 22 true negatives. These are fixture results, not a claim about population-wide precision.
- **Quota, cost, and isolation:** the historical Phase 3 evidence was collected with GitHub Core API budget preflights, fixed per-run search/scan budgets, active-source and registry caps, read-only permissions, isolated scratch worktrees, aggregate-only artifacts, and cleanup. Both benchmark runners and their dedicated support scripts/tests are removed by this follow-up. No production publication path was invoked.

#### Workflow isolation and branch safety

- At closeout, the two read-only Phase 3 benchmark runners were restricted to `test`; neither existed on `main`. This follow-up removes both runners and their dedicated helper scripts/tests because Phase 3 is accepted and no further benchmark is required.
- The ordinary `validate.yml` workflow remains in place for source, script, Rust, consumer-contract, and repository-integrity checks. No optional Phase 3 benchmark job remains.
- The closeout commit message did not launch another benchmark. With both runners removed, subsequent commits cannot trigger a Phase 3 benchmark. No Phase 3 benchmark is to be added to, dispatched on, or run from `main`.
- At this closeout audit, `main` HEAD was `53634d0144a46cacad3cd12e13e19319b090196f`; the separate routine subscription refreshes on `main) are not Phase 3 promotion. All Phase 3 implementation and handoff work remains on `test`.
- No Phase 4 work, PR, merge, promotion, production Update Configs dispatch, or subscription publication is authorized by this closeout. The all-phases deployment freeze remains active.

### 14.27 Retired native scoring-runtime removal — 2026-12-22

#### Scope and implementation

- This is a separate security cleanup after the Phase 3 closeout in §14.26. It does not reopen Phase 3, authorize another Phase 3 benchmark, or start Phase 4.
- Removed the retired native scoring dependency and its transitive lockfile packages, its shared-library installer, and obsolete model-report and artifact tooling.
- Replaced the retired native scorer with `SpeedRankingScores`, a deterministic pure-Rust historical prior. It ranks using recent validated throughput observations for the exact candidate and its structural family, with the recent median as the cold-start fallback. It does not train a new ML model or load external model artifacts.
- Retained the privacy-conscious speed-observation dataset and feature extraction so measured history remains available to the fallback. Readiness metadata now describes speed-history coverage, not model readiness.
- Removed native-runtime installation from validation and update workflows, along with obsolete scoring-report and artifact steps. The update summary reports history-prior coverage and explicitly states that no trained ML model is used.
- Strict consumer validation, transfer validation, sustained-stream gates, publication quotas, and selection rules are unchanged. The speed score remains a ranking signal, not a validation result.
- The paragraph about the retired native scorer had already been removed from `SECURITY.md`; this cleanup leaves that file untouched.
- All implementation changes remain on `test`. `main` is untouched. No Phase 3 benchmark, production update, PR, merge, or promotion was initiated.

#### Verification

- Behavior-level unit coverage exercises historical exact/family blending, bounded ranking scores, structural feature compatibility, and score-report versioning and coverage. The temporary repository-wide string-scan guard is removed; it is not part of CI.
- Ordinary CI is the final verification gate for this cleanup. Record its result against the exact completed commit; optional Phase 3 benchmarks are no longer part of verification.

### 14.28 Phase 4 ML Intelligence V2 shadow implementation — 2026-12-22

#### Authorization and boundary

- The user's explicit instruction to start Phase 4 supersedes the earlier hold on Phase 4 planning in §14.26 for this test-branch implementation. This starts the phase as **IN PROGRESS**; it does not mark the phase accepted or satisfy a production-activation gate.
- The separate prerequisite mentioned in §14.26 was not specified in the checked-in handoff. No production model activation, selection integration, workflow dispatch, subscription publication, PR, merge, or promotion is included in this implementation.
- All work remains on `test`. The current `SpeedRankingScores` historical throughput prior remains available and unchanged as a separately reported baseline/fallback. No native LightGBM runtime or dependency is reintroduced.

#### Shadow evaluator

- Added a standalone pure-Rust `ml_intelligence_v2` evaluator and CLI. It reads only Observation V2 records through `ObservationStore::from_env(...)` and `ObservationStore::read(...)`, so HMAC verification, retention, timestamp, identity, and stage-order validation remain the gate before records reach the evaluator.
- Added three supervised classification tasks: transport connectivity, strict validation usability, and sustained 9 MiB stream usability. Only direct-probe, stage-level records are eligible. Deterministic candidate/proxy failures against a known healthy target (or explicitly local rejection) may be negative labels. `Unknown`, `NotTested`, target outage/rate limiting, measurement error, core failure, synthetic, derived-selection, reused-precheck, and per-attempt sidecars are excluded rather than mislabeled.
- A sustained-stream positive label requires a completed 9 MiB measurement. Throughput, median latency, and jitter regressors use only direct, healthy, measured 9 MiB stream passes.
- The fixed 55-element feature schema uses 53 structural protocol/backend/transport/security/port and known probe/target profile indicators plus the recorded historical speed-prior score and an explicit history-availability bit. It excludes outcome, failure category, candidate/source/target identifiers, timestamps, measured output metrics, and probe-vantage fields from model features.
- Classifiers use candidate-grouped chronological train/calibration/test cohorts and remove any run ID that crosses a partition. Reports separately score source-disjoint and target-disjoint test subsets. Models use logistic regression with a separate Platt calibration cohort; regressors use regularized ridge regression on log1p targets.
- Reports include dataset exclusions and coverage, cohort sizes/time bounds, Brier score, log loss, ECE, precision/recall/F1, Wilson lower confidence bounds, PR-AUC, precision@top-10%, confusion counts, global/protocol/source prior comparisons, source/target/endpoint-disjoint metrics, same-candidate top-10 comparison with the history-backed speed prior, subgroup metrics, regression MAE/RMSE, top-10 throughput lift, model version, feature schema, dataset fingerprint, and model weights.
- Model weights are emitted only in the aggregate shadow report. No model is wired into candidate ordering, eligibility, quota, validation, or publication. Insufficient data means `not_ready` and no model artifact; it is not replaced with synthetic training data.

#### Evidence limitations and remaining gates

- The checked-in `subscriptions/light-training.jsonl` has 15,297 rows, 72 runs, and 4,530 candidates, but all 15,297 rows are positive for strict/transfer/stream. It is a success-only throughput-history dataset, not a balanced classifier corpus; the evaluator deliberately does not import it as supervised labels.
- The 12 most recent successful production `Update Configs` runs inspected at kickoff had no `observation-v2` artifact. Therefore this kickoff has no representative live signed Observation V2 corpus on which to establish calibrated holdout improvement. CI-controlled fixtures are not population evidence and are not used to claim acceptance.
- The historical speed prior is now attached to signed Observation V2 records as a bounded score plus a keyed history-availability bit. The evaluator compares top-10 usability utility and throughput lift against that prior on the exact same test candidates with confirmed candidate/family history; neutral median-fallback scores are excluded. Phase 4 acceptance still requires sufficient representative live overlap and repeated holdout windows.
- Stability labels are derived only from a direct reconnect in a different run 25–35 minutes after a completed 9 MiB pass for the same candidate/source, with no intervening failure or ambiguous evidence. Train labels must be available before the first calibration prediction; calibration labels must be available before the first test prediction. Representative scheduled follow-up coverage is still required. Regional predictors remain deferred pending opt-in coverage and privacy review; regional metadata is not a feature.
- Phase 4 acceptance still requires representative positive and negative signed observations, repeated chronological/candidate/run/source/target/endpoint holdouts, label-maturity-safe delayed stability evaluation, calibrated improvements against the matched speed-prior and protocol/global baselines, adequate independent sample counts, no material subgroup regression, sufficient follow-up coverage, and a reviewed activation/fallback policy. Until those gates are evidenced, this remains a shadow-only research path.
- The normal CI gains a no-data CLI smoke test. The Phase 4 evaluator is not invoked by the production Update Configs workflow and no production run is dispatched by this addendum.

#### Implementation completion checkpoint — 2026-12-22

- **The Phase 4 implementation scope on `test` is complete and verified.** Signed test HEAD: `f719a6c671e4946f25c530924115a944769366ce`.
- The existing ordinary CI workflow `validate.yml` completed successfully for that exact SHA: run `51131316259`. Format check, consumer-contract fixtures, Rust tests, ML no-data CLI smoke test, Clippy, whitespace validation, and clean-worktree verification all passed. Rust test output: 429 library tests, 83 binary tests, and 3 additional tests passed; no failures. The Sign commits workflow also completed successfully for the same SHA (run `51131316468`).
- The implementation includes the 55-feature shadow evaluator, HMAC endpoint-family holdouts, history-backed matched `SpeedRankingScores` comparison, minimum sample/class coverage gates, candidate/run/source/target/endpoint leakage controls, latest-per-candidate cohort deduplication, and a delayed stability classifier with base-time prediction and label-maturity-safe train/calibration/test partitions. No production ranking, eligibility, quota, validation, or publication behavior is changed.
- The global product-first/workflow-discipline rule in §3 remains authoritative. No new GitHub Actions workflow or duplicate CI was added; verification used the repository's existing `validate.yml`.
- **Formal Phase 4 acceptance remains BLOCKED and Phase 4 stays IN PROGRESS.** Current `main` HEAD at this checkpoint is `aa18553cc34f560b6dd98164ace6b662b6045853`. Its only changes since `32ff5484fe081c188a936b8efef869707b39520d` are routine `subscriptions/*` refresh outputs. The current production `update.yml` still does not pass `PROXYRIFT_OBSERVATION_HMAC_KEY`, and the current production `finalize-update` action still does not archive a redacted Observation V2 artifact. Therefore the currently deployed production path is not producing the signed, reusable corpus required to establish representative model improvement or delayed stability.
- Do not bypass the all-phase deployment freeze, dispatch production Update Configs using `test` code, promote Phase 4 code to `main`, or invent training labels from fixtures. Formal acceptance requires a permitted deployment path that produces representative signed positive/negative observations, repeated independent holdouts, calibrated improvement over matched speed-only and protocol/global baselines, adequate subgroup coverage, real 25–35 minute follow-up pairs, and an approved activation/fallback policy.


### 14.29 Phase 4 signed-observation history restoration — 2026-12-22

#### Test-branch implementation

- Added `scripts/update/sync_observation_v2.py` and wired its restore step into the test-branch `update.yml` before the first transport probe. The restore is best-effort: missing credentials, unavailable history, or artifact/API errors do not block collection.
- The restore selects only a prior, unexpired, same-repository artifact from `main` within the seven-day retention window, with the expected run/attempt naming and current HMAC key identifier. It bounds archive/store sizes, rejects unexpected ZIP paths or contents, and writes the restored store atomically. Observation records still pass the Rust ObservationStore HMAC and record-integrity checks when read.
- Added focused tests for Rust/Python key-ID parity, latest eligible main artifact selection, rejection of a different key and ZIP path traversal, existing-store idempotency, absent history, and non-blocking API errors.
- The exact test HEAD `a746e1cf8ebb22e8c22f0269e4aba8811ca31604` passed the existing CI workflow in run `51134898732` and Sign commits in run `51134898811`. Both runs completed successfully on that exact SHA. No new workflow or duplicate CI was introduced.

#### Live artifact inventory and acceptance impact

- A live Actions artifact inventory across all 1,111 listed artifacts found **zero** artifacts matching the production rolling name `observation-v2-{run_id}-{run_attempt}`. It found 60 `observation-v2-controlled-*` artifacts; these are controlled CI evidence and are not representative production observations, so they are excluded from model training and Phase 4 acceptance.
- Current `main` still does not pass `PROXYRIFT_OBSERVATION_HMAC_KEY` to the collector and does not upload the redacted rolling Observation V2 store. The new restore step therefore has no qualifying production artifact to restore at present; it prepares continuity once such an artifact exists but does not itself create representative data.
- **Formal Phase 4 acceptance remains BLOCKED; Phase 4 remains IN PROGRESS and Shadow-only.** No model activation, ranking/selection integration, production workflow dispatch, subscription publication, main-branch change, PR, or merge was performed. The all-phase deployment freeze remains active.
- Next acceptance evidence must come from a permitted read-only/live observation path or a later separately authorized production rollout, with signed positive and negative direct-probe records, repeated leakage-resistant holdouts, mature reconnect follow-ups, baseline improvement, and subgroup coverage. Do not substitute controlled fixtures or the success-only Light training history.

### 14.30 Phase 4 read-only capture path and Phase 5 readiness — 2026-12-22

#### Branch-isolated Observation V2 history

- Supersedes the earlier main-only restore description in §14.29 for the test-branch implementation. The restore helper now allowlists main and test, and selects prior artifacts only from the exact current branch, repository, run sequence, retention window, and HMAC key ID. A test run cannot restore main observations, and a main run cannot restore test observations.
- Added a regression test that places newer main artifacts around a prior test artifact and verifies that a test restore selects only the test artifact. The existing main-branch restore test continues to verify main-to-main continuity. Unsupported branches fail closed without querying artifact history.

#### Opt-in, read-only capture mode on test

- Added an explicit boolean workflow_dispatch input observation_only, defaulting to false. The dedicated Observation-only Capture job runs only when the input is true and the selected ref is exactly refs/heads/test. Selecting this mode on another branch skips both normal collection and the observation job; it cannot silently fall through to a production run.
- The ordinary collect, cache-cleanup, and update-status jobs are skipped in observation-only mode. The observation job has contents: read and actions: write only; it has no commit-status permission. It does not encode subscriptions, prepare published outputs, publish generated changes, persist Light learning state, or clean up shared caches.
- The observation job performs source discovery, same-branch Observation V2 restore, transport probing, Light validation measurement, and the standalone ML Intelligence V2 shadow evaluation. It fails closed unless the evaluator confirms that at least one signed Observation V2 record was loaded and verified.
- The shared prepare action now accepts save_caches, defaulting to true to preserve normal workflow behavior. Observation-only mode explicitly sets it to false; cache restore remains available, but all cache-save steps are gated off. The build contract also verifies that the ml_intelligence_v2 executable is present.
- The only intended persistent outputs from this mode are the HMAC-signed Observation V2 JSONL store and the aggregate ML Intelligence V2 shadow report, each uploaded as a seven-day Actions artifact. No raw proxy URI, subscription output, source map, or raw Light validation report is uploaded by this job. The runner's checked-out workspace and temporary measurement files are ephemeral.
- The run summary records the code SHA, verified-record count, direct-probe count, evaluator acceptance status, classifier/regressor readiness, stability status, and baseline identity. Missing or invalid PROXYRIFT_OBSERVATION_HMAC_KEY causes an early failure rather than unsigned collection.

#### Baseline provenance and production separation

- The observation-only path is deliberately confined to test. Its recorded baseline is the test branch's pure-Rust SpeedRankingScores historical speed prior. It does not import, restore, or mix the current main branch's LightGBM artifacts or scores.
- This is intentional: current main still uses the LightGBM pipeline while test uses SpeedRankingScores. An unlabelled mixture would not be an apples-to-apples baseline comparison. Any future production migration review must separately record and compare the actual production ranker family/version and its matched candidate scores, while preserving the deployed LightGBM path until a separately approved release. No LightGBM code, workflow, artifact, or subscription state on main was changed.
- The workflow has been prepared and CI-validated but was not dispatched by this implementation. No live Observation V2 cohort has therefore been created or claimed here. The repository connector available for this task did not expose a workflow-dispatch action; the first real capture must be manually started in GitHub Actions by selecting branch test, workflow Update Configs, and setting observation_only=true. Leave the input at its default only for the ordinary workflow; do not use the ordinary mode as a substitute for this capture path.

#### Exact-SHA verification

- The capture-path implementation and tests are on signed test SHA e21db37e07ef7fb223c2d253756c109a17925407. The GitHub commit signature is verified.
- Existing CI run [51143031789](https://github.com/rekt0ro/ProxyRift/actions/runs/51143031789) completed successfully on that exact SHA. YAML and composite-action validation, all Python tests, Observation V2 workflow-runtime assertions, update-status workflow assertions, Rust tests, the ML Intelligence V2 no-data CLI smoke test, Clippy, whitespace checks, and clean-worktree verification passed.
- Sign commits run [51143035266](https://github.com/rekt0ro/ProxyRift/actions/runs/51143035266) also completed successfully on the same SHA. No new CI workflow was added; verification used the repository's existing validation workflow.
- All implementation changes remain on test. main remains at aa18553cc34f560b6dd98164ace6b662b6045853 in this audit. No PR, merge, promotion, production Update Configs dispatch, subscription publication, or main-branch write was performed.

#### Phase 4 acceptance state

- Phase 4 implementation and the safe capture path are complete; formal Phase 4 acceptance is still BLOCKED and the phase remains IN PROGRESS / shadow-only. CI verifies repository correctness and the capture contract; it does not substitute for representative live observations or prove model improvement.
- Acceptance still requires multiple real runs that contain representative positive and negative direct-probe labels; adequate independent candidate/run/source/target/endpoint cohorts; repeated chronological and grouped holdouts; label-maturity-safe 25–35 minute reconnect follow-ups; calibrated classifier and regression performance; measurable improvement against the matched test-branch SpeedRankingScores and global/protocol baselines; sufficient independent subgroup coverage without material regression; and an explicit, reviewed activation/fallback policy.
- Controlled CI artifacts and the success-only subscriptions/light-training.jsonl remain excluded from supervised classifier training and formal acceptance. Do not declare Phase 4 accepted from a successful workflow run, a no-data smoke test, or a small/imbalanced cohort.
- The all-phases deployment freeze remains ACTIVE. No model affects production ranking, eligibility, quota, validation, or publication.

#### Phase 5 readiness gate

- Phase 5, Adaptive Testing and Selection Intelligence, is now documented as the next planned phase, but it is NOT STARTED and is not authorized to bypass the Phase 4 gate. Begin Phase 5 implementation only after formal Phase 4 acceptance is recorded against representative live evidence.
- The Phase 5 implementation should preserve the roadmap's existing design: split a bounded test budget between exploitation, exploration, and coverage gaps; retain a measurable exploration floor; stage cheap and expensive tests; adapt recheck cadence to freshness and observed decay; account for uncertainty; preserve protocol/family/endpoint/source diversity; and record the reason and budget category for every selected test.
- Its benchmark must compare adaptive policy with fixed and random controls using the same candidate pool, test budget, validation rules, and API/resource limits. Report usable yield and information gained per unit cost, plus new-source/protocol coverage and subgroup effects. Guard against positive-feedback loops and selection-induced dataset bias.
- Every policy must have deterministic fallback for missing, stale, uncalibrated, or failed model output, versioned configuration, bounded resource use, and a reversible rollback path. No Phase 5 policy may change production selection or publication before its own acceptance gate and the global Phase 0–8 release gate are satisfied.

**Handoff decision:** Phase 4's implementation and test-only read-only capture mechanism are ready for real evidence collection. Formal Phase 4 acceptance is not yet supportable; the next action is to collect and audit signed test-branch observations through the opt-in workflow. Phase 5 is clearly scoped and gated, but remains not started until Phase 4 is formally accepted.

### 14.31 Repository-wide workflow usability and log hierarchy — 2026-12-23

#### Permanent usability requirement

- Treat clear, low-friction, attention-friendly workflow presentation as a standing repository-wide UX requirement, not a one-off styling preference. Apply it consistently to all GitHub Actions workflows, jobs, steps, and repository-owned composite actions, including future workflows and maintenance automation.
- Use concise, specific, stable, action-oriented step names. Keep the order predictable and make each major stage easy to identify without opening every log group. Avoid generic duplicate labels and long unstructured output walls.
- Every repository-owned shell/script `run:` step should place detailed command output inside a descriptive, collapsible GitHub Actions `::group::` block. Ensure the group closes on both success and failure (for example, with an EXIT trap); preserve an existing cleanup trap by composing it rather than overwriting it. Do not let grouping change the command's exit status or failure semantics.
- Use nested groups for independently noisy subtasks when they materially improve navigation. Prefer meaningful operation names such as source discovery, transport collection, validation, publication, cache maintenance, and report generation over generic labels such as "debug" or "output".
- GitHub `uses:` steps already have native step-level collapse controls. Do not wrap them in shell commands or alter their action semantics merely to imitate a group. For repository-owned composite actions, apply the grouping rule to their internal `run:` steps. Third-party action internals cannot be restructured from the caller; retain their native step-level presentation.
- Keep normal logs compact by default, with an explicit opt-in verbose mode where appropriate. Preserve actionable warnings, errors, failure context, relevant counts and denominators, and the original non-zero exit status. Never hide useful stderr, suppress a failure, or replace a meaningful diagnostic with a vague success/failure line just to make logs shorter.
- Continue redacting secrets and sensitive connection material. Do not remove safe provenance needed for diagnosis, including cache keys, version identifiers, artifact names, or commit SHAs.
- Keep short, meaningful stage names visible at the step level and collapse verbose implementation detail beneath them. For long-running workflows, summaries should make the overall result and failed/skipped stage immediately identifiable without forcing the reader through every command log.
- Add or extend automated workflow-policy tests so newly introduced or modified repository-owned shell steps cannot silently bypass this presentation standard. Validate group boundaries and failure-safe closure, not just the presence of a string.
- Apply this standard during every future workflow/action review. Do not treat the current Update Configs rollout as completion of the repository-wide requirement.

#### Initial implementation checkpoint

- The first implementation tranche added failure-safe collapsible groups to 26 shell `run:` steps: 17 in `.github/workflows/update.yml`, 8 in `.github/actions/prepare-update/action.yml`, and 1 in `.github/actions/finalize-update/action.yml`. It covers normal collection, Observation-only capture, cache cleanup, shared environment preparation, and final report generation.
- Added a regression assertion to `scripts/update/test_observation_v2_runtime.rb` requiring every shell step in those Update Configs workflow/action definitions to use the grouped-output contract.
- The initial grouping implementation is on `test` at signed commit `f5f4ef5b3d6722fa294130fc5f5ed628a0878413`; its GitHub commit signature is verified. Functional CI run [51167552872](https://github.com/rekt0ro/ProxyRift/actions/runs/51167552872) was pending at the time this handoff entry was prepared. Do not claim that the rollout passed CI until the exact-SHA run completes successfully.
- This tranche is not a claim that every existing workflow in the repository has already been migrated. Audit and bring the remaining workflow and repository-owned composite-action shell steps under this same standard as they are next touched or in a dedicated follow-up. Keep third-party action internals within the limits of their native GitHub Actions log presentation.
- All grouping and follow-up work remains on `test`. Do not modify `main`, change workflow execution semantics, dispatch production Update Configs, or bypass the global Phase 0–8 deployment freeze as part of this usability work.

### 14.32 Hourly-cadence audit, time-aware Stability implementation, and handoff relocation — 2026-12-24

#### Production cadence and branch separation

- The user-provided cron-job.org history showed 21 consecutive hourly deliveries, each marked Successful with HTTP 200 OK. The GitHub Actions history independently showed 24 consecutive hourly `Update Configs` runs completing successfully, with the next hourly run already in progress at the time of the audit. Representative runs included [51431298229](https://github.com/rekt0ro/ProxyRift/actions/runs/51431298229) and [51442668450](https://github.com/rekt0ro/ProxyRift/actions/runs/51442668450); [51453756196](https://github.com/rekt0ro/ProxyRift/actions/runs/51453756196) was the next run observed in progress.
- The current `main` branch snapshot at this audit was `da18f0ebf9e3276870e40bdabfcf6c3f043f0842`. Its hourly production refresh remains separate from the time-aware ML implementation on `test`. Do not treat successful `main` refreshes as Observation V2 or ML V2 evidence. The routine cron-generated production commits are expected and must be preserved.
- The old fixed 25–35-minute reconnect window was poorly matched to the hourly workflow cadence. A sustained baseline near the end of one run could be followed by the next run's reconnect measurement roughly 49 minutes later, outside that old window. Delayed or skipped scheduler runs must not be interpreted as proxy failures.

#### Time-aware Stability implementation on test

- The signed `test` implementation is at `74c48affd57df6690eefb174f3b0ec3b56fd4cfd` (`test: align ML fallback smoke check with time-aware stability`). The implementation updates ML Intelligence to model version `ml-intelligence-v2.5.0` and feature schema version `3`.
- Stability follow-ups are derived opportunistically from signed, same-branch Observation V2 history. A follow-up requires a completed direct 9 MiB sustained pass, the same candidate and source, a different run, and a direct reconnect measurement at least 25 minutes later. The maximum accepted elapsed time is 24 hours. History is re-read around the probe to avoid duplicate or stale follow-ups.
- The actual elapsed time between the sustained pass and reconnect is included as a normalized log-minutes Stability feature. The task is `stability_usability_probability_at_observed_elapsed_time`; the previous fixed-30-minute task is retired.
- Missed, skipped, or unavailable workflow runs do not create proxy-failure labels. `unknown`, `not_tested`, target-unavailable, and ambiguous evidence remain distinct and are excluded from positive/negative reconnect labels. Only eligible direct reconnect outcomes can become Stability labels.
- This is a time-conditioned reconnect evaluation, not continuous uptime monitoring and not a prediction made at the instant of the baseline sustained test. Follow-ups delayed beyond 24 hours are outside the current acceptance window.

#### Exact-SHA verification and production safety

- The final signed `test` HEAD `74c48affd57df6690eefb174f3b0ec3b56fd4cfd` was GitHub-verified. Existing CI run [51457944751](https://github.com/rekt0ro/ProxyRift/actions/runs/51457944751) completed successfully on that exact SHA. All 59 job steps completed, including formatting, Rust tests, ML no-data fallback, Clippy, whitespace, and clean-worktree checks.
- The final tested feature remains shadow-only. It does not change candidate ranking, eligibility, quotas, validation, or publication. No Phase acceptance gate was upgraded by this code or by its CI result.
- The separate cron-job.org trigger for `test` with `observation_only=true` was recommended at minute 35 of each hour, leaving the production `main` job unchanged. Its enabled state was not independently confirmed. Do not assume test-only hourly capture is active until the user verifies it.

#### Dependency/tooling audit snapshot

- The pinned Rust toolchain `1.100.1` matches the latest stable Rust release verified for this checkpoint; Rust 1.101 was still beta at the time of the audit.
- The GitHub Actions pins had been checked against the corresponding official upstream releases in the immediately preceding audit and no stale action pin was identified.
- The current `Cargo.lock` still contains Tokio `1.54.2` and Serde `1.0.229`, while crates.io lists Tokio `1.55.0` and Serde `1.0.230`. No lockfile update was made: the local environment did not have Cargo/Rust installed and network access was unavailable, so the generated lockfile could not be safely regenerated and validated. This remains a separate maintenance item.

#### Roadmap status and next action

- The time-aware Stability implementation is present and CI-verified on `test`, but no live observation cohort on this exact implementation SHA had yet been verified at this checkpoint.
- **Section 14.4 remains authoritative for phase gates:** Phase 0 is recorded complete, Phase 1 remains in progress/not accepted, and Phases 2–8 remain not started there. The code slice described above does not supersede prerequisites or constitute formal acceptance of Phase 4 or any dependent phase. Reconcile phase status only with complete evidence against each gate; do not infer acceptance from implementation or CI alone.
- The roadmap review and handoff-maintenance task for this checkpoint is complete. Future work should resume from the first incomplete gate in Section 14.4 and update this handoff after verified milestones.

#### Handoff location and exclusion from main

- The canonical handoff is now `docs/ProxyRift_Roadmap_and_Handoff.md` on `test`; the former root-level copy is removed by the same relocation commit.
- The `docs/` directory exists on `test` solely to hold this temporary handoff. Keep the entire directory out of `main` and exclude it from every promotion commit. Once Phase 8 and all nine phase gates are independently accepted and the final report is recorded, delete the handoff and remove the now-empty `docs/` directory from `test` in the separate cleanup commit required by Section 14.5.

**Handoff decision:** The hourly production cadence is confirmed and remains unchanged. The time-aware Stability code is CI-verified on `test`, but live evidence on the new implementation remains outstanding. The handoff is maintained only under `docs/` on `test`; neither it nor the directory may reach `main`. Roadmap maintenance for this checkpoint is complete, while the project's phase gates remain exactly as recorded in Section 14.4.

### 14.33 First overnight time-aware Observation V2 capture — 2026-12-24

#### Scheduled run completion

- After the user enabled the separate cron-job.org job with `35 * * * *` in `Asia/Tehran`, eight hourly `workflow_dispatch` runs were observed on branch `test`, starting from 03:35 through 10:35 Tehran time. All eight runs completed successfully:
  - [51469553535](https://github.com/rekt0ro/ProxyRift/actions/runs/51469553535) — 03:35
  - [51479036340](https://github.com/rekt0ro/ProxyRift/actions/runs/51479036340) — 04:35
  - [51488197514](https://github.com/rekt0ro/ProxyRift/actions/runs/51488197514) — 05:35
  - [51497162794](https://github.com/rekt0ro/ProxyRift/actions/runs/51497162794) — 06:35
  - [51505936738](https://github.com/rekt0ro/ProxyRift/actions/runs/51505936738) — 07:35
  - [51514526610](https://github.com/rekt0ro/ProxyRift/actions/runs/51514526610) — 08:35
  - [51523297424](https://github.com/rekt0ro/ProxyRift/actions/runs/51523297424) — 09:35
  - [51532464599](https://github.com/rekt0ro/ProxyRift/actions/runs/51532464599) — 10:35
- For every run, the `Observation-only Capture` job completed successfully, including HMAC-key verification, same-branch signed-history restore, delayed Stability follow-ups, signed-observation verification, and artifact upload. Each run uploaded both an `observation-v2-*` artifact and an `ml-intelligence-v2-*` report artifact.
- The ordinary `Collect & Validate`, `Cleanup Caches`, and `Complete Update Configs Status` jobs were skipped in these observation-only runs. No production subscription output or publication path was run.
- All eight reports recorded code SHA `2077d9421a21fac186c125ca4572262c347ed3ab`, the signed `test` HEAD at the time of this audit. The newest run began at 07:05:06 UTC (10:35:06 Tehran) and completed at 07:29:14 UTC (10:59:14 Tehran).

#### Stability evidence trend

The report artifacts show the following cumulative eligible direct reconnect-pair counts as each hourly run evaluated the restored signed history:

| Run | Eligible pairs | Positive | Negative | Candidates | Sources | Runs |
|---|---:|---:|---:|---:|---:|---:|
| 51469553535 | 48 | 48 | 0 | 47 | 14 | 7 |
| 51479036340 | 70 | 70 | 0 | 69 | 18 | 8 |
| 51488197514 | 91 | 91 | 0 | 88 | 24 | 8 |
| 51497162794 | 113 | 113 | 0 | 110 | 31 | 9 |
| 51505936738 | 134 | 134 | 0 | 129 | 30 | 9 |
| 51514526610 | 152 | 151 | 1 | 146 | 31 | 10 |
| 51523297424 | 165 | 163 | 2 | 156 | 34 | 11 |
| 51532464599 | 174 | 173 | 1 | 163 | 36 | 12 |

- In the latest report [51532464599](https://github.com/rekt0ro/ProxyRift/actions/runs/51532464599), the evaluator loaded 60,000 verified Observation V2 records, including 23,701 direct-probe records and 36,299 non-direct/unspecified records. The Stability task accepted 174 direct reconnect pairs across 163 candidates, 36 sources, and 12 runs.
- The latest dataset remains heavily positive-skewed: 173 positive and 1 negative. Its chronological candidate-group split contains zero train, zero calibration, and zero test rows. The Stability model is null; all holdout and baseline comparison metrics are null; its status remains `not_ready` and the overall stability status remains `not_ready_waiting_for_cross_run_followups`.
- The regional model remains deferred because the observed corpus has zero opt-in vantage records and no distinct country, region, or network-type coverage. The report still marks Phase 4 acceptance as `not_accepted_requires_representative_live_evidence`.
- Pair counts rose from 48 to 174 across the eight reports, but this is not evidence of model readiness. Some negative labels have appeared, but one or two negatives are far too few to establish robust discrimination or calibration. Do not infer model quality from a high positive pass rate.

#### Decision and next steps

- The time-aware cross-run follow-up mechanism is now confirmed to execute successfully on the user's hourly observation schedule and to restore/reuse signed history across runs. This validates the collection and follow-up lifecycle for these eight runs, not the model's predictive performance.
- Keep ML Intelligence V2 in `shadow_only`. It must not affect ranking, eligibility, quotas, validation, or publication. Do not mark Phase 4 accepted.
- Continue collecting hourly observations. Prioritize independent negative reconnect evidence, more candidates and sources, adequate chronological candidate-group holdouts, label maturity, and sufficient subgroup coverage. Keep skipped/unavailable runs out of the failure-label denominator.
- Phase status remains governed by Section 14.4; this overnight cohort does not satisfy the Phase 1 acceptance gate by itself and does not authorize skipping Phase 1 or beginning a dependent phase.

**Handoff decision:** Eight of eight scheduled test-only observation runs completed successfully, each with signed Observation V2 history and an ML report artifact. The latest report contains 174 eligible Stability pairs (173 positive, 1 negative), but no usable train/calibration/test split and no fitted Stability model. Keep shadow-only collection running; Phase 4 remains unaccepted and production remains untouched.


### 14.34 Phase 4 live corpus audit and ML readiness diagnostics — 2026-12-24

#### Reconciled phase status

- This section supersedes stale Phase 1/2/3 status wording in older historical addenda, including the initial snapshot in §14.33. The accepted gates are §14.12 (Phase 1), §14.15 (Phase 2), and §14.26 (Phase 3). Section 14.4 above is the current authoritative status.
- Phase 4 remains IN PROGRESS / NOT ACCEPTED / shadow-only. Phase 5 remains NOT STARTED.
- No code, workflow, model, or documentation change in this section was applied to main. Live main HEAD at this audit is fc73fc39e193c149bfe59756327198f800a26475; test work remains isolated on test. The handoff and entire docs directory remain test-only and must be excluded from every promotion.

#### Real Observation V2 corpus — run 51532464599

- Observation-only run [51532464599](https://github.com/rekt0ro/ProxyRift/actions/runs/51532464599) completed successfully on test. It uploaded Observation V2 artifact 17747472121 and ML report artifact 17747986662. The run/report code SHA was 2077d9421a21fac186c125ca4572262c347ed3ab; its source tree is identical to the already CI-verified feature source SHA 74c48affd57df6690eefb174f3b0ec3b56fd4cfd, with only later documentation changes between those SHAs.
- The Observation V2 archive contained 60,000 signed schema-v2 records. Every record passed the store's HMAC verification and record-integrity validation. There were no duplicate observation IDs. All candidate, source, endpoint, and target identity fields used the expected keyed hexadecimal fingerprint shape.
- Outcome distribution: 25,187 Pass; 490 Fail; 6,148 Unknown; and 28,175 NotTested. Unknown and NotTested were retained as separate states, not converted to failure labels.
- Runtime stage counts prove that the live writer emitted all 13 stage types: source discovery 7,075; parse 7,075; transport reachability 2,200; protocol compatibility 2,200; candidate eligibility 2,200; HTTP handshake 3,285; strict validation 4,889; Light consumer compatibility 4,610; Light precheck 4,555; 1 MiB stability 5,768; 9 MiB sustained stream 5,124; reconnect 6,473; and publication eligibility 4,546. A recorded NotTested stage remains evidence that the stage was not executed, not a successful measurement.
- Transport reachability included 1,888 direct Pass labels, 32 direct Fail labels, and 280 Unknown outcomes. Its observed deterministic failures included connection timeouts, refused connections, DNS failures, and proxy-connection failures. Unknown causes remained conservative rather than being guessed as proxy failures.
- A content scan of the full 60,000-record archive found no raw proxy URI/protocol-URI markers, UUIDs, credential/token/authorization fields, GitHub tokens, or private IPv4 literals. This is the documented scan result for this artifact, not a universal privacy guarantee for every future artifact.
- The existing historical-speed adapter remains intentionally success-only: it emits legacy Light training rows only from a complete, verified LightPrecheck + Stability1MiB + SustainedStream9MiB Pass sequence with healthy targets and valid measurements. Failed, Unknown, NotTested, and TargetUnavailable evidence cannot be promoted into positive legacy speed labels.

#### Current ML V2 dataset and blocking evidence

The ML report is schema 3, model ml-intelligence-v2.5.0, feature schema 3, and shadow_only. It loaded 60,000 verified Observation V2 records (23,701 direct-probe and 36,299 non-direct/unspecified records). Its report explicitly keeps phase4_acceptance_status at not_accepted_requires_representative_live_evidence.

| Task | Accepted labels | Positive / negative | Candidates | Sources | Runs | Current split |
|---|---:|---:|---:|---:|---:|---:|
| Connectivity | 1,920 | 1,888 / 32 | 1,521 | 1,387 | 11 | 1,020 train / 251 calibration / 250 test |
| Strict usability | 43 | 42 / 1 | 43 | 24 | 3 | 0 / 0 / 0 |
| Sustained transfer | 533 | 387 / 146 | 420 | 131 | 3 | 0 / 0 / 0 |
| Stability at observed elapsed time | 174 | 173 / 1 | 163 | 36 | 12 | 0 / 0 / 0 |
| Throughput / latency / jitter regressors | 387 measured positive rows per task | positive-only regression targets | 313 | 107 | 3 | 0 / 0 / 0 |

- Connectivity is not ready: the classifier requires at least 20 negatives in training, 8 in calibration, and 10 in test (38 total across the three disjoint partitions), but the current complete cohort has only 32 negatives. The ordinary row-count split alone is not sufficient.
- Strict usability has only one accepted negative and too few independent runs/candidates for the required chronological, candidate-disjoint training/calibration/test cohorts.
- Sustained-transfer evidence has useful negative labels (146), but the accepted direct stage labels currently span only three runs and the leakage-resistant split is empty. Do not weaken candidate/run separation to manufacture a split.
- Stability has 174 accepted delayed reconnect pairs, but 173 are positive and only one is negative. Its chronological candidate-group split is empty. The 25-minute-to-24-hour time-aware follow-up mechanism is working, but this sample cannot establish discrimination, calibration, or holdout improvement.
- Regression targets are correctly sourced only from measured usable direct 9 MiB streams. They are positive-only measured outcomes, not negative classifier labels; the current three-run candidate/run grouping does not provide a valid regression holdout.
- Regional prediction remains deferred: the corpus has zero opt-in vantage records, zero distinct countries/regions, and zero network-type coverage.
- The separate controlled validator benchmark artifact 17716080383 (from CI run [51457944751](https://github.com/rekt0ro/ProxyRift/actions/runs/51457944751)) measured 10/10 controlled positive samples and 3/3 expected negative fixtures, with zero false positives, zero false negatives, zero category mismatches, and repeatability within the configured 100 ms (1 MiB) and 250 ms (9 MiB) tolerances. This is a deterministic loopback fixture baseline, not a claim about population-wide public-proxy false-positive rates.

#### ML readiness-reporting improvement on test

- Added a transparent per-task ReadinessDiagnostics section to classifier and regressor reports. Report schema is now version 4.
- The new report exposes named blocking reasons, observed values, required minimums, and source/target/endpoint-disjoint holdout coverage. For classifiers it includes per-split positive/negative class support and candidate counts; for regressors it includes training rows/candidates, test rows/candidates, candidate/run disjointness, and independent holdout coverage.
- Existing thresholds and readiness decisions are unchanged. This is diagnostic/reporting-only: it does not lower sample requirements, relabel evidence, alter feature vectors, fit models that were previously blocked, or affect ranking, eligibility, quotas, validation, or publication.
- Source changes are limited to src/ml_intelligence_v2.rs and the no-data ML report assertions in .github/workflows/validate.yml. The initial implementation commit was eaae557ec5973c6ff9269a90ddeffa243683ba3c; the final signed source commit is 7a0bfa803b35e9cee930e7c9562a04ba08df6c55. This final commit includes both classifier and regressor diagnostics.
- Exact-SHA functional CI run [51546532207](https://github.com/rekt0ro/ProxyRift/actions/runs/51546532207) was pending at the time of this handoff update. The corresponding signing workflow run [51546531974](https://github.com/rekt0ro/ProxyRift/actions/runs/51546531974) was in progress. Do not claim this reporting change passed CI until run 51546532207 completes successfully.
- The in-progress observation-only run [51545140068](https://github.com/rekt0ro/ProxyRift/actions/runs/51545140068) started from the earlier documentation-only SHA 3581d4c08c6c1f20965c22f3748b21fda904a30c before the readiness-reporting code was pushed. It is not evidence that report schema 4 has run. The next scheduled observation-only run after this code update is the first live schema-4 report candidate. The existing cron schedule remains unchanged; do not modify main's production scheduler.

#### Next actions and acceptance boundary

1. Verify functional CI on the exact current test source SHA 7a0bfa803b35e9cee930e7c9562a04ba08df6c55. Diagnose and fix any task-related CI failure; a queued/in-progress run is not a pass.
2. Inspect the first observation-only artifact generated on the schema-4 code SHA. Confirm that each classifier and regressor report includes readiness blockers and coverage counts and that the existing ML readiness statuses remain unchanged for the same dataset.
3. Continue hourly test-only observations. Prioritize independent negative direct-probe labels, sufficient strict-stage coverage, additional distinct runs, and candidate/source/target/endpoint-disjoint holdouts. Never coerce Unknown, NotTested, target outages, skipped jobs, or ambiguous attempts into negative labels.
4. Keep Phase 4 shadow-only until representative repeated chronological and grouped holdouts, mature time-aware Stability labels, calibration, improvement against matched SpeedRankingScores/global/protocol/source baselines, subgroup coverage, and a reviewed activation/fallback policy are all demonstrated.
5. Phase 5 remains NOT STARTED until Phase 4 is formally accepted. The all-phases deployment freeze remains active.

#### Toolchain/dependency maintenance note

- The pinned Rust toolchain remains 1.100.1, the latest official stable release listed by the Rust release announcements during this audit; Rust 1.101.0 was still in the pre-release window scheduled for December 24. Recheck the official release channel before the next toolchain-maintenance change.
- Cargo.lock still contains Tokio 1.54.2 and Serde 1.0.229; current crates.io releases are Tokio 1.55.0 and Serde 1.0.230. The local runtime has no Cargo/Rust toolchain and cannot reach the package network. Do not hand-edit Cargo.lock; regenerate it with Cargo in a supported environment and validate the resulting full lockfile before merging this separate maintenance update.

**Handoff decision:** Phases 0–3 are accepted as recorded in their authoritative evidence sections. Phase 4 remains in progress and shadow-only. The live corpus proves that Observation V2 and the time-aware follow-up path are operating, but no ML model is ready for acceptance. The readiness-reporting update is on test and awaits exact-SHA functional CI plus a schema-4 observation-only report. Main and production subscription outputs remain untouched.


### 14.35 Observation V2 stage-order regression, isolated Stability batches, and workflow-level ML holdouts — 2026-12-24

#### Confirmed root cause

- The observation-only workflow originally ran delayed Stability follow-ups before the Light validation builder. Both operations wrote records for the same candidate/source using the same Observation V2 run_id.
- The follow-up writer appended Reconnect first. The later Light builder then attempted to append earlier pipeline stages (LightPrecheck, StrictValidation, Stability1MiB, and SustainedStream9MiB) into that same candidate/source/run stage-transition group.
- Observation V2 correctly rejected this non-monotonic sequence with "stage order regressed within a candidate attempt". The identical append failure was found in the logs for all eight overnight runs: 51469553535, 51479036340, 51488197514, 51497162794, 51505936738, 51514526610, 51523297424, and 51532464599. The strict shadow sample ran, but the rejected append meant its current Light-stage evidence was not persisted. The existing legacy Light-training fallback remained in place; old signed records were not rewritten.
- Moving the reconnect step after the Light builder was rejected because the Light builder already writes PublicationEligibility, so a later Reconnect under the same run grouping would create the inverse stage-order regression.

#### Corrected Observation V2 and ML design on test

- The observation-only workflow retains the safe sequence: restore signed history → collect transport evidence → run delayed Stability follow-ups → build Light validation measurements → evaluate ML Intelligence V2.
- The delayed Stability writer appends a bounded _stability_followup suffix to the GitHub workflow run/attempt ID. This creates a separate logical Observation V2 stage-transition group while retaining the parent workflow ID in the value.
- ML does not treat the suffix as a second workflow execution. workflow_run_group_id normalizes the logical sub-batch to its parent workflow for unique-run accounting, cross-partition overlap detection/exclusion, holdout run-disjointness, and same-workflow Stability base/reconnect matching.
- A Stability reconnect from the same GitHub workflow as its base 9 MiB measurement is therefore not a valid cross-run label, even though its Observation V2 logical batch ID is suffixed. The elapsed-time window and direct-probe/healthy-target/no-intervening-disruption requirements remain unchanged.
- This prevents both failure modes: Reconnect no longer collides with the primary Light pipeline's monotonic stage sequence, and the extra logical ID cannot leak one physical workflow into multiple ML holdout partitions or manufacture a cross-run Stability label.
- The suffix has explicit length/character validation. Regression tests cover valid/invalid suffixes, same-workflow reconnect rejection, and a shared parent workflow appearing through both base and suffixed reconnect records; the split must exclude overlap and preserve pairwise run disjointness.
- Existing ML thresholds, model/feature versions, elapsed-time feature, classifier/regressor behavior, label semantics, and shadow_only restrictions are unchanged. No ranking, eligibility, quota, validation, or publication behavior is enabled by this fix.

#### Exact code verification

- Final source/workflow branch head at this verification: 3a2660a16764bd6fbd4eec7a5318f69200723644 on test.
- Exact-SHA functional CI run 51552902438 completed successfully: all 57 steps passed, including Ruby source syntax and workflow wiring, Python tests, shell/YAML validation, cargo fmt --all -- --check, cargo test --release --all-targets, ML Intelligence V2 no-data fallback smoke test, Clippy, whitespace check, and clean worktree verification.
- Changed implementation/test paths carried by the Phase 4 work include .github/workflows/update.yml, .github/workflows/validate.yml, scripts/update/test_observation_v2_runtime.rb, src/bin/polish_light.rs, and src/ml_intelligence_v2.rs. This was test-only; main remains at 40a0adc544621c0b1b344f033be9b58e838fb2dd at the handoff check.
- The previous in-flight observation-only run 51545140068 used the pre-fix code SHA 3581d4c08c6c1f20965c22f3748b21fda904a30c; it is not evidence that the isolated-batch fix ran live. The first subsequent observation-only run on the fixed source SHA must be checked for a successful Light append, no stage-order regression, and a schema-4 ML report containing per-task readiness diagnostics.
- The existing hourly production main scheduler and production subscription outputs were not changed. The next verification must come from the normal test-only observation schedule; do not infer runtime success from CI alone.

#### Phase gate and next actions

1. Inspect the first observation-only artifact generated from this fixed source line. Confirm the Light-stage records persist alongside the separately grouped Reconnect records, without a stage-order error.
2. Confirm the schema-4 ML artifact still reports the same readiness statuses for the same evidence; inspect the new blocking reasons and normalized workflow/run coverage.
3. Continue collecting independent negative direct-probe labels, strict-stage coverage, distinct runs, candidate/source/target/endpoint-disjoint holdouts, and mature time-aware Stability outcomes. Unknown, NotTested, target outages, skipped jobs, and ambiguous attempts must never be converted into proxy-failure labels.
4. Keep Phase 4 IN PROGRESS / NOT ACCEPTED / shadow-only until representative repeated chronological and candidate-group holdouts, calibrated improvement over matched baselines, subgroup coverage, mature Stability labels, and a reviewed activation/fallback policy are all demonstrated.
5. Phase 5 remains NOT STARTED until formal Phase 4 acceptance. The all-phases deployment freeze remains active.

**Handoff decision:** The stage-order persistence defect and the potential ML workflow-run leakage introduced by isolated Stability sub-batches are fixed on test and exact-SHA CI is green. Live execution of the fix still awaits the next scheduled observation-only run. Phases 0–3 remain accepted; Phase 4 remains in progress and shadow-only; Phase 5 has not started. Main and production subscription outputs remain untouched.


### 14.36 Observation V2 record-cap retention expansion — 2026-12-24

#### Observed retention failure

- The first two completed post-stage-order-fix observation-only runs on test were `51555127915` (#2360) and `51565169531` (#2362), both on code SHA `7a8d08aed6ca9f7602b077d972df3eba67abb6da`. Both completed their Observation V2 and ML artifact uploads successfully.
- Each signed corpus contained exactly 60,000 records. The first covered 12.55 hours (2026-12-23 21:12:34 UTC through 2026-12-24 09:45:50 UTC); the second covered 12.94 hours (2026-12-23 21:53:46 UTC through 2026-12-24 10:50:02 UTC). Direct-probe counts were 24,147 and 24,372.
- The second corpus had already evicted the complete `51437783804_1` run and reduced `51437805356_1` from 11,680 records to 840. The oldest timestamp advanced by about 41 minutes even though the configured age retention remained seven days.
- The confirmed cause was the independent `MAX_RECORDS = 60,000` cap in `src/observation_v2.rs`, not the seven-day age filter. The append path sorted by timestamp and silently discarded the oldest rows once the count cap was reached. The Rust store-size cap and Python restore cap were both 96 MiB.

#### Capacity correction on test

- Increased the Rust record cap to 384,000 and the signed-store byte cap to 512 MiB. At the two post-fix capture rates of approximately 11.7k new records per run, this provides roughly 32 hours of store capacity, covering the 24-hour Stability label horizon with about eight hours of operating margin.
- Kept the seven-day record-age filter, seven-day Actions artifact retention, same-branch restore rules, HMAC verification, and schema version unchanged. The Python restore helper now accepts the matching 512 MiB uncompressed store size and bounds the compressed archive at 513 MiB.
- Centralized timestamp sorting and oldest-record eviction so append and read use the same deterministic retention helper. When an append actually evicts rows at the configured cap, it now emits a warning with the retained count and number of oldest rows evicted.
- Added Rust coverage for newest-record retention, eviction counts, the minimum 24-hour capacity, and normal append/read run-history preservation. Expanded Python coverage to accept stores above the former 96 MiB limit, reject stores above the configured limit, and verify archive-size bounds.
- The 384,000-row cap is a volume-based safety bound, not a claim that the full seven-day age window can always fit. At the measured post-fix rate it gives approximately 32 hours; if record volume grows materially, the new eviction warning provides an explicit signal to revisit capacity. No observations are converted between Pass, Fail, Unknown, NotTested, or TargetUnavailable.

#### Scope and phase gate

- Changes are limited to `src/observation_v2.rs`, `scripts/update/sync_observation_v2.py`, their focused tests, and this test-only handoff. No workflow ordering, ML feature/threshold/label logic, candidate selection, ranking, quota, publication, or production scheduler behavior is changed.
- Phase 4 remains IN PROGRESS / NOT ACCEPTED / shadow-only. Phase 5 remains NOT STARTED. The all-phases deployment freeze remains active. `main` and production subscription outputs are untouched.
#### Exact code verification

- Final retention implementation commit on test: `d6c71e05e6b7b8f5979308ddbecce6fd48fdf268`, with GitHub-verified signature.
- Exact-SHA functional CI run `51581765705` completed successfully: all 57 steps passed, including all Python tests, Cargo.lock verification, Ruby/shell/workflow checks, consumer-contract fixtures, `cargo fmt --all -- --check`, `cargo test --release --all-targets`, ML Intelligence V2 no-data fallback, `cargo clippy --release --all-targets -- -D warnings`, whitespace, and clean-worktree verification.
- Clippy initially identified constant-value assertions in the new capacity test. They were moved to a compile-time assertion; no lint suppression or `allow` attribute was added.
- The local environment still has no Cargo/Rust toolchain, so local Rust format/tests/Clippy were unavailable. The exact-SHA functional CI above is the validation result for the final signed source tree.

**Handoff decision:** The 60,000-record eviction bottleneck is corrected on test with capacity sized above the 24-hour Stability horizon and a visible eviction warning. The seven-day age and artifact policies remain intact. Exact-SHA functional CI is green on the final signed source tree. Phase 4 still requires representative negative labels, independent holdouts, calibrated improvement over baselines, and mature time-aware Stability evidence before acceptance.


### 14.37 Phase 6 kickoff — Regional Probe Protocol v1 design baseline — 2026-12-24

#### Dependency and live-state check

- Phase 0–3 remain accepted as recorded in §14.4. Phase 4 remains in progress and shadow-only. Phase 5 remains not started and gated on Phase 4 acceptance.
- Phase 6 is now IN PROGRESS because its first design milestone has started. This does not change Phase 4 or Phase 5 gates and does not authorize regional claims.
- The current `test` branch head before this change was signed commit `356283af116dd681b767864171254c345becc084`; an exact compare confirmed that it was the live `test` ref.
- The current `main` head at kickoff was `28b203f7f1544a98ea3edcb28207752589743ae7`. Its latest commit changed only the 13 generated files under `subscriptions/*`; no main changes were made or copied.
- The branches are intentionally divergent. The compare against `main` reported `test` ahead by 457 and behind by 99 from merge base `d840fc9f7fe964e97c286e1f0b2c155d07bff77a`. Do not merge or reconcile those branches as part of Phase 6.

#### Existing groundwork and missing capabilities

- Observation V2 already supports opt-in coarse country, region, ASN, network type, and probe software-version metadata. Existing validation is syntax-level and does not attest that the operator actually uses the asserted network.
- The ML evaluator counts vantage metadata but keeps the regional model deferred; vantage fields are not currently predictor features.
- The existing schema has no study-scoped independent operator pseudonym, vantage-provenance field, or per-measurement IPv4/IPv6 attribution. There is no independent operator enrollment, task-manifest verification, encrypted candidate package, operator-signature intake, replay prevention, or audited target allowlist.
- The current central runner must not be relabeled as an independent regional operator by setting environment variables. No regional probe has been launched and no independent regional evidence exists.

#### First Phase 6 deliverable

- Added `docs/Regional_Probe_Protocol_V1.md`, defining the opt-in operator trust model, separate signing/encryption keys, signed one-use manifests, encrypted candidate bundles, controlled target IDs, outbound restrictions, process isolation, bounded runtime/traffic, operator consent and stop control, coarse vantage provenance, signed results, replay-resistant intake, cohort thresholds, retention, deletion, and incident response.
- Pre-registered provisional descriptive-cohort minima: five independent operators, three ASNs for ASN-scoped claims, 300 unique candidates, at least 50 healthy-target passes and 50 healthy-target failures, seven distinct UTC dates across at least 14 calendar days, and no more than 30% contribution from one operator.
- Predictive regional use has a separate higher bar: at least 12 operators, four ASNs, 30 days, 1,000 unique candidates, at least 100 healthy-target passes and 100 healthy-target failures, and operator/ASN/candidate-disjoint holdouts. Existing Phase 4 readiness and calibration gates remain in force.
- Identified a retention blocker before pilot: current seven-day artifacts and age policy cannot support a 14-day cohort window. A separately bounded 30-day regional evidence store is required; the general Observation V2 cap/retention must not be silently weakened.

#### Scope and acceptance boundary

- This tranche is documentation and protocol design only. It adds no executable probe client, operator registry, intake service, target endpoint, dependency, workflow, secret, or production setting.
- No network probe or external operator enrollment was performed. No regional data, regional model, or regional reachability claim is being reported.
- Phase 6 is IN PROGRESS / NOT ACCEPTED. Next implementation work is the versioned schema/intake and target/sandbox audit; operator execution remains blocked until those are reviewed and tested.
- Phase 4 observation-only scheduling and collection are unchanged. Phase 5 remains NOT STARTED. Phases 7–8 remain NOT STARTED. The all-phases deployment freeze remains ACTIVE.
- `main`, production subscriptions, and the production scheduler were not changed.



### 14.38 Phase 6 Regional Result Intake v1 — offline verifier and separate evidence store — 2026-12-24

#### Implementation delivered on test

- Implemented a versioned regional result envelope and offline verifier in `src/regional_intake.rs`, with a local-only CLI in `src/bin/regional_result_intake.rs`. Exported the module through `src/lib.rs`. This schema is separate from Observation V2; no existing observation records, HMAC key, retention settings, or prediction features were modified.
- Signed task manifests use project Ed25519 keys; result payloads use separately enrolled operator Ed25519 keys. Task and result signatures use distinct domain prefixes. Key IDs are SHA-256 fingerprints of the raw public keys. Project and operator key material must be distinct, operator keys are campaign-scoped, and operator pseudonyms are supplied by the administrator trust policy pending a future enrollment workflow.
- V1 uses compact canonical UTF-8 JSON with fixed schema field ordering, strict typed deserialization, and unknown-field rejection. Verification binds campaign, manifest, one-use 256-bit nonce, timestamps, operator key and pseudonym, candidate-bundle digest, client version, candidate IDs, target/profile IDs, stage, attempt and record IDs, typed outcomes, target health, and per-measurement IPv4/IPv6 family.
- The verifier enforces project/operator key validity and revocation, task expiry and maximum runtime, a maximum of 50 candidates, concurrency no greater than two, one attempt per candidate, a 9 MiB per-candidate bound, target/profile allowlists, timestamp windows, provenance format, finite nonnegative metrics, and duplicate/replay rejection. The same campaign nonce cannot be accepted again under a different manifest ID. Store-level deduplication also covers manifest, record, and attempt IDs.
- The offline CLI accepts a local trust-policy JSON, one signed bundle JSON, and a regional JSONL store path. It does not expose a network listener, distribute task/candidate packages, run probes, or contact operators. Invalid input is rejected without changing the accepted store; persistent quarantine for remote submissions is not implemented.
- The regional store uses a dedicated `PROXYRIFT_REGIONAL_STORE_HMAC_KEY`, separate from Observation V2, task-signing, and operator-signing keys. It retains original signed bundles and authenticated receipt timestamps, re-verifies stored rows on append, uses a file lock and atomic replacement, and prunes rows older than 30 days when a new result is appended. Independent limits are 10,000 bundles and 256 MiB. On either cap, it rejects the new bundle with an explicit warning rather than evicting fresh evidence. The store file is created with owner-only permissions on Unix.
- Added 13 focused Rust unit tests for valid and tampered signatures, expiry/revocation, allowlists, candidate binding, IP-family/provenance checks, duplicate IDs, canonical payloads and size limits, replay under the same and changed manifest IDs, key separation, corrupt-store non-mutation, and the 30-day retention window.
- Updated `docs/Regional_Probe_Protocol_V1.md` to distinguish the implemented offline intake from future network-facing components and to document the schema, trust policy, limitations, and 30-day store. Updated `rust-toolchain.toml` from Rust 1.100.1 to 1.101.0 following the stable release on 2026-12-24. Existing GitHub Actions pins were checked against current stable releases and were already current; no workflow files or new dependencies were added.

#### Exact commit, signing, and functional verification

- The final source tree is tree `1ad83b6a25ce5db743052532c3194bcabb9e5f94`; signed implementation commit on `test` is `a0f063fe0f713d6686dbf5667ddce18b3c2166f4`. GitHub reports the commit signature as `verified=true`, reason `valid`.
- The first CI run, `51595221154`, was cancelled after the signing workflow replaced the unsigned push commit. The correct exact-SHA functional CI run is `51595550912`, on signed SHA `a0f063fe0f713d6686dbf5667ddce18b3c2166f4`; it was pending at the time of this handoff update. Do not claim functional CI passed until that run reaches success and its complete validation job is checked.
- The signing workflow run `51595551122` was checking the already-signed replacement commit. Its signature was independently confirmed through GitHub's commit verification response.
- The local runtime has no `cargo`, `rustc`, or `rustfmt`; therefore local formatting, compile, test, and Clippy execution were unavailable. The exact-SHA GitHub CI is the required validation gate.
- The pinned dependencies remain locked to Tokio 1.54.2 and Serde 1.0.229 while newer stable releases are available. No dependency was added for this implementation. The lockfile was not edited manually; regenerate it with the pinned Cargo toolchain in a supported environment and validate it as a separate maintenance change.

#### Scope, limitations, and phase gates

- The offline v1 verifier has a local administrator-managed trust policy; there is no automated operator enrollment, pseudonym derivation, or online revocation distribution. Format checks on country, region, and ASN do not independently attest or look up a vantage. A valid signature authenticates the payload and enrolled key, not the truth of self-declared network metadata.
- No network intake endpoint, remote quarantine, task distributor, encrypted candidate package delivery, operator probe client, target allowlist implementation in an executable client, sandbox/egress enforcement, automated backup/restore, or deletion service is deployed. Configure and test encrypted backups, key rotation, restore, and deletion before any pilot. Age-based pruning runs on append; the offline tool has no background retention worker.
- The tool does not ingest regional results into Observation V2 and does not change model features, labels, eligibility, ranking, quota, validation, or publication.
- Phase 6 remains IN PROGRESS / NOT ACCEPTED. The next gates are target and sandbox audit, operator client and enrollment review, controlled opt-in pilot, independent regional evidence, and only then any regional predictive work.
- Phase 4 remains in progress, shadow-only, and on the existing hourly test observation schedule. No observation workflow, schedule, or live corpus was changed by this tranche. Phase 5 remains NOT STARTED and gated on formal Phase 4 acceptance. Phases 7–8 remain NOT STARTED. The deployment freeze remains active.
- Branch `main` remains at `28b203f7f1544a98ea3edcb28207752589743ae7`; no production files, subscriptions, or scheduler settings were changed.


### 14.39 GitHub-hosted-only architecture correction and runner placement attribution — 2026-12-24

#### Binding infrastructure constraint

- The roadmap is now explicitly restricted to GitHub-hosted Actions runners and GitHub-native repository, workflow, API, cache, and artifact facilities. No VPS, self-hosted runner, local machine, remote operator, external database/object store, separately hosted intake service, or external regional infrastructure is an allowed dependency.
- Any proposed feature that cannot work correctly within that boundary is cancelled rather than left as a future phase dependency. This does not prohibit ProxyRift from fetching public source data or contacting validation targets as part of its existing product behavior; it prohibits external compute, storage, orchestration, and operator infrastructure.

#### Phase 6 scope correction

- Cancelled the original independent regional/ISP operator architecture from Sections 14.37–14.38: operator recruitment/enrollment, operator-held signing keys, pseudonymous operator identity, signed remote task distribution, encrypted per-operator candidate packages, remote probe clients, online intake/quarantine, independent operator/ASN cohort thresholds, and a distinct regional store/backup/restore lifecycle.
- The offline `regional_result_intake` CLI and `src/regional_intake.rs` verifier/store were removed because they depended on a separate operator trust and result-submission model that is not part of the permitted runtime. Their behavior was not wired into the production or observation-only workflow.
- The original `docs/Regional_Probe_Protocol_V1.md` is now a cancellation notice. The replacement design is `docs/GitHub_Runner_Vantage_Protocol_V1.md`.
- This does not claim that regional or ISP intelligence has been delivered. GitHub-hosted runners cannot establish ordinary consumer geography, ISP/ASN, fixed/mobile access, or availability from a network that is not actually used for the measurement.

#### GitHub-native runner placement evidence

- Existing GitHub Actions job logs expose a `Runner Image Provisioner` group containing `Region` and `Cloud`, plus a `Runner Image` group containing the image name and image version. During this audit, the prior successful Observation-only Capture job in run `51584507978` reported `southcentralus` / `Azure`; a separate CI job in run `51595550912` reported `westus` / `Azure`. These are runner-cloud placements only.
- Added `scripts/update/collect_runner_vantage.py` and focused tests. The collector calls GitHub's attempt-specific jobs endpoint, checks the source job SHA when returned, fetches only the completed Observation-only Capture job logs, bounds the ZIP archive/entry/extraction sizes, strips GitHub's timestamp prefix, parses only the two runner metadata groups, and emits `observed` or `unavailable`. The attempt-specific endpoint avoids relying on an optional per-job `run_attempt` field. Its fixture uses the actual timestamped setup-log format from run `51584507978`, including runner-provisioner region/cloud and runner-image name/version.
- Updated the existing `.github/workflows/update.yml` with a read-only downstream job, restricted to a successful observation-only run on `test` and configured as `continue-on-error`. It uploads only `runner-vantage.json` as a GitHub Actions artifact with 30-day retention. No raw job log is archived, no external endpoint/storage is introduced, and a collector/API/artifact failure cannot fail the underlying observation workflow.
- Removed repository-variable bindings for self-declared country, region, ASN, network type, and probe software version from all Update Configs jobs, deleted the Rust `ProbeVantage::from_env` environment-input path, and changed all four active Observation V2 entry points in `main.rs` and `polish_light.rs` to explicit no-vantage values. The old optional Observation V2 fields remain deserializable for historical schema compatibility, but current code cannot populate them from self-declared environment variables. Runner placement is stored separately and is not an ML feature, ranking signal, eligibility rule, quota, validation condition, or publication input.
- The runtime wiring test now asserts the absence of self-declared vantage variables, the test-only job gate, read-only permissions, the artifact retention bound, and removal of the local-only regional CLI/module.

#### Toolchain and exact-SHA validation correction

- The Regional Result Intake implementation commit `a0f063fe0f713d6686dbf5667ddce18b3c2166f4` had exact-SHA CI run `51595550912` fail at Rust toolchain setup. The runner log shows that `1.101.0` does not exist on `static.rust-lang.org` (HTTP 404); Rust compilation, formatting, tests, and Clippy were therefore skipped. This was not a passing code validation.
- Corrected `rust-toolchain.toml` to Rust `1.100.1`, the latest stable release listed by the official Rust release announcements as of 2026-12-24. The preceding 1.101.0 statement in §14.38 is superseded and incorrect.
- No Cargo dependency was added for the cancelled intake implementation; the existing dependency set and lockfile were not hand-edited. Existing GitHub Actions pins were not changed in this tranche.
- Exact-SHA functional CI run `51603238578` passed on signed source commit `86ea53c034cac3a242b2fbe0309605aa5e6e8e3c` (commit verification `verified=true`, reason `valid`). The complete `validate` job finished with no failed steps: Cargo.lock verification, workflow/shell/Python/Ruby contracts, all Python tests, Observation V2 runtime wiring, sing-box/Mihomo exports, all eight consumer golden fixtures, `cargo fmt --check`, full `cargo test`, ML V2 no-data fallback, Clippy, whitespace, and clean-worktree checks all passed. The earlier Rust-test failure on parent `ad6a19e97b550049e6e8fb1bdc8ae19dcaf714ed` was caused by four remaining `ProbeVantage::from_env()` call sites; the final source removes those reads and the exact signed SHA now passes. The collector/artifact still requires verification in a subsequent successful Observation-only workflow run; therefore Phase 6 remains IN PROGRESS / NOT ACCEPTED until a real `runner-vantage.json` artifact is produced and reviewed.

#### Scope and gates

- Phase 6 remains IN PROGRESS / NOT ACCEPTED, limited to GitHub-hosted runner-placement attribution. It cannot deliver independent regional/ISP coverage and does not authorize regional consumer claims.
- Phase 4 remains in progress and shadow-only. Phase 5 remains NOT STARTED and gated on formal Phase 4 acceptance. Phases 7–8 remain NOT STARTED. The all-phases deployment freeze remains active.
- All implementation changes remain on `test`. `main`, production subscriptions, and production workflows were not modified by this architecture correction.

### 14.40 Exact-SHA runner collector CI, interrupted live capture, and toolchain audit — 2026-12-24

#### Collector correction and code CI

- The final collector correction is on signed test HEAD abe0fb3d9167367af94b4b6a86e38a021b8ef534 (fix: bind runner placement logs to exact attempt). GitHub reports the commit signature as verified.
- Functional CI run 51605216008 (CI #3091) completed successfully against that exact SHA at 2026-12-24 14:40 UTC. Its validate job completed with 56 successful steps, three skipped steps, and no failed steps. This included Cargo.lock metadata verification, workflow/composite-action YAML, shell, Python and Ruby checks, all Python tests, Observation V2 runtime wiring, consumer export and golden-contract validation, Rust formatting, Rust tests, ML V2 no-data fallback, Clippy, whitespace, and clean-worktree checks. The related signing workflow run 51605216020 also succeeded. Signing is reported separately from the functional CI gate.
- The previous CI run for unsigned source SHA 818ad489e495ee535c6c84717daa2da683b09e3d was cancelled during the signing replacement. It is superseded by the successful exact-SHA run above.

#### Interrupted Observation-only run and artifact accounting

- Update Configs run #2370 (51604222528) used parent SHA fe7f848c482bcea333458a506daa7b8cc8449025, before the attempt-specific collector correction. The run was cancelled after the source collection and delayed Stability follow-up steps succeeded, while Light validation was in progress. Light validation therefore did not complete; ML Intelligence V2 evaluation and the later signed-observation verification step were skipped. The downstream runner-placement job was cancelled and no runner-vantage artifact was produced.
- The run did upload its cumulative Observation V2 snapshot as artifact 17775489356 (observation-v2-51604222528-1, 9,618,334 compressed bytes). The snapshot contained 75,961 signed records in total, including 3,768 records from run #2370. Those records remain part of the retained observation history, but the interrupted run is not a complete Light/ML evaluation and does not satisfy Phase 6 collector verification.
- Run #2370 cannot validate the new collector because it checked out the parent SHA, and its runner-placement job never ran to completion. The next required runtime evidence is a successful test-only Observation-only Capture run using abe0fb3... or a later test SHA, followed by review of its runner-vantage-{run_id}-{attempt} artifact and its exact run/attempt/job/SHA binding.

#### Toolchain, actions, and dependency automation audit

- The pinned Rust toolchain remains 1.100.1; Python remains 3.15.3; Ruby remains 4.0.10. These pins were checked against their official stable release sources for this audit. The attempted Rust 1.101.0 pin recorded in §14.38 was not a stable downloadable toolchain and remains superseded by the correction in §14.39.
- All external GitHub Actions used by the current workflows were checked against their official latest stable release tags and immutable commit SHAs. The current pins remain aligned: checkout v7.0.1, setup-python v7.1.0, upload-artifact v7.0.2, cache v6.1.0, github-script v9.0.0, setup-rust-toolchain v2.0.2, setup-ruby v1.349.0, create-pull-request v8.1.4, and CodeQL Action v4.39.7. No action pin change was needed.
- Dependabot updates GitHub Actions and Cargo daily. Rust toolchain updates remain owned by the coordinated runtime-pin updater, which reads rust-toolchain.toml and resolves the latest stable Rust release alongside the Python, Ruby, and composite-action pins. A parallel Dependabot rust-toolchain entry is intentionally not configured; the repository's policy test enforces this single-owner boundary. No Cargo manifest or lockfile was hand-edited; Cargo dependency updates remain under the existing daily Cargo updater. Section 14.41 records the rejected duplicate-updater attempt and its CI correction.

#### Scope and gates

- Phase 6 remains IN PROGRESS / NOT ACCEPTED, limited to GitHub-hosted runner-placement attribution. Functional CI validates the collector code, but a successful live runner-placement artifact from the corrected source SHA is still outstanding. No consumer-geography, ISP, ASN, or independent regional claim is authorized.
- Phase 4 remains IN PROGRESS / shadow-only and not formally accepted. Phase 5 remains NOT STARTED and gated on formal Phase 4 acceptance. Phases 7–8 remain NOT STARTED. The all-phases deployment freeze remains ACTIVE.
- The only repository changes in this addendum are on test: the Dependabot Rust toolchain updater and this handoff entry. No production workflow was dispatched by this work, and main was not modified.


### 14.41 Coordinated Rust toolchain updater ownership correction — 2026-12-24

#### CI failure and root cause

- The first maintenance commit (unsigned source SHA 8017583d40f11dacf30612e1269e9cb983cc1907) added a separate Dependabot rust-toolchain ecosystem entry. Its functional CI run 51608037163 failed in the existing core-pin workflow contract test.
- The failure was deterministic policy enforcement, not a runner or network failure: scripts/update/test_core_pin_workflow.rb rejected the duplicate ecosystem with the message "Rust toolchain updates must have one owner: the coordinated runtime-pin updater". The log also contained a temporary artifact-restore network warning, but that was non-fatal and was not the cause of the failed job. The signed replacement SHA 27704ed53941455bf74f0886756e254085adad74 then failed the same contract under CI run 51608200042; both intermediate failures came from the same temporary duplicate-updater configuration.
- The contract test and scripts/update/update_core_pins.py confirm that the coordinated runtime-pin updater already resolves the latest stable Rust version and updates rust-toolchain.toml together with the Python, Ruby, and composite-action pins. A separate Dependabot rust-toolchain updater would create competing ownership and is therefore prohibited by the repository's established policy.

#### Correction

- Removed the duplicate rust-toolchain ecosystem entry from .github/dependabot.yml. Daily Dependabot coverage for github-actions and Cargo remains unchanged; Rust remains under the existing coordinated runtime-pin updater.
- Updated §14.40 to describe the actual single-owner arrangement rather than the rejected parallel updater. No workflow, runtime pin, Cargo manifest, lockfile, or action pin was changed by this correction.
- The corrected maintenance commit is signed SHA adb848d7740b6acdcd6c8599a0d12534b7f93979; GitHub reports its signature as verified, reason valid. Signing workflow run 51608733118 completed successfully. Exact-SHA functional CI run 51608733149 (CI #3096) completed successfully against that same SHA at 2026-12-24 14:54 UTC. Its validate job had 56 successful steps, three skipped steps, and no failed steps, including the coordinated-updater policy test, workflow/YAML checks, Python and Ruby tests, Observation V2 wiring, consumer export and golden-contract validation, cargo fmt, cargo test, ML V2 no-data fallback, Clippy, whitespace, and clean-worktree checks.

#### Scope and gates

- This correction changes only .github/dependabot.yml and docs/ProxyRift_Roadmap_and_Handoff.md on test. No production workflow was dispatched, main was not modified, and the all-phases deployment freeze remains ACTIVE.
- Phase 6 remains IN PROGRESS / NOT ACCEPTED pending a successful live runner-vantage artifact from a test-only Observation-only Capture run using the corrected collector. Phase 4 remains IN PROGRESS / shadow-only; Phase 5 remains NOT STARTED and gated on formal Phase 4 acceptance.

### 14.42 Latest Rust release and branch-specific toolchain state — 2026-12-24

#### Official release and current pins

- The official Rust release notes now list Rust 1.101.0, dated 2026-12-24: https://doc.rust-lang.org/releases.html. This supersedes the earlier §14.40 point-in-time audit that identified 1.100.1 as latest stable before 1.101.0 was published.
- The coordinated core/runtime update merged to main as PR #384 in commit 118d28d4c8af473616d65dd19655cb2eb554c805, updating Rust 1.100.1 to 1.101.0 and Mihomo 1.19.35 to 1.19.36. The follow-up main Update Configs run #2371 (51605111337) completed successfully and generated data-only subscription commit 8fd947529e603e733750ed6ff68da476a6f1aa9c.
- Current main is 8fd947529e603e733750ed6ff68da476a6f1aa9c with Rust 1.101.0. Current test is a32ca846da27310a3010f41401dccc98de4d18dc with Rust 1.100.1.

#### Test-branch update boundary

- The successful exact-SHA code/config CI recorded in §14.41 ran on Rust 1.100.1. That result remains valid for the tested source; it does not validate Rust 1.101.0 on test.
- The repository's contract test enforces one owner for Rust toolchain updates: the coordinated runtime-pin updater. A separate Dependabot rust-toolchain entry or a manual rust-toolchain.toml edit would bypass that ownership rule, so neither was used.
- The existing core-pin workflow is scheduled daily and supports workflow_dispatch, but its generated PR base is fixed to main. The connected GitHub integration available in this task exposes read-only workflow inspection and run/status retrieval, not workflow dispatch. Therefore no authorized path was available here to run the coordinated updater against test. The test-branch 1.100.1 pin remains an explicit maintenance discrepancy, not an accepted latest-stable state. Resolve it through the coordinated updater with a test-targeted, policy-compliant GitHub Actions path; do not make a competing manual pin change.

#### Phase gates and branch ownership

- The main-branch changes above came from the repository's existing core/runtime and Update Configs automation. No change in this task was made to main.
- All changes in this task remain on test. Phase 6 remains IN PROGRESS / NOT ACCEPTED pending a successful live runner-vantage artifact from a test-only Observation-only Capture run using the corrected collector. Phase 4 remains IN PROGRESS / shadow-only and not formally accepted. Phase 5 remains NOT STARTED; Phases 7–8 remain NOT STARTED; the all-phases deployment freeze remains ACTIVE.

### 14.43 Safe main-to-test synchronization, exact-SHA verification, and phase-capture boundary — 2026-12-24

#### Branch synchronization and exact-SHA verification

- The safe main-to-test integration used the merge base `d840fc9f7fe964e97c286e1f0b2c155d07bff77a`, initial test HEAD `43c3bff36b7dc3fba835bf8e723799a155801820`, and initial main HEAD `2ebcbd061b3772c41d7aa0df1d3d9b57a206f6b2`. Merge commit `31670bc4b8b61856868874c46badb641b1a3d38c` preserves test as its first parent and main as its second parent. No reset, force-push, or direct main write was used.
- Main subsequently advanced through its ordinary scheduled Update Configs snapshot to `03d46979548dd41db79925a3c6368aee9820fadd`, commit message `Update subscriptions and validation state`. Its complete diff from the synchronized main baseline is limited to 13 `subscriptions/*` state/output files. Current test is therefore 484 commits ahead of main and one production snapshot commit behind it. Do not merge that one snapshot into test: it would replace branch-local test measurement/training state with production-generated state. No source, workflow, toolchain, or policy commit is missing from test.
- `rust-toolchain.toml` is now `1.101.0` on both branches, and `Cargo.lock` matches. This arrived through the main-to-test integration; it was not a manual toolchain edit or a second pin owner.
- Exact synchronized code HEAD: `68941deee7674ef7930cdb97e88d009342ca8f4d`. GitHub reports its signature as verified. Exact-head CI run `51656115344` completed successfully (60 completed validation steps, no failed steps); exact-head signing run `51656115312` completed successfully. The CI exercised Rust formatting, `cargo test --release --all-targets`, ML Intelligence V2 no-data fallback smoke coverage, Clippy, repository workflow/runtime tests, and whitespace/worktree checks.
- `.github/workflows/phase4-lockfile-sync.yml` is absent from test. No new workflow file, PR, production dispatch, subscription publication, or main-branch edit was made in this task. The canonical roadmap remains on test only.

#### Current Update Configs and Phase 6 capture boundary

- The historical observation-only path was deliberately removed by commit `cfc5659fa1c245a442a1f5e67d272f276b7064de` (`refactor(workflow): remove observation-only update mode`). The current `scripts/update/test_observation_v2_runtime.rb` explicitly requires that `.github/workflows/update.yml` contain no `observation_only` input and no `observe` or `runner-vantage` jobs; it also requires one ungated normal collection path and unconditional cleanup/status handling. Do not restore that mode or those jobs without explicit approval.
- This intentional removal makes the older §14.39/§14.42 wording about an existing opt-in Observation-only Capture workflow stale relative to current code. `scripts/update/collect_runner_vantage.py` remains in the tree, but its expected Observation-only Capture source job is not currently wired into `update.yml`; no successful live `runner-vantage.json` artifact exists for the corrected collector.
- Do not use the normal `Collect & Validate` job on test as a substitute. `scripts/update/publish_common.py` fetches and resets to `origin/main`, then pushes generated outputs with `git push origin HEAD:main`. Dispatching the normal Update Configs workflow from test can therefore publish test-generated subscription/state files to main, contrary to the deployment freeze. No such dispatch was performed.
- Phase 6 remains IN PROGRESS / NOT ACCEPTED, but its live evidence path is blocked until an explicitly approved, non-publishing test-only capture design is available. Any replacement must remain within the existing workflow file (no new workflow file), keep production collection/publication skipped, use least-privilege read access for runner-log collection, bind evidence to exact run/attempt/job/SHA, and upload the resulting `runner-vantage.json` for review.
- This capture-policy conflict must be resolved before claiming Phase 6 evidence. The collector's presence, historical runner logs, or CI unit tests do not substitute for the required live artifact.

#### Phase gates and next action

- Phases 0–3 remain COMPLETE / ACCEPTED as recorded in §14.4.
- Phase 4 remains IN PROGRESS / shadow-only / NOT ACCEPTED pending representative signed positive and negative observations, repeated independent holdouts, calibrated improvements over matched baselines, adequate subgroup coverage, mature Stability follow-ups, and a reviewed activation/fallback policy.
- Phase 5 remains NOT STARTED and gated on formal Phase 4 acceptance. Do not begin adaptive selection implementation or benchmark work before that gate.
- Phase 6 remains IN PROGRESS / NOT ACCEPTED and blocked on the safe-capture decision above. Phases 7–8 remain NOT STARTED. The all-phases deployment freeze remains ACTIVE.
- Continue with the first incomplete gate, Phase 4, while preserving the explicit Phase 5 dependency. Before modifying the current workflow to reintroduce a guarded read-only capture mode, obtain the owner's approval because the existing workflow contract intentionally forbids that mode.

### 14.44 Branch-scoped publishing safety and test-only runner-placement capture — 2026-12-25

#### Main-to-test synchronization and publication boundary

- The safe main-to-test sync from §14.43 is retained. Current main at this checkpoint is `13432636477d80b2d3f9a43ba4ffbc13127e59d3`; current test source HEAD before this handoff append is `0eaa4b21f26ec0ec4234ede0484e035bb44c60d3`. Test is 493 commits ahead and zero commits behind main. The remaining 13-path `subscriptions/*` difference is the branch-local snapshot/state difference, not missing source code. Do not copy production subscription or Light-training state into test.
- The normal Update Configs publisher was unsafe for a test run because `scripts/update/publish_common.py` previously fetched/reset `origin/main` and pushed to `HEAD:main`. Cache cleanup also queried the main ref unconditionally, and final status attached to the latest main SHA. These are now branch-scoped:
  - Publisher accepts only `GITHUB_REF_NAME=main|test`, otherwise fails closed. It fetches/resets `origin/<branch>` and pushes to `HEAD:<branch>`.
  - Light state-only publication uses the same branch-scoped path and preserves subscription outputs.
  - Cache cleanup accepts only main/test and queries `refs/heads/<branch>`.
  - Update Configs commit status follows the branch that triggered the run, rather than always attaching status to main.
- Branch isolation is covered by bare-Git integration tests for generated subscriptions, Light learning-state-only publishing, cache cleanup, unsupported branch rejection, main/test ref separation, retries, and preservation of the untouched branch. No production workflow was dispatched by this work.
- Exact signed source HEAD for this branch-safety layer was `4b93e75c46995a4f19ff0840b6fae71030d863d7`; exact-SHA CI run `51672692969` and signing run `51672693027` both succeeded. CI covered all publisher/cache branch-isolation tests, Rust formatting/tests, ML no-data fallback, Clippy, whitespace and clean-worktree checks.

#### Phase 6 — test-only GitHub-hosted runner-placement evidence

- The previous collector was wired to the deliberately removed `Observation-only Capture` job. Its historical run `51614324887` uploaded artifact `17781382755`, but the JSON reported `status=unavailable` / `github_job_log_unavailable`; this artifact is not usable placement evidence.
- Replaced that stale source binding with the normal `Collect & Validate` job and added `runner-placement-evidence` to the existing `.github/workflows/update.yml` only. No new workflow file was added and the removed `observation_only` input/job was not restored.
- The new follow-up runs only when the workflow ref is `test` and `needs.collect.result == 'success'`; it has `continue-on-error: true`, a 10-minute limit and only `actions: read` / `contents: read` permissions. It checks out the same test source, runs the collector, and uploads only `runner-vantage-{run_id}-{attempt}` with 30-day retention. It does not publish subscriptions or write repository content.
- The collector now requires `GITHUB_REF_NAME=test`, `RUNNER_ENVIRONMENT=github-hosted`, an exact workflow-run attempt record with `head_branch=test`, matching attempt and SHA, and a completed successful `Collect & Validate` job whose `head_sha` matches `GITHUB_SHA`. Any missing/mismatched link returns an explicit `unavailable` reason; it never infers a region from another job or from user-supplied variables.
- Added tests for non-test branch rejection, run SHA mismatch, source-job SHA mismatch, attempt binding, unavailable log/archive cases, and valid metadata extraction. The existing runtime contract verifies test-only gating, least-privilege permissions, exact run/attempt/SHA/ref inputs, immutable artifact-action pin, and retention.
- Exact implementation HEAD: `0eaa4b21f26ec0ec4234ede0484e035bb44c60d3`. GitHub reports the commit signature as verified. Exact-SHA functional CI run `51673601504` completed successfully; signing run `51673601521` completed successfully. The validate job completed with zero failed steps, including Python/Ruby/workflow contracts, collector tests, publisher/cache branch-isolation tests, eight consumer golden fixtures, `cargo fmt --all -- --check`, `cargo test --release --all-targets`, ML no-data fallback, `cargo clippy --release --all-targets -- -D warnings`, whitespace and clean-worktree checks.
- No live `runner-vantage.json` from the new normal-collection source has been produced yet. The connected GitHub integration in this session exposes run/status/artifact reads and reruns, but no workflow-dispatch action. Therefore no manual Update Configs run was triggered here. The owner must use the existing Actions UI to run the existing `Update Configs` workflow on branch `test`; the follow-up job will be skipped on main. Phase 6 remains IN PROGRESS / NOT ACCEPTED until the uploaded artifact reports `status=observed` and its run/attempt/job/SHA binding is reviewed.

#### Phase 4 — live model evidence remains the first incomplete gate

- Phase 4 remains IN PROGRESS / shadow-only / NOT ACCEPTED. The latest inspected ML report still has insufficient negative-label counts for connectivity and strict-validation calibration/test partitions, no independent target-disjoint test coverage, inadequate cross-run Stability evidence, and no accepted calibrated lift over matched baselines. A component marked `shadow_ready` is not sufficient for Phase 4 acceptance.
- Preserve outcome semantics: Unknown, NotTested, TargetUnavailable, timeout/measurement errors, skipped work and ambiguous target-health results must not be relabelled as proxy failures. Continue collecting verified positive/negative direct-probe evidence and mature delayed Stability pairs. Keep all ML outputs out of ranking, eligibility, quotas, validation and publication.
- Phase 5 remains NOT STARTED and gated on formal Phase 4 acceptance. Phases 7–8 remain NOT STARTED. The all-phases deployment freeze remains ACTIVE.
- Next permitted work: collect a normal Update Configs run on test through the existing workflow UI, review its Observation V2 and ML artifacts, and inspect the new runner-placement artifact. Then continue Phase 4 evidence-gap analysis; do not begin Phase 5 before the formal Phase 4 acceptance criteria are met.


### 14.45 Handoff ownership and Phase 4 production-evidence source — 2026-12-25

#### Handoff ownership — test only

- The canonical roadmap/handoff and every related phase handoff, run ledger, ML tracking record, continuity note, or status document must exist and be edited only on `test`.
- `phase4-ml-monitoring` is an implementation/monitoring code branch, not a documentation owner. It must not contain a copy of the master handoff or a separate handoff/run-ledger Markdown file. The same restriction applies to `main` and every other branch.
- Do not create a branch-local substitute when monitoring work needs a handoff update. Put run IDs, exact SHAs, artifacts, metrics, blockers, fixes, and next actions into this file on `test`.
- Keep `docs/` exclusively on `test`. Any promotion or PR from another branch must exclude the whole directory and all handoff material.
- This is a documentation-ownership rule only. It does not move Phase 4 implementation code to `test` or change the allowed source branch for production evidence.

#### Phase 4 source and workflow boundary

- The ML Intelligence V2 production evidence source is `main`, because the live production Update Configs workflow and its ML evaluator run on `main` in shadow-only mode. Do not dispatch normal Update Configs on `test` for Phase 4 evidence collection.
- `test` remains the canonical handoff/documentation branch and the normal development/validation branch for the wider roadmap. It is not the source of production ML run artifacts.
- Keep production SpeedRanking metrics separate from ML Intelligence V2 metrics. A successful production workflow, a trained SpeedRanking model, or a shadow-ready task does not by itself pass the Phase 4 gate.
- Use only real, signed Observation V2 records and actual validation measurements. Preserve `Pass`, `Fail`, `Unknown`, `NotTested`, and `TargetUnavailable` separately. Never manufacture negative labels, disjoint IDs, byte counts, or stability pairs.

#### Baseline — Update Configs run #2377

- Baseline run: `51670408798`, attempt 1, production branch `main`, SHA `13432636477d80b2d3f9a43ba4ffbc13127e59d3`; completed successfully on 2026-12-24.
- Artifact IDs: overview `17804511034`; Light validation `17804525877`; SpeedRanking `17804530862`; Observation V2 `17803889519`; ML Intelligence V2 `17803734856`.
- Observation V2 contained 4,097 signed rows across two runs, including 3,035 direct-probe rows. Stage coverage included TransportReachability 400, but StrictValidation, Stability1MiB, SustainedStream9MiB, and Reconnect each had zero rows in the ML input history.
- Light validation itself did run: Stability 1 MiB passed for 390/450 attempts; Sustained 9 MiB passed for 246/314 attempts; 146 candidates were selected. Those results were in the separate Light validation artifact and were not represented as full-candidate Observation V2 stage history. Do not treat the absence of ML rows as proof those validation operations did not execute.
- ML Intelligence V2 had 400 connectivity-stage rows: 312 accepted (295 positive / 17 negative) and 88 unknown; 303 candidates, 287 sources, and two runs. There were no train/calibration/test rows; Strict and Sustained classifiers had zero rows; all three regressors had zero eligible rows; Stability pairs were zero. All six ML tasks were not ready. Phase 4 remained IN PROGRESS / NOT ACCEPTED / shadow-only.
- Separate production SpeedRanking: Ridge trained; 8,970 candidates scored from 12,112 speed samples; train 10,045 / holdout 747; MAE 0.526 versus 0.563 baseline; top-20% lift 1.52x. These are SpeedRanking results, not Phase 4 ML Intelligence V2 acceptance evidence.

#### First evidence gap to resolve

- Prioritize completing the producer path that writes real Light validation stages and their measured byte/duration/throughput values into signed Observation V2 history. Attach source and target provenance from the actual attempt.
- Audit the full validation-to-observation path before changing model thresholds or relaxing readiness requirements. A missing stage record is a producer/instrumentation gap; insufficient sample size remains insufficient evidence, not a reason to weaken the acceptance gate.
- Continue collecting independently grouped candidate/source/endpoint/run evidence, proxy-specific negative labels with healthy target confirmation, and delayed Stability reconnects from separate workflow runs 25 minutes to 24 hours after a qualifying 9 MiB pass.
- Keep every ML task shadow-only and out of ranking, selection, eligibility, quotas, validation, and publication until all Phase 4 dataset, holdout, calibration, baseline-lift, subgroup, regression, Stability, and policy-review gates pass.


### 14.46 Phase 4 Light Observation V2 producer PR — 2026-12-25

#### PR and branch isolation

- Open PR: #388, `Capture real Light validation evidence for ML Intelligence V2`, from `phase4-ml-monitoring` into `main`: https://github.com/rekt0ro/ProxyRift/pull/388
- Current reviewed head: signed commit `aeba2f8c039a6bc3bdfd8b66598b5afd8505a2c7`, GitHub verification `verified=true`, reason `valid`.
- Exact PR changed paths: `src/bin/polish_light.rs`, `src/validator.rs`, and `src/singbox.rs`. No `docs/`, subscription/state, workflow, or configuration files are part of the PR.
- CI run `51684544557` on the exact signed PR head completed successfully. The validate job passed `cargo fmt --all -- --check`, `cargo test --release --all-targets`, `cargo clippy --release --all-targets -- -D warnings`, Python/Ruby/source/workflow checks, consumer export validation, publisher retry and branch-isolation tests, Light learning-state-only publishing tests, whitespace, and clean-worktree checks.
- CodeQL run `51684544483` on the same head: Python, Ruby, and Actions analysis completed successfully; Rust analysis was still running at this checkpoint. Re-verify its final conclusion before treating the full security-analysis suite as complete.
- PR remains OPEN and unmerged. Do not merge it automatically. Keep `phase4-ml-monitoring` until the owner merges PR #388; only after the merge, delete that implementation branch as requested.
- `main` remained at `edc239b4335f6f33e64a4a4ac43ea06cbf200fcf`; `test` remained at `46305a76f9ff1312638be8ac0e9199b5132d63de` when checked. No direct writes were made to either branch. The handoff remains exclusively on `test`.

#### Implementation and safety boundary

- The PR adds the missing Light Observation V2 producer path: real Light precheck, a bounded independent strict shadow sample, 1 MiB Stability, 9 MiB sustained-stream evidence with measured byte counts, and delayed cross-run reconnect records. It uses the existing HMAC-scoped Observation V2 store and source/candidate provenance.
- Sample budgets and time windows are bounded. The delayed Stability follow-up uses a distinct logical run suffix normalized to its physical workflow run so it cannot create holdout leakage.
- Incomplete measurements and ambiguous failures remain `Unknown`; independently confirmed target outages remain `TargetUnavailable`. The summary-only strict API does not manufacture negative labels.
- The branch was adjusted to the production `main` SpeedRanking API: speed-prior availability uses `SpeedRankingScores::trained()`, not the test-only `has_candidate_history()` method.
- No ML score influences production ranking, selection, eligibility, quotas, validation, or publication. No hard validation rule or acceptance threshold is relaxed.

#### Phase status and next action

- This PR corrects the missing Light evidence producer; it does not by itself satisfy Phase 4 acceptance. Phase 4 remains IN PROGRESS / NOT ACCEPTED / shadow-only until representative labels, independent candidate/source/endpoint/run holdouts, calibration, matched-baseline lift, subgroup checks, delayed Stability outcomes, and policy review all pass.
- Phase 5 remains NOT STARTED and blocked on formal Phase 4 acceptance. The all-phases deployment freeze remains ACTIVE.
- Next: verify the final CodeQL Rust result for the exact signed PR head, keep the PR unmerged pending owner review, and after owner merge delete `phase4-ml-monitoring`. Continue handoff edits only on `test`.

### 14.47 Phase 4 Light Observation V2 persistence failure fix PR — 2026-12-25

#### Root cause and implementation

- Production Update Configs run #2389 (51770811476, attempt 1) completed successfully on main, but Light stage capture still failed. The Light pipeline itself measured 1 MiB Stability 359/409 and 9 MiB sustained transfer 223/290; the ML shadow report still loaded 4,206 pre-existing signed Observation V2 rows and reported zero ready classifiers/regressors. These are pre-fix production observations, not proof the new fix has run.
- Root cause found in the Observation V2 record validator: Pass unconditionally required successes greater than zero, while the Light producer correctly represents PublicationEligibility as derived selection evidence with zero probe attempts and zero probe successes. That contradiction rejected derived PublicationEligibility records and caused the entire Light stage batch append to fail, leaving no Light-stage rows.
- The fix permits zero-attempt/zero-success Pass only when evidence_kind is DerivedSelection; the record's stage validation already restricts that evidence kind to PublicationEligibility. Direct-probe Pass records still require actual successful probe evidence, and derived records are rejected if they carry probe attempts or successes.
- Added a unit regression test for validator semantics and an end-to-end Light publication regression test covering record creation, signed append, and read-back. The Light capture warning now includes the returned error text, preserving the existing non-blocking subscription-output behavior while exposing the failure reason without logging proxy config or credentials.
- No model readiness threshold, label semantics, production ranking, candidate selection, eligibility, quota, validation, or publication policy was relaxed or changed.

#### PR and verification

- PR #390: https://github.com/rekt0ro/ProxyRift/pull/390 — Fix Light Observation V2 derived publication persistence, source branch fix/ml-light-observation-persistence, target main.
- Latest PR head: 73ba9f1ba09f3dc7ffc3f9a901d7fa58829a69f3; GitHub commit signature is verified. The PR is open, unmerged, and mergeable at this checkpoint.
- Exact-head CI run 51775398521 completed successfully. The validate job passed cargo fmt --all -- --check, cargo test --release --all-targets, cargo clippy --release --all-targets -- -D warnings, whitespace checks, Python tests, repository runtime/workflow contracts, and the remaining configured validation steps.
- Exact-head CodeQL run 51775398557 completed successfully for Rust, Python, Ruby, and Actions. Signing run 51775396806 completed successfully.
- The final PR diff contains only src/bin/polish_light.rs and src/observation_v2.rs. The branch is three commits ahead and one production snapshot commit behind current main; the comparison reports only these two source paths as changed, and GitHub reports the PR mergeable. Do not copy production subscription/state files into test.
- No PR merge was performed. No direct source-code write was made to main or test. The canonical handoff update is recorded on test only.

#### Next action and phase gate

- After PR #390 is merged, allow a subsequent normal Update Configs run on main to exercise the corrected producer. Inspect its signed Observation V2 artifact and confirm LightPrecheck, StrictValidation, Stability1MiB, SustainedStream9MiB, PublicationEligibility, and any eligible cross-run Reconnect evidence are present. Check the warning/error output and stage counts; a green workflow alone is not sufficient.
- Keep ML Intelligence V2 shadow-only and Phase 4 IN PROGRESS / NOT ACCEPTED until representative labels, independent candidate/source/endpoint/run holdouts, calibration, matched-baseline lift, subgroup checks, delayed Stability outcomes, and policy review all pass. Production SpeedRanking results remain a separate model track.
- Phase 5 remains NOT STARTED and blocked on formal Phase 4 acceptance. The all-phases deployment freeze remains ACTIVE.

### 14.48 Phase 4 Light Observation V2 normalized candidate grouping fix PR — 2026-12-25

#### Production evidence and root cause

- Production Update Configs run #2390 (51778142079), executed after PR #390 merged into main, completed successfully on merge commit 3ddfcf8564a7bd28ffed6c43ab4d6743ebc48a31. Light published 126/200 configs; 1 MiB Stability measured 370/422 and 9 MiB sustained transfer passed 210/279.
- Despite successful publication, Light Observation V2 capture failed with `candidate advanced after a non-pass validation outcome`. The signed Observation V2 corpus loaded 4,197 records, but the run did not append the Light stage batch. ML shadow reported 0/3 classifiers and 0/3 regressors ready. These results do not indicate a production subscription publication failure.
- The transition validator groups records by normalized HMAC candidate fingerprint, source fingerprint, run ID, and attempt index. Candidate fingerprinting intentionally normalizes presentation aliases, including VMess `ps` names and URI fragments. The Light producer previously deduplicated raw config strings instead, so two presentation aliases of one candidate/source could produce overlapping stage chains and violate the validator's progression invariant.
- The correction groups candidate aliases by normalized candidate fingerprint plus source identity before creating the Light stage chain. Probe attempt/results are aggregated across aliases into one coherent set of LightPrecheck, StrictValidation, Stability1MiB, SustainedStream9MiB, Reconnect, and PublicationEligibility records. ReusedPrecheck provenance follows the exact alias supplying the selected precheck measurement; the validator and quality thresholds are not weakened.
- Added a regression test with VMess candidates whose only difference is the presentation `ps` field. It checks normalized grouping, aggregation across aliases, signed append, and read-back of one coherent stage chain.

#### PR and verification

- PR #391: https://github.com/rekt0ro/ProxyRift/pull/391 — Fix Light Observation V2 candidate stage deduplication.
- Source branch: `fix/light-observation-stage-dedup`, created directly from main at e55b4c7a679467ec9d1b1071851e8b72b241039f. PR #391 targeted main and was merged by the repository owner on 2026-12-25 at 12:36:45 UTC. Merge commit: e31e6b2430b4dee290c954ad2a0eae008047bd22; GitHub reports the merge commit signature as Verified. The PR head was signed and verified at 7827c54b23ee272f8bb23b4535fb4357b5ff9d6c.
- Exact-head PR CI run #3192 (51785729129) completed successfully on signed commit 7827c54b23ee272f8bb23b4535fb4357b5ff9d6c. It passed Python tests, Phase 4 Observation V2 runtime wiring, repository/workflow policy checks, sing-box/Mihomo validation, publishing retries, `cargo fmt --all -- --check`, `cargo test --release --all-targets`, `cargo clippy --release --all-targets -- -D warnings`, and `git diff --check`. The new VMess presentation-alias regression test passed. CodeQL run 51785729118 also completed successfully for the exact PR head.
- Post-merge main CI run #3193 (51786134399) completed successfully on merge commit e31e6b2430b4dee290c954ad2a0eae008047bd22 with the same Python, repository-policy, export, Rust formatting, full Rust test, Clippy, and whitespace checks all green.
- Source diff was limited to `src/bin/polish_light.rs`. No source-code changes were made on test; this handoff entry is a documentation-only change on test.

#### Next action and phase gate

- Post-merge verification remains outstanding: run normal Update Configs on main and inspect the next signed Observation V2 artifact. Confirm the Light capture warning is absent and the run contributes LightPrecheck, StrictValidation, Stability1MiB, SustainedStream9MiB, PublicationEligibility, and eligible delayed/cross-run Reconnect evidence. Reconcile stage counts against candidate-level outcomes; a green workflow and successful subscription output alone are not sufficient. Run #2390 predates PR #391 and cannot verify this merge.
- Keep ML Intelligence V2 shadow-only and Phase 4 IN PROGRESS / NOT ACCEPTED until representative labels, independent candidate/source/endpoint/run holdouts, calibration, matched-baseline lift, subgroup checks, delayed Stability outcomes, and policy review all pass. Production SpeedRanking remains a separate track.
- Phase 5 remains NOT STARTED and blocked on formal Phase 4 acceptance. The all-phases deployment freeze remains ACTIVE.


### 14.49 Phase 4 Observation V2 history restore naming fix PR — 2026-12-25

#### Production diagnosis

- Update Configs run #2392 (51792656972, attempt 1) ran on main commit 38d0eff2756dde337cb4517403cc54bdab9960f5 and completed successfully. Its publication step produced main commit 7bccedfe1b25e446da2a282c5d9037c1d18a695c (`Update subscriptions and validation state`). Light published 151/200 configs; all 151 published configs passed the sing-box 10 MiB validation report. Signed Light stage capture appended 6,000 records, with no Light capture-failure warning.
- The Observation V2 restore log nevertheless reported that it restored history from Update Configs run 51653249317, even though the immediately preceding production run #2391 (51786152657) had uploaded both its signed Observation V2 history artifact and ML shadow report.
- The restore scanner only recognized legacy names of the form `observation-v2-<workflow_run_id>-<attempt>` and `ml-intelligence-v2-<workflow_run_id>-<attempt>`. The current artifact uploader names the files `ProxyRift • Run #2391 • 03 Observation V2 history • Attempt 1` and `ProxyRift • Run #2391 • 04 ML Intelligence V2 shadow • Attempt 1`. Here `2391` is the workflow run number, not the global GitHub workflow-run ID `51786152657`. The scanner rejected the current artifacts when the filename number did not match `workflow_run.id`, then fell back to the older legacy-named corpus.
- Consequently, the #2392 ML input contained 10,229 rows but none from #2391: 8,085 rows belonged to #2392 and 2,144 came from the older restored run 51653249317. The #2391 artifact itself contained 8,013 current-run records. The absent #2391 records prevented the delayed follow-up selector from seeing otherwise time-qualified same-candidate/source history; the #2392 report therefore had zero accepted cross-run Reconnect pairs.
- The workflow step `Persist Light learning state` being skipped in #2392 was expected, not a persistence failure. That step is a fallback used when published-output preparation fails. On the successful publication path, `publish_generated_changes.py` commits the Light history, Light training, candidate ledger, and source registry state with the generated subscriptions. The fallback condition was left unchanged.

#### Implementation and regression coverage

- The restore scanner now accepts both the current human-readable artifact names and the legacy names. For current names it takes the authoritative workflow-run identity from GitHub's `workflow_run.id` metadata and pairs the Observation V2 history with the ML shadow report by workflow-run ID and attempt. Legacy filenames continue to be accepted only when their embedded run ID matches the GitHub metadata.
- Existing branch, repository, retention, archive-size, HMAC-key, and signed-store validation remains in place. No validation thresholds, direct-probe requirements, negative-label semantics, or ML readiness gates were relaxed.
- Added Python regression tests for current artifact naming where run number differs from workflow-run ID, mismatched artifact attempts, and legacy filename/run-ID mismatch. Existing legacy artifact tests remain.
- Added a Rust regression test proving that a restored direct 9 MiB pass becomes eligible for a delayed reconnect follow-up inside the configured age window, and that a recorded direct reconnect suppresses a duplicate follow-up. The production reconnect selector and its 25-minute-to-24-hour window were not weakened.

#### PR, branch, and verification

- PR #392: https://github.com/rekt0ro/ProxyRift/pull/392 — Fix Observation V2 restore with readable artifact names. Source branch: `fix/observation-v2-artifact-restore`; base: `main`.
- Final PR head: `93e73d7f53470b6cf47cc031ab121911a8184705`. GitHub reports the commit signature as Verified. The PR contains only `scripts/update/sync_observation_v2.py`, `scripts/update/test_sync_observation_v2.py`, and the focused regression test in `src/bin/polish_light.rs`; it contains no handoff or other documentation files.
- Exact-head CI run #3197 (51800743736) completed successfully on the signed PR head. Python tests, Phase 4 Observation V2 runtime wiring, repository/workflow checks, sing-box and Mihomo export validation, publishing/retry and state-persistence tests, `cargo fmt --all -- --check`, `cargo test --release --all-targets`, `cargo clippy --release --all-targets -- -D warnings`, and whitespace validation all passed.
- Exact-head signing workflow run 51800739414 completed successfully. The CodeQL Python, Ruby, and Actions analyses completed successfully; Rust CodeQL analysis was still running at this handoff checkpoint and is not part of the required code-CI completion gate.
- PR #392 remains OPEN and unmerged. No source changes were made directly to `main` or `test`; this section is the canonical documentation-only update on `test`.

#### Next production verification and Phase 4 gate

- After PR #392 is merged by the owner, inspect the next normal Update Configs run on `main`. Confirm that Observation V2 restore selects the preceding run's current-name artifact (rather than falling back to an older legacy corpus), and that the restored corpus includes the previous run's records.
- Check whether the delayed follow-up selector logs eligible candidates and whether direct cross-run reconnect records are appended. Verify the actual signed Reconnect records, their candidate/source linkage, timestamps, direct-probe evidence, and corresponding ML stability accepted-sample count. A successful restore or a green workflow alone does not establish a Stability label.
- Phase 4 remains IN PROGRESS / NOT ACCEPTED / shadow-only. This fix repairs the evidence-history continuity path; it does not establish representative labels, independent candidate/source/endpoint/run holdouts, calibration, matched-baseline lift, subgroup quality, sufficient Stability samples, or policy acceptance. Production SpeedRanking remains separate and active.
- Phase 5 remains NOT STARTED and blocked on formal Phase 4 acceptance. The all-phases deployment freeze remains ACTIVE.

### 14.50 Phase 4 Observation V2 successful-snapshot restore and cancelled-attempt exclusion PR — 2026-12-25

#### Production diagnosis — Update Configs #2395

- Run #2395 (51808023931, attempt 1) completed successfully on main at merge commit 838d4276f87aeb4f34b44c4d5917905d10c358db from PR #392. Light publication succeeded with 153/200 configs, and the run appended 6,000 signed Light stage summaries. The Observation V2 capture producer itself did not fail.
- The restore log selected Update Configs run #2394 (51807418512). GitHub reports #2394 as cancelled: its Collect & Validate job was cancelled during collection, before Light subscription building and publication. Its partial Observation V2 artifact nevertheless existed and contained 1,340 rows.
- The #2395 corpus contained 11,469 rows: 7,985 from #2395, 1,340 from cancelled #2394, and 2,144 from the older legacy run 51653249317. It contained no rows from successful, retained runs #2391 (51786152657), #2392 (51792656972), or #2393 (51799988925), even though their Observation V2 artifacts were still available.
- The scanner introduced by PR #392 correctly parsed modern artifact names and used workflow_run.id, but treated the existence of a matching Observation V2/ML artifact pair as proof of completion. It did not query the workflow attempt's actual conclusion, and it selected only the newest artifact instead of recovering missing history from earlier successful snapshots.
- All 1,000 Reconnect rows in #2395 were NotTested, with no accepted direct reconnect evidence. The earlier #2391, #2392, and #2393 artifacts contained 154, 149, and 154 direct 9 MiB passes respectively. The missing history prevented the follow-up selector from evaluating those older observations in the #2395 restored store. Do not treat timestamp overlap alone as a verified Reconnect label.

#### Implementation and regression coverage

- The restore scanner now resolves each artifact to its exact GitHub workflow-run attempt and verifies run ID, attempt number, workflow name/path, repository identity, branch, completion status, and conclusion. Only completed successful Update Configs attempts can supply history.
- Cancelled, failed, still-running, or unverifiable attempts are excluded by the exact (workflow_run_id, attempt) pair. This also preserves a successful earlier attempt when a later retry of the same workflow run is cancelled.
- Restore no longer relies on a paired ML shadow artifact as a substitute for workflow completion. It merges missing records across retained successful snapshots, de-duplicates by observation_id, rejects conflicting IDs, filters expired records, enforces the existing record/store size limits, sorts deterministically, and atomically writes the merged corpus.
- Added regression coverage for the #2393-success / #2394-cancelled scenario, snapshot backfill and de-duplication, unknown workflow-attempt metadata, cancelled retry versus successful earlier attempt, modern artifact naming, actual workflow-run identity, mismatched attempts, observation-ID collisions, retention/size limits, and fallback when a snapshot is invalid.
- No workflow YAML, publication behavior, candidate-selection limits, validation thresholds, direct-probe requirements, negative-label semantics, or ML readiness gates were changed. The source change is limited to scripts/update/sync_observation_v2.py and scripts/update/test_sync_observation_v2.py.

#### PR, branch, and verification

- PR #392 was merged by the repository owner on 2026-12-25 at 15:34:49 UTC. Its merge commit is 838d4276f87aeb4f34b44c4d5917905d10c358db. This supersedes the earlier open/unmerged checkpoint recorded in §14.49.
- PR #393: https://github.com/rekt0ro/ProxyRift/pull/393 — Restore Observation V2 from successful workflow snapshots. Source branch: fix/observation-v2-successful-snapshot-merge; target: main.
- Final PR head: 34b66613f14b5470d7fd8a125b8c2dd209b9e93e; GitHub reports its commit signature as Verified. The PR contains only the two restore-script/test files listed above. The PR is mergeable and remains OPEN / UNMERGED.
- Exact signed-head CI run 51832174817 completed successfully. Python syntax and all Python tests (including 20 Observation V2 restore tests), Ruby syntax/tests, shell and workflow checks, Observation V2 runtime wiring, publisher/retry tests, sing-box and Mihomo export validation, cargo fmt --all -- --check, cargo test --release --all-targets, cargo clippy --release --all-targets -- -D warnings, and whitespace validation all passed.
- Exact-head signing workflow completed successfully. CodeQL Actions, Python, and Ruby analyses completed successfully; Rust CodeQL was still running at this checkpoint and is outside the required code-CI completion gate.
- No merge was performed. No source-code change was made on main or test; this section is the canonical documentation-only update on test.

#### Next production verification and Phase 4 gate

- After PR #393 is merged by the owner, inspect the next normal Update Configs run on main. Confirm that restore skips #2394's cancelled attempt, recovers the missing successful #2391–#2393 history, and reports the merged snapshot/record counts. Inspect the signed artifact itself; a restore log by itself is insufficient.
- Confirm that delayed Stability selection sees the restored direct 9 MiB passes and that the run appends actual direct Reconnect records with correct candidate/source linkage and timestamps. Reconcile the ML Stability accepted-sample count against those signed records.
- Keep ML Intelligence V2 shadow-only and Phase 4 IN PROGRESS / NOT ACCEPTED until representative labels, independent candidate/source/endpoint/run holdouts, calibration, matched-baseline lift, subgroup quality, sufficient Stability samples, and policy review all pass. Production SpeedRanking remains separate and active.
- Phase 5 remains NOT STARTED and blocked on formal Phase 4 acceptance. The all-phases deployment freeze remains ACTIVE.



### 14.51 Phase 4 Observation V2 successful-snapshot restore production verification — 2026-12-26

#### PR #393 merge and production run boundary

- PR #393, [Restore Observation V2 from successful workflow snapshots](https://github.com/rekt0ro/ProxyRift/pull/393), was merged by the repository owner on 2026-12-25 at 18:58:35 UTC. Merge commit: `92c27add68efaa677d6f34e2d5ae86ad6d3bc627`. The change verifies the exact GitHub workflow attempt before accepting a history snapshot, excludes cancelled/failed/unverifiable attempts, and merges missing records across retained successful snapshots.
- The six Update Configs runs #2396–#2401 all completed successfully. Runs #2396, #2397, and #2398 started before the merge; #2398 started at 18:30 UTC, before the 18:58:35 UTC merge, even though it completed afterward. Run #2399, started at 19:30 UTC, is the first run that started after the merge and used the fix.
- Run-level results:

| Run | Workflow run ID | Started (UTC) | Head SHA | Light published | Signed Light summaries | Delayed reconnect appended | ML observations loaded |
|---|---:|---|---|---:|---:|---:|---:|
| #2396 | 51814854065 | Dec 25 16:30 | `a0c67dd719088c6728f7b1fdf6a8c4e027155ad4` | 115 | 6,000 | 10 | 19,627 |
| #2397 | 51822209282 | Dec 25 17:30 | `5ca3729cf5e07705033f562e0bb6b48d0d8e38ff` | 122 | 6,000 | 13 | 27,819 |
| #2398 | 51829536871 | Dec 25 18:30 | `f049ed2565f24d3f90512bd8d2e3893b56fc100f` | 120 | 6,000 | 20 | 36,007 |
| #2399 | 51836762095 | Dec 25 19:30 | `31ae0e987756c5057ae9053e584820b1237204d7` | 131 | 6,000 | 24 | 95,325 |
| #2400 | 51843825663 | Dec 25 20:30 | `255688c95b9718bdf1404647812f5e2caba3ade1` | 95 | 6,000 | 18 | 103,508 |
| #2401 | 51850840364 | Dec 25 21:30 | `32998db9e67f481e2b66c56a0cf4b901f89a64a7` | 76 | 6,000 | 22 | 111,746 |

- Every run passed the publication gate: 2,000 All configs, Clash/Mihomo validation, and Light counts of 115/122/120/131/95/76 against the minimum of 50. All six appended 6,000 signed Light stage summaries. None reported a Light stage capture failure or Observation V2 capture-failure warning.
- The Light ceiling of 200 is a maximum, not a fill target. The lower Light counts in #2400 and #2401 are not publication failures: both remained above the minimum and passed the normal quality gates.

#### Production verification of snapshot restore and cancelled-attempt exclusion

- The signed Observation V2 artifact from pre-fix run #2398 contained 36,007 unique observation IDs. It included 1,340 records from cancelled Update Configs run #2394 (`51807418512_1`) and contained no records from successful runs #2391 (`51786152657_1`), #2392 (`51792656972_1`), or #2393 (`51799988925_1`). This confirms the defect described in §14.50 was still present in #2398 because that run started before PR #393 merged.
- The first post-merge run, #2399, logged: `Restored merged key-matched signed corpus | snapshots: 18 | records: 87128 | excluded unsuccessful attempts: 1`. Its final signed artifact contained 95,325 unique records, including the missing successful history: 8,013 records from #2391, 8,085 from #2392, and 7,918 from #2393. It contained zero records from cancelled #2394.
- Runs #2400 and #2401 carried the now-merged corpus forward from one successful snapshot each. #2400 restored 95,325 records and finished with 103,508; #2401 restored 103,508 and finished with 111,746. Each artifact had unique observation IDs throughout and retained the same HMAC key ID (`73a757bfa969aae3`).
- Signed artifact stage totals grew consistently: #2399 had 8,000 records in each of LightPrecheck, StrictValidation, Stability1MiB, SustainedStream9MiB, and PublicationEligibility; #2400 had 9,000 in each; #2401 had 10,000 in each. Reconnect totals were 8,067, 9,085, and 10,107 respectively, including the applicable not-tested and direct outcome states.
- This is production confirmation that PR #393 restored successful history across snapshots and excluded the cancelled #2394 attempt. The later one-snapshot restore messages are expected: the latest successful artifact now carries the already-merged corpus forward.

#### Delayed cross-run Reconnect evidence

- The new run-specific delayed follow-ups produced:
  - #2399: 24 direct Reconnect records — 16 pass and 8 unknown.
  - #2400: 18 direct Reconnect records — 11 pass and 7 unknown.
  - #2401: 22 direct Reconnect records — 17 pass and 5 unknown.
- Across these three runs, 64 direct Reconnect records were appended: 44 pass and 20 unknown. The ML Stability classifier's accepted positive sample count increased from 39 to 47 to 59. These counts are not expected to match raw direct-pass totals one-for-one because the model also applies its evidence and intervening-observation eligibility rules.
- In #2401, the Stability evidence covered 56 distinct candidates, 43 sources, and 7 runs. The current split still had only 23 eligible training rows/candidates and zero calibration and test rows.

#### Light output and separate production SpeedRanking

- #2399 published 131 Light configs; all passed sing-box 10 MiB validation. Fresh-family coverage was 98/131 (74.8%), above the 70% floor. Production SpeedRanking MAE was 0.562 versus a 0.611 baseline (7.9% lower), with 1.45x top-20% lift.
- #2400 published 95 Light configs; all passed sing-box 10 MiB validation. Fresh-family coverage was 73/95 (76.8%). Production SpeedRanking MAE was 0.574 versus a 0.626 baseline (8.3% lower), with 1.43x top-20% lift.
- #2401 published 76 Light configs; all passed sing-box 10 MiB validation. Fresh-family coverage was 57/76 (75.0%). Production SpeedRanking MAE was 0.592 versus a 0.641 baseline (7.7% lower), with 1.43x top-20% lift.
- The SpeedRanking measurements above belong to the existing production ranking track. They do not demonstrate ML Intelligence V2 acceptance; production SpeedRanking remains separate and active.

#### Current ML readiness and phase gate

- All three ML shadow reports (#2399–#2401) verified that Observation V2 records loaded and remained in `shadow_only` mode. Phase 4 acceptance remained `not_accepted_requires_representative_live_evidence`.
- Connectivity classification was `shadow_ready`. Throughput, median-latency, and jitter regressors were all `shadow_ready` (3/3).
- Strict Usability classification remained `not_ready`: accepted sample counts were 31, 35, and 44, all positive, with zero negative labels. Sustained Transfer classification also remained `not_ready`: accepted sample counts were 1,101, 1,228, and 1,349, again all positive with zero negative labels. Both need representative negative outcomes and adequate independent train/calibration/test partitions.
- Stability classification remained `not_ready_waiting_for_cross_run_followups`. It had positive accepted samples but no negative samples, and the available evidence did not yet populate independent calibration and test partitions. The #2401 report excluded ambiguous intervening evidence and non-direct/unspecified evidence rather than treating those observations as labels.
- Runner-vantage coverage was still empty: zero opt-in records and zero distinct country, region, or network-type groups. No geographic or ISP coverage claim is supported.
- ML Intelligence V2 remains shadow-only. Phase 4 remains IN PROGRESS / NOT ACCEPTED; Phase 5 remains NOT STARTED and blocked on formal Phase 4 acceptance. The all-phases deployment freeze remains ACTIVE. No ML score or readiness state changes production publication or the existing SpeedRanking behavior.

#### Conclusion

- PR #393's production purpose is verified by #2399–#2401: successful historical snapshots are merged, cancelled attempts are excluded, and delayed cross-run Reconnect evidence is now being generated.
- No further Observation V2 restore or Light stage-capture defect was observed in these six runs. Continue normal production Update Configs runs to accumulate evidence, but do not use run count or total record count as an acceptance proxy. Phase 4 requires representative negative labels, independent candidate/source/run partitions, calibration/test evidence, sufficient Stability outcomes, runner-vantage coverage where claimed, and the remaining formal acceptance checks.
- No source code, workflow, threshold, model policy, or publication behavior was changed as part of this checkpoint; this section is a documentation-only record on `test`.



### 14.52 Five-workstream execution roadmap — 2026-12-26

#### Scope and relationship to the formal phase map

- This five-workstream roadmap is the execution and prioritization layer requested for the next stage of ProxyRift. It does not replace, renumber, merge, or weaken the formal Phase 0–8 plan in Section 4. The formal phase dependencies, individual acceptance gates, and all-phases deployment freeze remain authoritative.
- Workstreams may overlap when their dependencies permit. Workstream 4 is a permanent infrastructure invariant, not a one-time migration project. Workstream 5 is continuous maintenance across all other workstreams.
- All implementation and validation changes continue on the designated development branch under the existing branch rules. This roadmap/handoff remains test-only. Production Phase 4 evidence must continue to come from normal Update Configs runs on main; test-branch runs are not substitutes for production evidence.
- No item in this roadmap authorizes promotion, deployment, a production workflow change, a new external service, or weakening of a model/data acceptance gate. The production deployment freeze remains active until the formal phase requirements are independently satisfied.

#### Current verified production baseline — Update Configs #2413

- Run #2413 (51928482099) completed successfully on main at source SHA 690a00a808559f8b847de21f733833b765f11d7e on 2026-12-26. It published 2,000 All configs and 101 Light configs; all 101 Light outputs passed the published sing-box 10 MiB validation checks.
- Time to publication was 29m 56s, compared with 36m 02s in #2412: 6m 06s (16.9%) lower in this observed run-to-run comparison. Collection/transport took 11m 41s versus 12m 38s; Light validation took 16m 09s versus 21m 01s. These are observed timings, not proof that a particular code change caused the difference. Use comparable repeated runs before attributing or accepting an optimization.
- Production SpeedRanking remained active. The native Rust Ridge Regression model trained on 12,809 recent speed measurements, scored 6,096 of 6,096 candidates, and used a chronological split of 9,614 training rows and 746 holdout rows. Holdout MAE was 0.559 versus a 0.589 baseline (5.2% lower), with 1.28x top-20% holdout speed lift. This is evidence for the existing production SpeedRanking track only; it is not evidence that ML Intelligence V2 has been accepted.
- The ML Intelligence V2 report loaded 210,202 Observation V2 records, including 68,437 direct-probe records. It remained shadow_only, with overall acceptance not_accepted_requires_representative_live_evidence.
- Current task readiness: Connectivity was shadow_ready with 6,287 accepted samples (6,126 positive and 161 negative) and non-empty train/calibration/test partitions. Strict Usability was not_ready with 104 positive and zero negative samples. Sustained Transfer was not_ready with 3,141 positive and zero negative samples. Throughput, median-latency, and jitter regressors were shadow_ready (3/3), but still shadow-only. Stability had 235 accepted pairs but only 94 training rows and zero calibration/test rows. Runner-vantage coverage had zero opt-in records; the regional model remained deferred. No task-level shadow_ready label overrides the overall Phase 4 acceptance gate.

#### Workstream 1 — ML Intelligence V2 activation

**Priority:** Highest. **Status:** In progress; shadow-only; not accepted.

**Objective:** Complete the evidence, evaluation, and policy requirements for ML Intelligence V2 without allowing an unaccepted model to influence production behavior.

**Tasks:**
1. Continue collecting signed, verified Observation V2 records from normal production runs. Preserve source, target, endpoint, candidate, workflow-run, and timestamp provenance needed for independent evaluation.
2. Resolve the negative-label gaps for Strict Usability and Sustained Transfer using real direct-probe outcomes against healthy targets. Do not manufacture negatives from timeouts, missing stages, skipped work, target outages, measurement errors, Unknown, or NotTested.
3. Continue delayed cross-run Stability follow-ups using the established same-candidate/same-source reconnect definition and time window. Accumulate independent calibration and test evidence; do not treat elapsed time alone or a not-tested follow-up as a Stability label.
4. Keep candidate, source, target, endpoint, and workflow-run groups disjoint across training, calibration, and test partitions. Audit leakage and label maturity before changing features or model logic.
5. Evaluate every classifier and regressor against appropriate simple and production baselines. Record calibration, holdout metrics, subgroup quality, coverage, uncertainty, sample counts, and failure reasons.
6. Keep regional predictions deferred unless privacy-reviewed, source-provenanced GitHub-hosted runner-vantage evidence has adequate independent coverage. Never infer consumer country, ISP, ASN, or fixed/mobile network from a GitHub runner's location.
7. Keep every V2 task in shadow mode and outside ranking, eligibility, validation, quotas, selection, and publication until the complete formal Phase 4 acceptance review passes. After acceptance, use a separately reviewed, reversible, task-by-task rollout with monitoring and rollback.

**Acceptance gate:** Representative positive and negative direct-probe evidence; valid independent train/calibration/test partitions; mature delayed Stability outcomes; calibrated performance and measurable lift over matched baselines; acceptable subgroup and regression behavior; provenance and privacy review; and explicit formal Phase 4 policy acceptance. A large record count or a shadow_ready component alone is insufficient.

#### Workstream 2 — Production ML improvement

**Priority:** High. **Status:** Active production baseline; continuous improvement required.

**Objective:** Improve the existing native Rust SpeedRanking model while keeping it distinct from ML Intelligence V2.

**Tasks:**
1. Preserve the native Rust Ridge Regression implementation and its neutral fallback. Do not reintroduce the retired native LightGBM runtime or add an ML framework without measured need.
2. Maintain chronological, unseen-candidate holdout evaluation and compare model MAE and top-20% speed lift with the current temporal/median baseline.
3. Monitor training-data freshness, candidate and timestamp diversity, feature-schema compatibility, score coverage, missing or invalid measurements, and model drift.
4. Track performance across repeated production runs; distinguish normal variance from a sustained regression.
5. Change features, training policy, acceptance thresholds, or scoring only when controlled evidence demonstrates an improvement without compromising candidate coverage or output quality.
6. Preserve model reports and reproducible evaluation artifacts through GitHub Actions artifacts and the repository's existing reporting path.

**Acceptance gate:** Reproducible improvement over the existing baseline across comparable holdouts and repeated runs; complete score coverage or an explicit safe fallback; no leakage; no regression in subscription quality, diversity, or publication safety; and a documented rollback path. Do not use SpeedRanking results as a substitute for ML Intelligence V2 acceptance.

#### Workstream 3 — Performance optimization

**Priority:** High. **Status:** Optimization backlog; the latest observed run is the baseline snapshot.

**Objective:** Reduce end-to-end runner time and resource use without reducing validation strength, data quality, source/protocol diversity, or published-output safety.

**Tasks:**
1. Use the #2413 timing snapshot as a historical anchor, then refresh baselines across multiple comparable successful runs before attributing improvements.
2. Prioritize collection/transport and Light validation, which together account for most of the measured runtime. Profile actual stage costs before changing implementation.
3. Benchmark Tokio concurrency, worker scheduling, connection reuse, duplicate-probe avoidance, bounded retries, timeout behavior, and network-target health handling.
4. Optimize Light candidate processing and validation only when the same quality, freshness, endpoint, family-diversity, and consumer-contract gates continue to pass.
5. Review Rust build caching and GitHub-hosted runner setup, but do not spend effort optimizing compilation where measurements show it is not a material bottleneck.
6. Record before/after runtime, throughput, memory, API use, tested-candidate coverage, validation outcomes, and published quality. Prefer repeated comparable measurements and revert changes that trade away correctness for speed.

**Acceptance gate:** Measurable and repeatable reduction in runner time or resource use, with unchanged or improved validation accuracy, minimum publication viability, diversity, data integrity, and consumer compatibility. A faster run that skips work, weakens a gate, or reduces evidence quality is not an accepted optimization.

#### Workstream 4 — GitHub-only infrastructure and execution

**Priority:** High and permanent. **Status:** Core execution model already in place; preserve and verify continuously.

**Binding scheduler and execution contract:**
- cron-job.org remains the permanent external scheduler/dispatcher for the existing production Update Configs cadence. It must continue to call GitHub Actions through workflow_dispatch. Do not migrate this cadence to GitHub Actions schedule, replace cron-job.org with another scheduler, or run ProxyRift computation in cron-job.org.
- cron-job.org performs dispatch only. It does not build, collect, validate, train, infer, process, rank, persist, or publish ProxyRift data.
- All application execution, Rust builds, proxy collection, network validation, ML training and inference, data processing, CI, and tests run exclusively on GitHub-hosted Actions runners.
- Durable state and evidence use GitHub-native repository state, Actions artifacts, caches, and GitHub APIs. Runner-local temporary files may be used only as ephemeral job scratch space and must be persisted through the approved GitHub-native path when required across runs.
- No local-machine execution, self-hosted runner, VPS, external compute/GPU, remote probe operator, external database/object storage, or separately hosted intake service is permitted. Public source and validation-target network access required by the product remains allowed and is not external compute.
- Do not change unrelated scheduled maintenance workflows as a side effect of preserving the production Update Configs scheduler.

**Tasks:**
1. Keep the existing Update Configs workflow_dispatch contract compatible with cron-job.org and verify the intended production branch/ref, permissions, concurrency, and run status.
2. Keep every execution job on GitHub-hosted runners; reject accidental self-hosted labels or remote execution dependencies.
3. Preserve learning continuity across ephemeral runners with signed Observation V2 artifacts, successful-run filtering, branch isolation, retention, deduplication, and safe restore.
4. Keep cache keys source/toolchain aware, cleanup bounded, artifact retention explicit, and API usage within measured limits.
5. Keep scheduler dispatch, workflow execution, repository publication, and artifact persistence as separate responsibilities with clear least-privilege permissions.

**Acceptance gate:** A normal cron-job.org dispatch starts the intended workflow through workflow_dispatch; all ProxyRift work runs on GitHub-hosted runners; state survives only through validated GitHub-native persistence; no forbidden compute/storage dependency is present; and failure/retry behavior does not corrupt published outputs or learning history.

#### Workstream 5 — CI, security, and continuous maintenance

**Priority:** Medium–high; continuous across all workstreams. **Status:** Existing CI, CodeQL, Dependabot, and commit-signing foundations are present; ongoing audit required.

**Tasks:**
1. Keep the pinned Rust, Python, and Ruby toolchains on the latest compatible stable releases. Current test-branch pins at this checkpoint are Rust 1.101.0, Python 3.15.3, and Ruby 4.0.10; do not move to preview or nightly releases merely to chase version numbers.
2. Audit direct and transitive Cargo dependencies and lockfile updates through Cargo/Dependabot. Preserve supported targets and avoid hand-editing generated lockfiles.
3. Audit every GitHub Action against its official upstream release; keep immutable full-SHA pins, verify the SHA/release mapping, and update action references deliberately.
4. Keep the existing CI validation path covering Rust formatting, tests and Clippy, Python and Ruby syntax/tests, shell validation, workflow/action YAML, and consumer export checks. Add missing product regression coverage to the existing CI lifecycle rather than creating one-off workflows.
5. Maintain CodeQL, Dependabot, commit signing, least-privilege permissions, secret handling, concurrency, timeout, and artifact-provenance boundaries. Signing and CodeQL remain distinct from the required code-CI completion gate.
6. Diagnose failures at the exact job, step, commit, and run. Fix root causes; do not suppress warnings, weaken tests, skip required work, or rely on a previous commit's green checks.
7. Keep the workflow set small and coherent. Prefer existing workflows, composite actions, and focused scripts; add no workflow solely for reporting, orchestration, or a single isolated check.

**Acceptance gate:** Current compatible stable toolchains and dependencies; verified immutable action pins; green exact-commit code CI for every implementation change; regression coverage for affected behavior; no unresolved security or secret-exposure issue; and no missing or silently skipped required validation.

#### Cross-workstream sequencing and control gates

1. Workstream 4 is a binding invariant before and throughout all other work. The cron-job.org dispatch contract remains permanent for production Update Configs; execution remains GitHub-hosted only.
2. Workstream 5 runs continuously and is not deferred until the end.
3. Workstream 1 remains the highest product priority. Continue Phase 4 evidence collection and resolve the documented negative-label, Stability, calibration/test, and regional-coverage gaps without lowering acceptance standards.
4. Workstreams 2 and 3 may proceed in parallel when they do not alter or contaminate ML Intelligence V2 evidence. Preserve separate metrics and baselines.
5. No activation of ML Intelligence V2 in production, no adaptive policy depending on unaccepted V2 output, and no promotion of test-branch implementation is permitted before the applicable formal phase gates and deployment-freeze requirements pass.
6. Preserve the existing subscription names, paths, formats, limits, consumer contracts, hard-validation eligibility gates, privacy requirements, and last-known-good publication behavior throughout all workstreams.

#### Execution status at this checkpoint

| Workstream | Status | Immediate focus |
|---|---|---|
| 1. ML Intelligence V2 activation | IN PROGRESS / SHADOW ONLY / NOT ACCEPTED | Obtain representative negative labels; fill independent Stability calibration/test partitions; retain formal Phase 4 gates |
| 2. Production ML improvement | ACTIVE | Preserve native Rust SpeedRanking; monitor repeatable holdout lift, drift, coverage, and fallback |
| 3. Performance optimization | IN PROGRESS | Profile collection and Light validation; benchmark repeated runs without weakening quality |
| 4. GitHub-only infrastructure | PERMANENT CONSTRAINT / CORE IN PLACE | Keep cron-job.org dispatch; keep all computation and durable state on GitHub-native infrastructure |
| 5. CI, security, maintenance | CONTINUOUS | Maintain stable toolchains, immutable action pins, exact-SHA CI, dependency and security audits |

This five-workstream roadmap is a planning update only. It does not mark any formal phase complete, accept ML Intelligence V2, authorize a production rollout, lift the all-phases deployment freeze, or change the protected-main promotion process.


### 14.53 Phase 4 ML evidence acceleration checkpoint — PR #394 (2026-12-26)

#### Branch comparison and review state

- Continued implementation on the existing dedicated branch `phase4-ml-evidence-acceleration`; no implementation files were changed on `main` or `test`.
- Pull request [#394 — feat: harden ML failure evidence and CI toolchain pins](https://github.com/rekt0ro/ProxyRift/pull/394) targets `main` and remains OPEN, unmerged, and undeployed for review.
- Latest PR head: `12d7cd853314321b94ef269589ade7327abbb2f1`. Its GPG signature is verified (`verification.verified=true`, reason `valid`).
- At this checkpoint, the branch is 11 commits ahead and 1 commit behind `main`, with merge base `690a00a808559f8b847de21f733833b765f11d7e`. The one commit behind is the independently generated production-state update on `main`; it was not merged into the feature branch as part of this work.
- The PR contains 16 changed files (+1,165 / -248). The changes are limited to validation/evidence code, core-pin automation and tests, workflow/composite-action references, and the Ruby toolchain pin. The handoff remains test-only.

#### Evidence classification and ML-data safety

- Xray and sing-box validation now retain per-candidate probe attempts, candidate failures, successful probes, and target-side errors. Evidence from different validation paths is aggregated without changing sing-box-only publication eligibility.
- A negative Observation V2 outcome is permitted only when direct probes were actually attempted, no probe succeeded, candidate failures were observed, and no target-side errors contaminate the evidence.
- HTTP target responses, rate limits, cooling-down endpoints, and target/core errors are treated conservatively as target-side or ambiguous evidence rather than candidate negatives. In particular, non-success HTTP responses cannot manufacture a negative candidate label.
- Regression tests cover candidate-versus-target failure classification, evidence merging, incomplete/unknown outcomes, and the observation decision boundaries.
- This is an evidence-quality and false-negative prevention improvement. It does not activate ML Intelligence V2, promote shadow predictions into ranking or publication, or relax formal Phase 4 acceptance.

#### CI, security, and toolchain work

- All 52 external GitHub Action references found in the audited workflow and composite-action set are pinned to immutable 40-character commit SHAs, with stable release-version comments retained for review and automated maintenance. Local composite-action references remain local.
- The core-pin updater now resolves stable release tags to immutable commit SHAs, including lightweight and annotated/nested annotated tags; validates the version comment paired with a SHA; detects SHA-only pin changes; and reports both version and commit changes in its update summary.
- The corresponding Python and Ruby policy tests were updated for SHA pins, and the updater tests cover immutable pin parsing/updating and annotated-tag resolution.
- Ruby moved from 4.0.10 to stable 4.1.0, with `ruby/setup-ruby` updated to v1.351.0. Rust 1.101.0 and Python 3.15.3 remain pinned.
- Exact-head CI run #3219 (`51937311174`) completed successfully. The Python suite and publishing/export integration checks passed; Rust formatting passed; Rust tests passed (106 passed, 0 failed); Clippy passed; and whitespace validation passed.
- Exact-head CodeQL run #400 (`51937311098`) completed successfully across Rust, Python, Ruby, and GitHub Actions analysis.
- Commit-signing run #1065 (`51937308370`) completed successfully. The final PR head is GPG-verified. GitHub reports the PR as mergeable with a clean merge state.
- The PR description records these exact-head validation results. No merge was performed; retain the PR open until the normal review and promotion decision.

#### Relationship to the five workstreams and next ML tranche

- **Workstream 1 — ML Intelligence V2 activation:** improved evidence capture/classification and regression coverage are in place, but overall Phase 4 remains IN PROGRESS / NOT ACCEPTED and ML Intelligence V2 remains `shadow_only`. Representative negative labels, independent candidate/source/target/endpoint/run partitions, mature delayed Stability evidence, calibration/test coverage, and the remaining formal acceptance checks are still required.
- **Workstream 2 — Production ML improvement:** the existing native Rust SpeedRanking remains a separate active production track. This PR does not conflate SpeedRanking quality with ML Intelligence V2 acceptance.
- **Workstream 3 — Performance optimization:** continue measured, repeatable profiling; do not trade validation quality, evidence provenance, candidate diversity, or publication safety for runtime.
- **Workstream 4 — GitHub-only infrastructure:** unchanged and binding. cron-job.org remains the permanent external scheduler/dispatcher for production Update Configs and continues to invoke GitHub Actions by `workflow_dispatch`. Do not migrate that cadence to GitHub Actions `schedule`. All ProxyRift execution, builds, validation, ML work, data processing, and CI remain exclusively on GitHub-hosted Actions runners; durable state remains GitHub-native.
- **Workstream 5 — CI/security/maintenance:** this PR completes the current immutable-action-pin and Ruby stable-toolchain tranche, with exact-head CI and CodeQL green. Continue auditing dependencies, action pins, permissions, signing, and required checks.
- For the next ML activation tranche, create a **fresh dedicated feature branch**, separate from both `main` and `test`, and submit a separate PR. Do not mix that tranche into the current PR or use `test` for implementation. Keep the existing formal Phase 0–8 dependencies and deployment freeze intact.
- At the end of each implementation tranche, update this handoff only on `test`. Do not copy roadmap/handoff changes to `main` or feature branches.

#### Checkpoint conclusion

PR #394 has green exact-head CI and CodeQL, a verified GPG-signed head, and a clean mergeable state. It remains open and unmerged pending review. Phase 4 is still not accepted; ML Intelligence V2 is not fully active. The next work should proceed through a separate feature branch and PR, with this handoff updated on `test` after that tranche.

### 14.54 Phase 4 ML evidence acceleration — exact-head CI checkpoint (2026-12-26)

#### Branch and PR state

- Continued implementation on the dedicated feature branch `phase4-ml-evidence-acceleration`; the branch was synchronized with the current `main` through a two-parent merge commit without changing `main`.
- Pull request [#394 — feat: harden ML failure evidence and CI toolchain pins](https://github.com/rekt0ro/ProxyRift/pull/394) targets `main` and remains **OPEN, UNMERGED, and not deployed**.
- Exact validated PR head: `b23dbc1feebb001b4265bd43217366f0c608d4cc`. GitHub reports the commit signature as verified (`verification.verified=true`, reason `valid`).
- At this checkpoint, the feature branch is **14 commits ahead and 0 behind** `main`, with **15 changed files**. The PR is mergeable. The PR description was updated with the latest code-CI evidence and the remaining ML acceptance gates.
- This handoff update is documentation-only on `test`. No implementation files or production subscription state were modified on `test` or `main`; the Phase 4 implementation remains isolated on its feature branch. The PR was not merged.

#### ML evidence changes and false-negative protection

- `CandidateProbeEvidence` now distinguishes measured candidate failures, explicit target-side errors, and a separate `ambiguous_errors` counter, alongside attempts and successes. Merging evidence preserves all three categories, and `is_definite_failure` rejects any evidence contaminated by target or ambiguous errors.
- Xray's generic request/transport failures are classified as ambiguous rather than candidate failures. Sing-box keeps identifiable target HTTP/response failures in `target_errors`; unattributed transport failures and core exits increment `ambiguous_errors`. A successful probe that exceeds the defined latency bound remains a measured candidate failure, not an unattributed network error.
- An Observation V2 negative outcome still requires direct probe attempts, no successful probe, definite measured candidate failures, and the independent healthy-target requirements. Ambiguous or target-contaminated outcomes cannot manufacture negative labels. Existing sing-box-only publication eligibility and last-known-good output protections remain unchanged.
- Regression tests exercise the candidate/target/ambiguous distinction, evidence merging, and the negative-label predicate. This is an evidence-quality improvement; it is not acceptance of Phase 4 and does not activate V2.

#### Exact-head validation and security

- CI run #3227 (`51940640933`) completed **successfully on the exact signed head** `b23dbc1feebb001b4265bd43217366f0c608d4cc`.
- The CI run passed the Python suite, Ruby syntax/policy tests, shell and workflow/composite-action validation, Observation V2 runtime wiring checks, core-pin and Dependabot policy tests, Light validation/publishing tests, sing-box and Mihomo export checks, Rust formatting, **106 Rust tests (0 failed)**, Clippy, and whitespace validation.
- Commit-signing run #1075 (`51940635501`) completed successfully. The final feature-branch head is GPG-verified.
- CodeQL run #408 (`51940640919`) completed **successfully on the exact head** across Rust, Python, Ruby, and GitHub Actions. CodeQL remains separately tracked from the required code-CI gate.
- The audited workflow/composite-action set retains 52 external GitHub Action references pinned to immutable full 40-character SHAs, with upstream release-to-SHA mappings verified. Core-pin updater coverage includes lightweight and annotated/nested annotated tag resolution.
- Toolchain pins on the feature branch are Rust 1.101.0, Python 3.15.3, and Ruby 4.1.0, all stable releases. Do not use preview/nightly builds as substitutes for stable pins.

#### Five-workstream status and remaining roadmap

| Workstream | Current state after this tranche | Next evidence or action |
|---|---|---|
| 1. ML Intelligence V2 activation | **IN PROGRESS / SHADOW ONLY / NOT ACCEPTED**. Candidate/target/ambiguous evidence separation and regression coverage improved. | Collect representative negative labels; preserve independent candidate/source/target/endpoint/run partitions; obtain mature delayed Stability evidence and non-empty calibration/test partitions; complete all formal Phase 4 acceptance checks. |
| 2. Production ML improvement | **ACTIVE, separate from V2**. Native Rust SpeedRanking remains the production ranking model. | Continue tracking repeatable holdout MAE/lift, coverage, drift, fallback, and model quality independently. Do not equate SpeedRanking acceptance with V2 acceptance. |
| 3. Performance optimization | **IN PROGRESS; no speculative optimization accepted in this tranche**. The #2413 runtime snapshot is historical evidence, not proof of a causal code improvement. | Profile collection/transport and Light validation across multiple comparable successful runs. Benchmark before/after time, resource use, candidate coverage, validation outcomes, and output quality without weakening gates. |
| 4. GitHub-only infrastructure | **PERMANENT CONSTRAINT; unchanged**. | cron-job.org remains the permanent external scheduler/dispatcher for production Update Configs and invokes GitHub Actions only via `workflow_dispatch`; do not migrate that cadence to GitHub Actions `schedule`. All ProxyRift execution, builds, validation, ML, processing, and CI stay on GitHub-hosted runners; durable state remains GitHub-native. |
| 5. CI, security, and maintenance | **CONTINUOUS; exact-head code CI and CodeQL green**. Immutable action pins and stable toolchains audited; commit signature verified. | Keep exact-SHA CI and CodeQL mandatory, and continue dependency, action-pin, permissions, secrets, and artifact-provenance audits. |

#### Production boundary and next tranche

- Production evidence remains the separate #2413 checkpoint: native Rust SpeedRanking is active; ML Intelligence V2 remains `shadow_only` and `not_accepted_requires_representative_live_evidence`. The #2413 runtime comparison against #2412 is an observed run-to-run difference only and must not be presented as a proven optimization without repeated comparable measurements.
- No V2 model promotion, adaptive production policy, publication influence, deployment, or lifting of the all-phases freeze is authorized by this PR or this handoff update. Formal Phase 0–8 gates remain authoritative.
- The next ML Intelligence V2 completion/activation tranche must use a **fresh dedicated feature branch distinct from both `main` and `test`**, with its own PR and exact-head CI validation. Keep it separate from PR #394 unless the normal review/promotion process explicitly changes the base.
- The canonical roadmap/handoff remains maintained **only on `test`**. Do not copy this document update to `main` or any implementation feature branch.

### 14.55 Phase 4 ML evidence acceleration — PR #394 merged (2026-12-26)

#### Merge confirmation

- Pull request [#394 — feat: harden ML failure evidence and CI toolchain pins](https://github.com/rekt0ro/ProxyRift/pull/394) was merged on 2026-12-26 at 11:31:45 UTC.
- Merge commit: `6e454184fd2c318e4042fe0552e348c7a0908790`. GitHub reports the merge commit signature as verified (`verification.verified=true`, reason `valid`); `main` points to this merge commit at this checkpoint.
- Final PR head: `b23dbc1feebb001b4265bd43217366f0c608d4cc`. The implementation branch `phase4-ml-evidence-acceleration` has been deleted after merge.
- PR #394 merged 15 files (+1,215 / -254). The implementation includes Xray/sing-box candidate evidence, target-error and ambiguous-error separation; conservative negative Observation V2 labeling; regression tests; immutable SHA pins for external GitHub Actions; annotated/lightweight tag resolution in core-pin automation; and Ruby 4.1.0.
- The previous §14.54 is retained as a historical pre-merge checkpoint. This section supersedes its OPEN / UNMERGED state.

#### Exact-head validation

- CI run #3227 (`51940640933`) completed successfully on the final PR head. Its `validate` job passed all configured checks, including Python and Ruby checks, workflow/action validation, Observation V2 runtime wiring, core-pin and Dependabot policy tests, Light validation/publishing tests, sing-box and Mihomo export validation, Rust formatting, 106 Rust tests (0 failed), Clippy, and whitespace validation.
- CodeQL run #408 (`51940640919`) completed successfully on the same head across Rust, Python, Ruby, and GitHub Actions.
- Commit-signing run #1075 (`51940635501`) completed successfully. GitHub reports the final PR head as GPG-verified.
- GitHub's PR state is CLOSED / MERGED. The `main` branch is at the verified merge commit; no unmerged PR work remains from this tranche.

#### Five-workstream status after merge

| Workstream | State after PR #394 | Next action |
|---|---|---|
| 1. ML Intelligence V2 activation | **IN PROGRESS / SHADOW ONLY / NOT ACCEPTED**. Evidence classification is safer, but the formal Phase 4 gate is not satisfied. | Gather representative negative labels; maintain independent candidate/source/target/endpoint/run partitions; collect mature delayed Stability outcomes and calibration/test coverage; complete formal Phase 4 acceptance. |
| 2. Production ML improvement | **ACTIVE, separate from V2**. Native Rust SpeedRanking remains the production ranking model. | Continue independent holdout MAE/lift, coverage, drift, fallback, and quality evaluation. |
| 3. Performance optimization | **IN PROGRESS**. PR #394 did not claim or establish a runtime optimization. | Profile repeated comparable production runs and optimize only without weakening validation, diversity, data quality, or publication safety. |
| 4. GitHub-only infrastructure | **PERMANENT CONSTRAINT; unchanged**. | cron-job.org remains the permanent production Update Configs scheduler/dispatcher and calls GitHub Actions via `workflow_dispatch` only. Do not migrate that cadence to GitHub Actions `schedule`. All ProxyRift execution, builds, validation, ML, processing, and CI stay on GitHub-hosted runners; durable state remains GitHub-native. |
| 5. CI, security, and maintenance | **CONTINUOUS**. Exact-head code CI, CodeQL, immutable action-pin review, and GPG signing passed for this tranche. | Continue exact-SHA validation and dependency, action-pin, permissions, secrets, and artifact-provenance audits. |

#### Next ML completion tranche

- The next ML Intelligence V2 completion/activation tranche must use a **new dedicated feature branch distinct from both `main` and `test`**, with its own PR. Do not implement that work directly on `main`, `test`, or the deleted PR #394 branch.
- Continue to keep ML Intelligence V2 in `shadow_only` until representative evidence, independent partitions, calibration/test quality, delayed Stability maturity, and all other formal Phase 4 acceptance requirements pass.
- Phase 5 remains blocked on formal Phase 4 acceptance. The all-phases deployment freeze remains ACTIVE. PR #394 does not authorize V2 production ranking, eligibility, validation, selection, quota, or publication influence.
- The canonical roadmap/handoff remains maintained **only on `test`** after each implementation tranche. No implementation or production subscription files are changed by this documentation update.


### 14.56 Phase 4 ML shadow evidence sampling expansion — PR #396 (2026-12-26)

#### Branch and review state

- Opened a fresh implementation branch, `ml-v2-shadow-evidence-budget`, from the verified `main` base `6e454184fd2c318e4042fe0552e348c7a0908790`. It is distinct from both `main` and `test`.
- Pull request [#396 — feat: expand ML V2 shadow evidence sampling](https://github.com/rekt0ro/ProxyRift/pull/396) targets `main`. It remains **OPEN, UNMERGED, and not deployed**; no merge was performed as part of this tranche.
- Final PR and feature-branch head: `0e4eadf6cfc68addbe182443f71f12e87ad056e5`. GitHub reports its GPG signature as verified (`verification.verified=true`, reason `valid`).
- The PR contains two commits and one changed implementation file (`src/bin/polish_light.rs`), with 58 additions and 6 deletions after formatting. No production subscription files, classifier implementation, workflow scheduler, or handoff files are changed by the feature branch.

#### Bounded shadow-observation sampling changes

- Doubled the bounded direct StrictValidation observation sample budget from **32 to 64 candidates per Update Configs run**.
- Doubled the delayed Stability reconnect follow-up sample budget from **24 to 48 candidates per run**.
- Added explicit sample-yield logs. StrictValidation now reports eligible, selected, and configured-budget counts. The delayed Stability path reports the eligible count before sampling, the selected count, and the configured budget.
- Added regression coverage asserting the two configured budgets, exact sample caps, unique selected candidates, and deterministic selection for fixed seeds.
- The sampling function's existing diversity behavior remains in force. The change does not weaken source/candidate/target/run provenance or holdout grouping.

#### Exact-head validation and security

- CI run #3232 (`51943903651`) completed successfully on the exact final signed head `0e4eadf6cfc68addbe182443f71f12e87ad056e5`.
- Rust formatting, all configured Rust test targets, Clippy, and whitespace validation passed. The main Rust test target reported **107 passed, 0 failed**; the other Rust test targets in the same CI job also completed successfully.
- The CI job also passed the configured Python/Ruby checks, shell and workflow/action validation, Observation V2 runtime wiring, core-pin and Dependabot policy tests, Light validation/state-publishing checks, and sing-box/Mihomo export validation.
- Commit-signing run #1085 (`51943898426`) completed successfully. GitHub reports the final branch head as GPG-verified.
- CodeQL run #413 (`51943903659`) was launched against the same exact head. Python, Ruby, and GitHub Actions analyses completed successfully; Rust analysis was still **IN PROGRESS** at this handoff checkpoint. Do not treat CodeQL as complete until that Rust job finishes. CI #3232 itself is green.

#### Safety boundary and interpretation

- This tranche increases the opportunity to observe candidate-level outcomes; it does **not** guarantee that additional negative labels will be produced. The negative-label predicate, healthy-target requirements, DirectProbe provenance rules, unknown/target-unavailable exclusions, chronological candidate-group split, cross-run leakage exclusions, label-maturity rules, calibration/test minimums, and model acceptance thresholds are unchanged.
- No classifier, feature, calibration, holdout, Stability label definition, model weights, or Phase 4 acceptance logic was modified.
- ML Intelligence V2 remains **SHADOW ONLY / NOT ACCEPTED**. It has no production ranking, eligibility, selection, validation, quota, or publication influence. Production SpeedRanking remains its separate active track.
- Since PR #396 is unmerged, these larger sample budgets have not yet changed production Update Configs behavior or the existing observation archive. Do not claim production evidence yield or Phase 4 acceptance from this code-only validation.
- After normal PR review and an explicitly authorized merge, inspect the first comparable production Update Configs runs for the new StrictValidation and delayed Stability eligible/selected/budget logs. Then evaluate the resulting Observation V2 reports for representative candidate-specific negative labels and independently held-out Stability train/calibration/test rows. Missing or immature follow-ups must remain unlabelled; do not infer negatives from skipped runs or unavailable targets.

#### Five-workstream status and next action

| Workstream | State after PR #396 | Next action |
|---|---|---|
| 1. ML Intelligence V2 activation | **IN PROGRESS / SHADOW ONLY / NOT ACCEPTED**. Bounded evidence sampling increased; formal Phase 4 gates remain unsatisfied. | Review PR #396; after an authorized merge, measure evidence yield over repeated comparable production runs and complete independent partitions, mature Stability coverage, calibration/test quality, and all formal Phase 4 checks. |
| 2. Production ML improvement | **ACTIVE, separate from V2**. Native Rust SpeedRanking remains production ranking. | Continue independent holdout lift/MAE, coverage, drift, fallback, and quality evaluation. |
| 3. Performance optimization | **IN PROGRESS; no runtime optimization claim in this tranche**. | Profile repeated comparable runs without weakening validation, diversity, data quality, or publication safety. |
| 4. GitHub-only infrastructure | **PERMANENT CONSTRAINT; unchanged**. | cron-job.org remains the permanent production Update Configs scheduler/dispatcher and triggers GitHub Actions via `workflow_dispatch` only. Do not move that production cadence to GitHub Actions `schedule`. All ProxyRift execution, builds, validation, ML, processing, and CI remain on GitHub-hosted runners; durable state remains GitHub-native. |
| 5. CI, security, and maintenance | **CONTINUOUS**. Exact-head code CI and GPG signing passed; CodeQL Rust analysis pending at this checkpoint. | Keep exact-SHA CI mandatory, close CodeQL #413 only after Rust analysis succeeds, and continue dependency, action-pin, permissions, secrets, and artifact-provenance audits. |

#### Promotion boundary and handoff ownership

- PR #396 is a bounded shadow-evidence capture change, not a Phase 4 acceptance or production activation change. Phase 5 remains blocked on formal Phase 4 acceptance, and the all-phases deployment freeze remains **ACTIVE**.
- Do not merge PR #396 or promote ML V2 based solely on green CI. Preserve the normal review and explicit promotion decision.
- The canonical roadmap/handoff remains maintained **only on `test`**. This section is a documentation-only checkpoint; no implementation or production subscription file is changed on `test`, `main`, or any other branch by this handoff update.


### 14.57 Phase 4 ML shadow evidence sampling — PR #396 merged (2026-12-26)

#### Merge confirmation

- Pull request [#396 — feat: expand ML V2 shadow evidence sampling](https://github.com/rekt0ro/ProxyRift/pull/396) was merged on 2026-12-26 at **12:10:39 UTC**.
- Verified merge commit: `13404c8a2414c318744183b1ecfdc5e8c3a21945`. GitHub reports `verification.verified=true`, reason `valid`; the `main` branch points to this exact commit at this checkpoint.
- Final PR head: `0e4eadf6cfc68addbe182443f71f12e87ad056e5`, GPG-verified. The feature branch `ml-v2-shadow-evidence-budget` was deleted after merge.
- PR #396 merged two commits and one changed file (`src/bin/polish_light.rs`), with 58 additions and 6 deletions. The prior §14.56 remains as the pre-merge checkpoint; this section supersedes its OPEN / UNMERGED state and pending-CodeQL note.

#### Merged implementation

- StrictValidation's bounded direct-observation sample budget increased from 32 to **64 candidates per Update Configs run**.
- Delayed Stability reconnect follow-up sampling increased from 24 to **48 candidates per run**.
- StrictValidation and delayed Stability now log eligible, selected, and configured-budget counts. Regression tests cover the budgets, sample caps, uniqueness, and deterministic fixed-seed selection.
- The change does not alter negative-label eligibility, target-health requirements, DirectProbe provenance, unknown/target-unavailable exclusions, candidate/source/target/endpoint/run partitioning, label maturity, calibration/test minimums, or model acceptance criteria.

#### Exact-head validation and security

- CI run #3232 (`51943903651`) completed successfully on the exact final PR head. Rust formatting, all configured Rust test targets, Clippy, whitespace validation, Python/Ruby checks, shell and workflow/action validation, Observation V2 runtime wiring, policy checks, Light validation/state-publishing checks, and sing-box/Mihomo export checks passed. The main Rust test target reported **107 passed, 0 failed**.
- CodeQL run #413 (`51943903659`) completed successfully on the same head across **Rust, Python, Ruby, and GitHub Actions**.
- Commit-signing run #1085 (`51943898426`) completed successfully; GitHub reports the final PR head as GPG-verified.
- Merge commit `13404c8a2414c318744183b1ecfdc5e8c3a21945` is also GPG-verified. The main branch points to that commit at this checkpoint.

#### Production observation and acceptance boundary

- The larger sample budgets are now present on `main`, but a code merge alone does not demonstrate that the production observation archive has accumulated enough representative evidence. Inspect the next comparable production Update Configs runs for the new eligible/selected/budget logs and then evaluate the resulting Observation V2 reports.
- Measure whether the expanded collection produces representative candidate-specific negative labels and independently held-out Stability train/calibration/test rows. Missing or immature follow-ups must remain unlabelled; skipped runs, unavailable targets, and ambiguous evidence must not be converted into negative labels.
- ML Intelligence V2 remains **SHADOW ONLY / NOT ACCEPTED**. It has no production ranking, eligibility, selection, validation, quota, or publication influence. Production SpeedRanking remains its separate active track.
- Phase 5 remains blocked on formal Phase 4 acceptance. The all-phases deployment freeze remains **ACTIVE**. PR #396 does not authorize model promotion or a production rollout.

#### Five-workstream status after merge

| Workstream | State after PR #396 | Next action |
|---|---|---|
| 1. ML Intelligence V2 activation | **IN PROGRESS / SHADOW ONLY / NOT ACCEPTED**. Evidence sampling capacity increased; formal Phase 4 gates remain unsatisfied. | Inspect repeated comparable post-merge runs; evaluate negative-label yield, independent partitions, mature Stability coverage, calibration/test quality, and all formal Phase 4 checks. |
| 2. Production ML improvement | **ACTIVE, separate from V2**. Native Rust SpeedRanking remains the production ranking model. | Continue independent holdout lift/MAE, coverage, drift, fallback, and quality evaluation. |
| 3. Performance optimization | **IN PROGRESS; no runtime optimization claim in this tranche**. | Profile repeated comparable runs without weakening validation, diversity, data quality, or publication safety. |
| 4. GitHub-only infrastructure | **PERMANENT CONSTRAINT; unchanged**. | cron-job.org remains the permanent production Update Configs scheduler/dispatcher and triggers GitHub Actions via `workflow_dispatch` only. Do not migrate that cadence to GitHub Actions `schedule`. All ProxyRift execution, builds, validation, ML, processing, and CI remain on GitHub-hosted runners; durable state remains GitHub-native. |
| 5. CI, security, and maintenance | **CONTINUOUS**. Exact-head CI, CodeQL, feature-head signing, and merge-commit signature all verified for this tranche. | Continue exact-SHA validation and dependency, action-pin, permissions, secrets, and artifact-provenance audits. |

#### Handoff ownership

- The canonical roadmap/handoff remains maintained **only on `test`**. This section is a documentation-only record of the completed merge; implementation remains on `main`.
- Phase 4 is not accepted by this merge. Preserve all remaining formal Phase 4 gates, Phase 5 dependency, and the active deployment freeze.

### 14.58 Rust dependency maintenance scan — PR #398 (2026-12-26)

#### Branch and review state

- Created the dedicated feature branch `cargo-unmaintained-maintenance-audit` from the then-current `main` commit `37911569ba26f921241be40cf9d941efe45cffe0`. It is separate from both `main` and `test`.
- Pull request [#398 — ci: report unmaintained Rust dependencies](https://github.com/rekt0ro/ProxyRift/pull/398) targets `main` and remains **OPEN / UNMERGED**. No merge or auto-merge was performed.
- Final PR head: `19e894f65b1a1fc9732a86253906738fd62e6e9e`. GitHub reports its GPG signature as verified (`verification.verified=true`, reason `valid`).
- The PR changes four files (+58 / -1): the existing CI workflow, the commit-signing workflow, the signing-workflow regression test, and a new cargo-unmaintained integration test.

#### Maintenance scan integration

- Added `cargo-unmaintained` **2.1.0** to the existing `CI` validation job rather than creating a separate workflow.
- CI installs the pinned release with `cargo install --locked --version 2.1.0 cargo-unmaintained` into the GitHub-hosted runner's temporary tool directory.
- The scan runs across all targets with `--all-targets --no-exit-code --tree --color never`. Unmaintained-package findings are reported with dependency paths but do not by themselves fail CI. Installation, scanner, network, or API errors remain fatal; the scan is not configured with `continue-on-error`.
- The archived-repository metadata check uses the workflow's read-only `github.token`, written to a temporary file with mode `600` and passed through `GITHUB_TOKEN_PATH`. A shell trap removes the temporary file when the step exits.
- Both installation and the scan completed successfully on the exact final PR head. The separate integration test validates the pinned installation, scan flags, temporary-token handling, read-only workflow permissions, and step ordering.
- No project runtime dependency was added, and `Cargo.toml` / `Cargo.lock` were not changed. The heuristic report is a maintenance signal for review, not proof that a package is vulnerable or deprecated; findings do not trigger automatic dependency replacement.
- Also replaced the floating `actions/checkout@v7` reference in the signing workflow with the verified immutable SHA for `actions/checkout v7.0.1`, and updated its regression test.

#### Exact-head validation and security

- CI run #3248 (`51961161671`) completed successfully on exact head `19e894f65b1a1fc9732a86253906738fd62e6e9e`. The cargo-unmaintained install and scan, workflow integration test, `cargo metadata --locked`, Rust formatting, Rust tests, Clippy, whitespace check, and the repository's configured Python/Ruby, workflow, core-export, and other validation checks all passed.
- CodeQL run #429 (`51961161695`) completed successfully on the same head across Rust, Python, Ruby, and GitHub Actions.
- Commit-signing run #1105 (`51961155031`) completed successfully. GitHub reports the final head as GPG-verified.
- All build, scan, test, and validation work ran on GitHub-hosted Actions runners. No local or external compute was used.

#### Operational boundary and next action

- PR #398 remains open pending normal review. Green CI does not merge it; no merge or auto-merge is authorized by this checkpoint.
- The change does not dispatch Update Configs, run production workloads, alter production scheduling, or change application behavior. cron-job.org remains the permanent production scheduler/dispatcher and continues to trigger GitHub Actions through `workflow_dispatch` only.
- The canonical roadmap/handoff remains maintained **only on `test`**. This section records the feature-branch PR and its verification; it does not copy implementation changes to `test` or `main`.
- ML Intelligence V2 remains **SHADOW ONLY / NOT ACCEPTED**; formal Phase 4 gates remain unsatisfied, Phase 5 remains blocked, and the all-phases deployment freeze remains **ACTIVE**.

### 14.59 Rust 2024 migration and dependency maintenance audit — PR #398 (2026-12-26)

#### Branch and review state

- Pull request [#398 — build: migrate to Rust 2024 and audit dependencies](https://github.com/rekt0ro/ProxyRift/pull/398) targets `main` and remains **OPEN / UNMERGED**. No merge or auto-merge was performed.
- The implementation remains on the dedicated feature branch `cargo-unmaintained-maintenance-audit`, separate from `main` and `test`.
- Exact final PR head: `8d27593c6810210401bc850d7baf89b280fdd775`. GitHub reports its GPG signature as verified (`verification.verified=true`, reason `valid`).
- The PR currently changes 21 files (+980 / -733). This section supersedes the initial scanner-only checkpoint in §14.58.

#### Rust 2024 migration

- Migrated the package from Rust edition 2021 to **2024** in `Cargo.toml`, with workspace resolver 3 metadata for the maintenance-scanner configuration.
- Resolved the Rust 2024 relative temporary drop-order diagnostics in `src/singbox.rs`, `src/source_discovery.rs`, and `src/validator.rs` by making temporary/resource lifetimes explicit, preserving the previous destruction order rather than suppressing the warnings.
- Updated the macro matcher in `src/lib.rs` from `expr` to `expr_2021` to preserve its pre-2024 matching behavior.
- Refreshed the project lockfile, including `pin-project-lite` **0.2.19**, so the project no longer pins the previously yanked 0.2.17 release.

#### Dependency maintenance scan and remaining upstream findings

- Kept `cargo-unmaintained` **2.1.0** in the existing CI validation job. The install is version-pinned and uses `--locked` plus an explicit `+1.101.0` toolchain selection; the install root is added to the current step's PATH before installation, removing the rustup override and Cargo PATH notices.
- The all-target scan completed successfully over **162 packages and 102 repositories**. Findings are informational and non-blocking; scanner, network, token, or API failures remain fatal.
- The scanner's repository-matching heuristic incorrectly classified the generated Microsoft `windows-rs` target package family as missing from the upstream repository tree. Added a narrow nine-name workspace allowlist for `windows-targets` and its architecture-specific packages. The integration test asserts the exact list and ensures `cfg-if` is not allowlisted.
- The only project dependency finding remaining in the scan is `cfg-if` **1.0.5**, whose upstream repository is archived. This is a transitive dependency shared by several active dependencies; no arbitrary fork or broad suppression was introduced. It remains visible for future dependency-tree remediation and is not reported as a vulnerability.
- Installing the latest available `cargo-unmaintained` release still emits five yanked-package notices from that tool's own upstream lockfile: `pin-project-lite 0.2.17`, `serde 1.0.229`, `serde_core 1.0.229`, `serde_derive 1.0.229`, and `chacha20 0.10.1`. These versions are not from ProxyRift's `Cargo.lock`; `--locked` is retained for deterministic tool installation, and no newer upstream scanner release was available at this checkpoint.
- Audited all six repository workflows and both referenced composite actions. Action pins were checked against current official releases; the signing workflow's checkout action is pinned to the verified immutable SHA for `actions/checkout v7.0.1`.

#### Exact-head validation and security

- CI run #3266 (`51977598765`) completed successfully on exact head `8d27593c6810210401bc850d7baf89b280fdd775`. This includes the dependency scan, `cargo metadata --locked`, Ruby/Python/shell/workflow checks, sing-box and Mihomo export validation, formatting, Clippy, whitespace validation, and all Rust test targets.
- Rust tests reported **612 passed, 0 failed** across the configured targets. `cargo fmt --all -- --check` and `cargo clippy --release --all-targets -- -D warnings` also passed.
- CodeQL run #447 (`51977598755`) completed successfully on the same head across Rust, Python, Ruby, and GitHub Actions.
- Commit-signing run #1125 (`51977592634`) completed successfully; GitHub reports the final head as GPG-verified.
- All build, scan, test, and validation work ran on GitHub-hosted Actions runners. No local or external compute was used.

#### Operational boundary and handoff ownership

- PR #398 remains open for normal review. Green CI does not merge it; no merge or auto-merge is authorized by this checkpoint.
- The migration and dependency audit do not dispatch Update Configs, run production workloads, or change production scheduling. cron-job.org remains the permanent production scheduler/dispatcher and continues to trigger GitHub Actions through `workflow_dispatch` only.
- The canonical roadmap/handoff is maintained **only on `test`**. This is a documentation-only checkpoint; the implementation remains exclusively on the feature branch.
- ML Intelligence V2 remains **SHADOW ONLY / NOT ACCEPTED**; formal Phase 4 gates remain unsatisfied, Phase 5 remains blocked, and the all-phases deployment freeze remains **ACTIVE**.



### 14.60 Post-merge handoff — PR #398 (2026-12-26)

#### Merge record

- Pull request [#398 — build: migrate to Rust 2024 and audit dependencies](https://github.com/rekt0ro/ProxyRift/pull/398) is **MERGED**. GitHub records the merge at **2026-12-26 17:37:54 UTC**.
- The merged PR head is `53f790736f4bfb1163d08475138558314c3ebfff`. The resulting merge commit is `3689745a2f283f072fe2c12bd1a5148c246d3aba`, which is the `main` branch HEAD at this checkpoint.
- GitHub reports both the final PR-head commit and the merge commit as verified (`verification.verified=true`, reason `valid`).
- This post-merge record supersedes the pre-merge **OPEN / UNMERGED** status statements in §§14.58 and 14.59. Those entries remain as historical checkpoints; this section is the authoritative current status for PR #398.

#### Final exact-head verification

- CI run [#3272](https://github.com/rekt0ro/ProxyRift/actions/runs/51983169331) completed successfully on the exact final PR head `53f790736f4bfb1163d08475138558314c3ebfff`. The run covered the repository's configured formatting, Rust tests, Clippy, whitespace, Python/Ruby, workflow, core-export, dependency-scan, and related validation checks.
- Commit-signing run [#1133](https://github.com/rekt0ro/ProxyRift/actions/runs/51983163373) completed successfully on that same exact PR head. GitHub reports the commit signature as verified.
- The final CI and signing runs completed before the PR merge. No checks from an earlier PR head are being used as evidence for the final head.
- The dependency-scan caveats recorded in §14.59 remain applicable: the transitive `cfg-if` **1.0.5** dependency still points to an archived upstream repository; the remaining yanked-package notices belong to the `cargo-unmaintained` tool's own upstream lockfile, not ProxyRift's lockfile. These findings are maintenance signals, not vulnerability claims.

#### Branch ownership and operational boundaries

- The PR implementation is now integrated into `main`. No implementation files were copied to `test`.
- The canonical roadmap/handoff remains maintained **only on `test`**. This entry is a documentation-only post-merge record on that branch; it does not merge or synchronize the substantially divergent `test` and `main` histories.
- PR #398 does not dispatch Update Configs, run production workloads, or change production scheduling. cron-job.org remains the permanent production scheduler/dispatcher and continues to trigger GitHub Actions through `workflow_dispatch` only. All ProxyRift execution, builds, validation, processing, and CI remain on GitHub-hosted Actions runners.
- This maintenance PR does not satisfy or waive the ML Intelligence V2 acceptance criteria. The prior state remains **SHADOW ONLY / NOT ACCEPTED**; formal Phase 4 gates remain unsatisfied, Phase 5 remains blocked, and the all-phases deployment freeze remains **ACTIVE**.


### 14.61 Phase 4 ML Intelligence V2 evidence-collection and readiness remediation — PR #403 (2026-12-27)

#### Branch, PR, and exact-head state

- Pull request [#403 — Improve ML V2 evidence collection and readiness gates](https://github.com/rekt0ro/ProxyRift/pull/403) targets `main` and is **OPEN / UNMERGED**. No merge or auto-merge was performed.
- Implementation is isolated on `fix/ml-v2-evidence-readiness`, separate from both `main` and `test`. Exact PR head: `f459d64843f24c7c84793610dc16017ab07b97eb`; base snapshot: `edf2f323bb7682451d510ce27986a1f0449883ff`.
- GitHub reports the final implementation commit signature as GPG-verified (`verification.verified=true`, reason `valid`). The signed commit has the same implementation tree as the original push; the signing workflow amended only the commit signature.
- PR #403 changes eight files (+255 / -18). This entry is the canonical documentation-only checkpoint on `test`; no implementation files are copied to `test`, and the divergent `test` and `main` histories are not merged, rebased, or synchronized.
- Exact-head CI run [#3320](https://github.com/rekt0ro/ProxyRift/actions/runs/52125329124) and CodeQL run [#501](https://github.com/rekt0ro/ProxyRift/actions/runs/52125329119) were **IN PROGRESS** at this handoff checkpoint. Dependency Review in CI had completed successfully; the main validation job and CodeQL analyzers were still running. No test or analysis success is claimed before their completion.
- The signing workflow for the final signed head was also running at this checkpoint. The actual commit signature was independently verified by GitHub as valid; the workflow's eventual conclusion is not substituted for that cryptographic verification.

#### Findings from the latest ML shadow evidence

- The latest audited evidence was Update Configs run #2443. Its Observation V2 history artifact contained **384,000 signed records**, of which **101,428** were direct-probe records. Although records had a seven-day age-retention policy, the 384,000-record cap limited the effective history window to approximately **46.5 hours** at the observed event rate. The artifact set represented roughly 47 normalized main Update Configs run groups plus 44 delayed Stability follow-up run IDs.
- StrictValidation had 67 negative labels overall, but only four negatives in the chronological training partition against the configured minimum of 20. SustainedStream9MiB had zero negative labels and 2,203 Unknown observations. The previous validator classified request connection failures/timeouts together as Ambiguous, preventing a clean candidate-side connection failure from contributing a negative label. Ambiguous, target-side, and timeout evidence must still remain non-negative.
- The held-out connectivity classifier had 834 rows (794 positive / 40 negative), but no true negatives at the default 0.5 threshold. Its PR-AUC (0.9573) was below the protocol prior (0.9742) and source prior (0.9667). The throughput regressor did not beat the protocol prior, and its matched-cohort top-decile lift (1.285x) was below the speed prior (1.504x). The jitter target had zero variance while the prior report nevertheless marked the regressor `shadow_ready`.
- Stability had 734 eligible cross-run pairs, but the independent test partition did not contain sufficient negative evidence. Additional elapsed workflow runs alone do not satisfy label balance, disjoint holdout, or baseline-quality requirements.

#### Remediation in PR #403

- Increased the signed Observation V2 record cap from **384,000 to 1,536,000** and the store-size cap from **512 MiB to 2 GiB**. The seven-day retention rule remains unchanged. This provides four times the retained-record capacity and headroom for the observed run rate; it does not fabricate missing historical observations. Artifact pagination remains at ten pages because the current retained artifact inventory fits within that bound.
- Added a distinct `ConnectionFailure` probe error. Only a non-timeout request connection error is classified as candidate-side connection failure. Timeouts and other ambiguous request failures remain Ambiguous; response-body/read failures and target-side errors remain target errors. Existing independent target-health verification (at least two independently healthy targets, all checked successfully, with no rate limiting) remains mandatory before the observation pipeline can emit a negative candidate label.
- Added a regression-readiness variance check. A zero-variance target such as the observed jitter series is now `not_ready` and does not produce a trainable regressor artifact.
- Replaced the hard-coded Phase 4 acceptance status with explicit, reportable blockers. Classifiers must beat protocol and source priors on calibration/loss and PR-AUC, detect both holdout classes at the default threshold, retain subgroup diagnostics and sufficient source-/target-/endpoint-disjoint holdouts; the sustained-transfer classifier must also beat its speed-prior top-decile baseline. Regressors must beat protocol/source error baselines and have sufficient disjoint holdout coverage; throughput must additionally beat the speed-prior top-decile utility.
- The report says `ready_for_formal_acceptance_review` only when all configured blockers are clear. That state is **not** automatic Phase 4 acceptance or production activation; explicit review remains required. ML V2 remains `shadow_only`, with no production consumer.
- The Update Configs run summary now exposes the ML V2 evaluator step outcome and the first ten Phase 4 blockers. It also reports when the evaluator produced no report, so the optional `continue-on-error` step can no longer be silently mistaken for a successful ML evaluation merely because the overall Update Configs workflow completed.
- The changes do not alter production ranking, candidate eligibility, validation decisions, or subscription publication. The additional logic only improves shadow evidence classification, storage capacity, diagnostics, and readiness reporting.

#### Operational warnings and promotion boundary

- Oversized source-feed responses above the existing 8 MiB safety limit remain rejected. Malformed configurations and unsupported SOCKS4 entries remain excluded. Target-pool quarantine continues to reflect independently observed external target health; these safeguards are not suppressed or converted into candidate-negative labels.
- The earlier Update Configs checkout-order regression was fixed by merged PR #402; run #2445 completed successfully after that fix. This ML remediation is separate from the checkout fix.
- PR #403 does not dispatch Update Configs, run a production workload, alter the scheduler, or activate ML V2. The canonical handoff remains maintained **only on `test`**.
- ML Intelligence V2 remains **SHADOW ONLY / NOT ACCEPTED** until the evidence and model-quality blockers are clear and formal review is completed. Phase 5 remains blocked and the all-phases deployment freeze remains **ACTIVE**.


### 14.62 PR #403 exact-head validation checkpoint after formatting correction (2026-12-27)

#### Updated PR head and signature

- This checkpoint supersedes the initial head and queued-run state recorded in §14.61. PR [#403](https://github.com/rekt0ro/ProxyRift/pull/403) remains **OPEN / UNMERGED** and still targets `main`.
- Exact current feature-branch / PR head: `e9d41effc95750462854981a471275131e17e124`. The branch now has two commits: the ML evidence/readiness implementation and a formatting-only correction to `src/ml_intelligence_v2.rs`. The PR still changes eight files (+255 / -18).
- GitHub reports the final head commit as GPG-verified (`verification.verified=true`, reason `valid`). Its parent implementation commit `f459d64843f24c7c84793610dc16017ab07b97eb` is also GPG-verified. Signing run [#1193](https://github.com/rekt0ro/ProxyRift/actions/runs/52125817098) completed successfully for the final head.
- The canonical handoff update on `test` is itself signed: the documentation-only commit `c19107fe7f5aaef93992870c5413d3894d65e4fc` is GPG-verified, and signing run [#1190](https://github.com/rekt0ro/ProxyRift/actions/runs/52125472353) completed successfully.

#### Initial validation failure and corrective action

- The first PR CI run [#3320](https://github.com/rekt0ro/ProxyRift/actions/runs/52125329124), on the initial implementation head, completed with a failure in `cargo fmt --all -- --check`. The reported differences were Rust formatting only in `src/ml_intelligence_v2.rs`; the workflow's Python/Ruby tests, observation sync tests, workflow regression tests, configuration export checks, dependency review, and earlier validation stages had passed. Because the shell uses `set -e`, Rust tests and Clippy did not run after the formatting check failed.
- Corrected the reported formatting and pushed a dedicated style-only commit. The previous run on the intermediate unsigned head was cancelled when the signed head was updated; it is not used as final validation evidence.

#### Current exact-head checks

- CI run [#3322](https://github.com/rekt0ro/ProxyRift/actions/runs/52125823083) is running on exact head `e9d41effc95750462854981a471275131e17e124`. Dependency Review and the Python/Ruby validation stage have passed. The dependency audit stage was still running at this checkpoint; source/policy, core exports, Rust formatting, Rust tests, and Clippy had not yet reported final outcomes.
- CodeQL run [#503](https://github.com/rekt0ro/ProxyRift/actions/runs/52125823103) is running on the same exact head. Actions, Python, and Ruby analysis completed successfully; Rust analysis remained in progress.
- No green final CI/CodeQL result is claimed in this checkpoint. The PR remains open for review and is not merged. The ML V2 production boundary, Phase 4 acceptance blockers, Phase 5 block, and deployment freeze described in §14.61 remain unchanged.


### 14.63 PR #403 final exact-head CI and security-analysis result (2026-12-27)

#### Final review state

- PR [#403 — Improve ML V2 evidence collection and readiness gates](https://github.com/rekt0ro/ProxyRift/pull/403) remains **OPEN / UNMERGED**. No merge or auto-merge was performed.
- Final feature branch and PR head: `e9d41effc95750462854981a471275131e17e124`; base `main` snapshot: `edf2f323bb7682451d510ce27986a1f0449883ff`. The current `main` ref at this checkpoint is still `edf2f323bb7682451d510ce27986a1f0449883ff`; this remediation was not committed to `main`.
- GitHub reports the final PR head as GPG-verified (`verification.verified=true`, reason `valid`). The implementation commit and the formatting-only follow-up commit are both signed and verified. Signing run [#1193](https://github.com/rekt0ro/ProxyRift/actions/runs/52125817098) completed successfully.
- PR #403 contains two commits and changes eight files (+255 / -18). The ML implementation remains isolated on `fix/ml-v2-evidence-readiness`, separate from `main` and `test`.

#### Exact-head validation — all required checks successful

- CI run [#3322](https://github.com/rekt0ro/ProxyRift/actions/runs/52125823083) completed **SUCCESS** on the exact final head `e9d41effc95750462854981a471275131e17e124`. Both Dependency Review and the full `validate` job completed successfully.
- The validation job passed `cargo fmt --all -- --check`, `cargo test --release --all-targets`, `cargo clippy --release --all-targets -- -D warnings`, and `git diff --check`, in addition to repository policy, shell/workflow, Python/Ruby, Observation V2 sync, dependency audit, pinned-core installation, and exported-configuration checks.
- Rust test logs show **621 passed, 0 failed** across the test binaries (415 + 89 + 3 + 6 + 108). No failing or ignored tests were reported in those groups.
- CodeQL run [#503](https://github.com/rekt0ro/ProxyRift/actions/runs/52125823103) completed **SUCCESS** on the same exact head. All four analyzers — Rust, Actions, Python, and Ruby — completed successfully.
- The initial formatting-only CI failure from run #3320 is superseded by the successful exact-head run #3322. The format correction is included in the signed final head; no checks from an earlier head are used as final evidence.
- The canonical handoff update remains documentation-only on `test`. Its immediately preceding checkpoint commit `b47e6065ae902a962c94c7f13bfa5c4b2b88a5ff` is GPG-verified; signing run [#1194](https://github.com/rekt0ro/ProxyRift/actions/runs/52126066616) completed successfully.

#### Promotion and production boundary

- CI and CodeQL success establish that the PR head passed repository validation and static analysis; they do **not** constitute ML Phase 4 approval or production activation.
- ML V2 remains **SHADOW ONLY / NOT ACCEPTED** until representative evidence and model-quality blockers are clear and explicit formal review is completed. Phase 5 remains blocked and the all-phases deployment freeze remains **ACTIVE**.
- No production Update Configs dispatch or subscription publication was triggered by this work. Production ranking, validation, eligibility, and publication behavior remain unchanged.
- The `test` handoff branch remains independent from `main`; no merge, rebase, or history synchronization was performed. This section is the authoritative final validation checkpoint for PR #403 and supersedes the pending exact-head status recorded in §14.62.


### 14.64 Inventory-aware Observation V2 retention correction — PR #403 (2026-12-27)

#### Root cause and implementation correction

- Review of the current `fix/ml-v2-evidence-readiness` branch found that inventory-aware pruning already required a complete verified artifact restore and a complete, uncapped source inventory. It retained observations for active candidate/source pairs and active source-health records, and it wrote a signed inventory checkpoint so older artifacts would not reintroduce pruned records.
- One exemption undermined that lifecycle: records with no `source_fingerprint` were retained unconditionally. Proxy-candidate observations without source provenance therefore survived inventory pruning and could accumulate until the seven-day age limit, even though they could not be matched to the current source inventory.
- Removed that exemption. After a complete inventory is verified, an observation is retained only when it maps to a currently present candidate/source pair or to an active source-health record. Unscoped candidate observations are now removed and included in the inactive-record removal count.
- Fail-safe guards remain unchanged: cleanup is skipped if the prior artifact restore is incomplete, the current candidate inventory is empty, any required source fetch is failed/missing/oversized, a feed yields an untrusted empty result, or source/global inventory caps are reached. A temporary source outage therefore cannot be mistaken for proof that its proxies disappeared.
- The seven-day age retention and the 1,536,000-record / 2 GiB capacity limits remain. This is not a wholesale purge: history for proxies still represented in the verified current inventory remains available for ML, while inactive or unscoped proxy evidence is removed.
- Updated the inventory-pruning regression test: active candidate evidence and active source-health evidence remain; retired candidate evidence, retired source-health evidence, and an unscoped proxy observation are removed. The test continues to verify the signed inventory checkpoint.

#### Branch, PR, and exact-head state

- PR [#403 — Improve ML V2 evidence collection and readiness gates](https://github.com/rekt0ro/ProxyRift/pull/403) remains **OPEN / UNMERGED** and targets `main`. No merge or auto-merge was performed.
- Exact feature branch / PR head: `64f6033c789fd6762b86891921c43a7550812537`; current `main` base: `0b7f9e5773c9925dbf88e9f822cac2840f5f9b3f`. The implementation remains on `fix/ml-v2-evidence-readiness`, separate from `main` and `test`.
- The two retention-fix commits are `5855a34b806e9481b4f50577fc5a4dc80f4f7f71` (pruning correction) and `64f6033c789fd6762b86891921c43a7550812537` (regression test). GitHub reports both signatures as verified (`verification.verified=true`, reason `valid`). Signing runs [#1216](https://github.com/rekt0ro/ProxyRift/actions/runs/52147790473) and [#1218](https://github.com/rekt0ro/ProxyRift/actions/runs/52147986276) completed successfully; run [#1219](https://github.com/rekt0ro/ProxyRift/actions/runs/52148150164) confirmed the final head was already signed.
- PR #403 currently contains 12 commits and changes 11 files (+1300 / -82). Its description was updated to document inventory-aware retention and the fail-safe cleanup conditions.

#### Exact-head validation and security status

- CI run [#3342](https://github.com/rekt0ro/ProxyRift/actions/runs/52148155205) completed **SUCCESS** on exact head `64f6033c789fd6762b86891921c43a7550812537`. Dependency Review and the full validation job passed.
- The validation job passed `cargo fmt --all -- --check`, `cargo test --release --all-targets`, `cargo clippy --release --all-targets -- -D warnings`, and `git diff --check`, together with dependency audit, source/policy validation, Python/Ruby tests, pinned-core installation, and exported-configuration checks.
- Rust test output reported **624 passed, 0 failed** across the configured test binaries (417 + 90 + 3 + 6 + 108; two additional targets reported zero tests).
- CodeQL run [#523](https://github.com/rekt0ro/ProxyRift/actions/runs/52148155209) completed **SUCCESS** on the same exact head. All four analyzers — Rust, Actions, Python, and Ruby — completed successfully.
- The earlier CI and CodeQL runs on the unsigned intermediate head are not used as final-head evidence.

#### Operational boundary and next action

- The PR remains open for review. No production Update Configs dispatch, artifact mutation, or subscription publication was triggered by this correction. The new cleanup takes effect only after the PR is merged and a subsequent Update Configs run completes a verified artifact restore and complete source inventory.
- The next successful complete inventory cleanup will remove inactive and unscoped proxy-candidate observations while preserving current candidate/source evidence and active source-health records. If inventory completeness cannot be proven, cleanup remains skipped.
- The canonical roadmap/handoff remains maintained **only on `test`**. This section is documentation-only; no implementation files were copied to `test`, and the divergent `test` and `main` histories were not merged, rebased, or synchronized.
- ML Intelligence V2 remains **SHADOW ONLY / NOT ACCEPTED** until representative evidence and model-quality blockers are clear and formal review is completed. Phase 5 remains blocked and the all-phases deployment freeze remains **ACTIVE**.


### 14.65 Observation V2 history restore: controlled CI artifact handling — PR #404 merged (2026-12-28)

#### Merge and implementation

- PR [#404 — Fix Observation V2 history restore for controlled artifacts](https://github.com/rekt0ro/ProxyRift/pull/404) was merged into `main` on 2026-12-28 at 06:36:22 UTC. Merge commit: `2840cb0f2a2b2d5656fd370ffe533e4446e73c08`.
- The final PR head was `8c8716b93c6fe095c10f277de3bd57bbef1df23c`; GitHub reports both the final head and merge commit as GPG-verified.
- PR #404 changed only `scripts/update/sync_observation_v2.py` and `scripts/update/test_sync_observation_v2.py` (+55 / -1).
- Root cause: the CI validation workflow emits controlled-run artifacts named `observation-v2-controlled-<run_id>-<attempt>`. The history-restore parser recognized the legacy `observation-v2-<run_id>-<attempt>` format and the current GitHub display-name format, but did not recognize the controlled variant. Because these artifacts shared the `observation-v2-` prefix, the restore path encountered them as malformed history artifacts and could mark the restore incomplete. Inventory-aware retention correctly remains fail-safe when the prior history restore is incomplete.
- Fix: the artifact-name parser now recognizes the optional `controlled-` prefix and skips controlled CI artifacts before attempting to restore historical observations. Unknown malformed artifact names remain fail-closed; they are not silently ignored.
- Regression coverage verifies that a controlled CI artifact is skipped while a valid previous history artifact is restored and the restore remains complete. A separate regression test confirms that an unrecognized malformed artifact name still causes restore rejection.

#### Exact-head validation

- CI run [#3347](https://github.com/rekt0ro/ProxyRift/actions/runs/52239988461) completed **SUCCESS** on the exact final PR head. Both the `validate` job and `Dependency Review` completed successfully.
- CodeQL run [#528](https://github.com/rekt0ro/ProxyRift/actions/runs/52239988464) completed **SUCCESS** on the same exact PR head.
- The final PR head and the resulting merge commit are both reported by GitHub as GPG-verified. No result from an earlier or intermediate head is used as final validation evidence.

#### Runtime effect and project boundaries

- The fix is merged into `main`, but merge/CI success alone does not prove that a subsequent production Update Configs execution has restored the historical artifacts successfully. Post-merge production artifact restoration has not yet been verified in this checkpoint; confirm it from a later applicable run before treating the runtime recovery as proven.
- This change is limited to Observation V2 history-artifact classification and restoration. It does not change model training, model readiness, acceptance criteria, ranking activation, or deployment policy. ML Intelligence V2 remains **SHADOW ONLY / NOT ACCEPTED**; Phase 5 remains blocked and the all-phases deployment freeze remains **ACTIVE**, as recorded in the preceding checkpoints.
- No manual production Update Configs dispatch or subscription publication was part of this correction.
- This checkpoint is documentation-only and is added to the canonical handoff on `test`. The implementation PR was merged into `main`; no implementation files were copied or cherry-picked into `test`, and the independent `test` and `main` histories were not merged, rebased, or synchronized.

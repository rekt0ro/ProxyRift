# ProxyRift ML Intelligence V2 — Phase 4 Run Ledger

**Owner branch:** `phase4-ml-monitoring`  
**Production source:** `main` only  
**Baseline:** Update Configs run #2377 (`51670408798`, attempt 1, SHA `13432636477d80b2d3f9a43ba4ffbc13127e59d3`)  
**Mode:** Shadow-only. No influence on ranking, selection, eligibility, quotas, validation or publication.

## Tracking rules

- Inspect only Update Configs runs on `main` created after the baseline. Record the exact run ID, attempt, head SHA, job IDs, conclusion, timestamps and artifact IDs for every run.
- Never run Update Configs on `test`. Never change `main` or `test`. All monitoring code, fixes and ledger/handoff edits belong on `phase4-ml-monitoring`.
- Preserve labels: Unknown, NotTested, TargetUnavailable, rate limits, timeouts, core failures, short/incomplete bodies, measurement errors and uncertain target health are not proxy failures.
- Keep production SpeedRanking metrics separate from ML Intelligence V2 metrics.
- Do not mark Phase 4 accepted until all formal dataset, split, holdout, calibration, baseline-lift, subgroup, regression, delayed-Stability and policy-review gates are met.

## Baseline: run #2377

- Run: `51670408798`; attempt 1; SHA `13432636477d80b2d3f9a43ba4ffbc13127e59d3`; branch `main`; success; created `2026-12-24T21:30:32Z`.
- Artifacts: Overview `17804511034`; Light validation `17804525877`; Speed `17804530862`; Observation V2 `17803889519`; ML V2 `17803734856`.
- Observation: 4,097 signed rows across 2 runs; direct probes 3,035; other/unspecified 1,062.
- Stage coverage: Parse 1,137; SourceDiscovery 1,137; HttpHandshake 623; ProtocolCompatibility 400; CandidateEligibility 400; TransportReachability 400; StrictValidation 0; Stability1MiB 0; SustainedStream9MiB 0; Reconnect 0.
- Outcomes: pass 2,897; unknown 698; not-tested 485; fail 17.
- Light validation did execute: 1 MiB stability 390/450; 9 MiB sustained 246/314; selected output 146. Results are in Light artifact, not full-candidate Observation V2 history.
- ML V2: connectivity stage rows 400; accepted 312 (295 positive / 17 negative); unknown 88; candidates 303; sources 287; runs 2; no train/calibration/test rows. Strict and sustained classifiers 0 rows. All 3 regressors 0 eligible rows. Stability pairs 0. All six tasks not ready; ML remains shadow-only.
- SpeedRanking (separate production model): Ridge trained; scored 8,970; 12,112 speed samples; train 10,045 / holdout 747; MAE 0.526 vs 0.563 baseline; top-20% lift 1.52x. These metrics do not satisfy ML V2 Phase 4.
- Dataset fingerprint: `81f9d63521cbcb2a6f2923c4f0faff92a052e2e0db545e95a0c2367e7f7a49f1`.

## Main-only run history

| Run | Attempt | SHA | Conclusion | Artifacts | Metric delta / blocker / fix |
|---|---:|---|---|---|---|
| #2377 / 51670408798 | 1 | 13432636477d80b2d3f9a43ba4ffbc13127e59d3 | success | 17803889519, 17803734856, 17804525877, 17804530862, 17804511034 | Baseline; missing Light stage instrumentation. |
| No newer run found at baseline checkpoint | — | — | — | — | Daily monitor checks subsequent main runs; no synthetic records. |

## Fix queue

1. **Observation producer completeness:** emit HMAC-protected, direct-probe Light stage records from actual validation attempts; attach source/target provenance, actual byte/duration/throughput metrics; preserve unknown/not-tested/target-unavailable states.
2. **Negative-label integrity:** classify only proxy-specific failures with independently confirmed health for the same target. Exclude timeout, target throttle/unavailability, incomplete measurements, local core failures and measurement errors.
3. **Target/endpoint coverage:** increase real independent target and endpoint groups; do not manufacture disjoint IDs.
4. **Delayed Stability:** schedule same candidate/source follow-ups across separate main runs, 25m–24h after 9 MiB success; exclude intervening ambiguous/failure evidence.
5. **Readiness/acceptance:** evaluate all splits, group disjointness, calibration, holdout, baselines, subgroup coverage, regressor MAE/lift and delayed Stability; keep Shadow-only until every gate is green.

## Formal gate

Phase 4 is **IN PROGRESS / NOT ACCEPTED**. Phase 5 is **NOT STARTED** and blocked on formal Phase 4 acceptance. ML V2 remains **SHADOW-ONLY**.

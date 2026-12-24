# GitHub-hosted Runner Vantage Protocol v1

**Status:** Replacement design and implementation on `test`; Phase 6 IN PROGRESS, NOT ACCEPTED.  
**Execution boundary:** GitHub-hosted Actions runners and GitHub-native Actions APIs/artifacts only.

## 1. Purpose

This protocol records the actual cloud placement metadata that GitHub exposes for the runner used by ProxyRift's Observation-only Capture job. It exists to make measurement provenance auditable and to help identify runner-environment effects in the existing corpus.

It does not create independent consumer-network vantage points. The `Region` reported by GitHub's runner provisioner is a cloud execution region. It is not a consumer country, ISP, ASN, access network, fixed/mobile network, or proof of reachability from any unrelated network.

## 2. Allowed architecture

- The source measurement job remains the existing test-branch `Observation-only Capture` job on `ubuntu-latest`.
- A downstream job in the same `update.yml` workflow reads that completed job's log through the GitHub Actions API using the workflow's read-only token. It calls the attempt-specific jobs endpoint, so it does not depend on an optional `run_attempt` field in each job object, and checks the source job SHA when the API includes it.
- The collector extracts only the `Runner Image Provisioner` cloud/region and `Runner Image` image/version fields.
- It writes one small JSON document and uploads it as a GitHub Actions artifact with a bounded 30-day retention.
- No raw log is stored. The artifact is not a database and is not copied to any external storage.
- The collector runs only after a successful observation-only capture on branch `test`. It does not participate in normal subscription publication.

## 3. Record contract

Every record binds the observation run ID, run attempt, source job ID, source job name, and source commit SHA. When available, it includes GitHub's cloud, region, runner image name, and image version, along with a fixed provenance identifier naming the GitHub runner-provisioner log.

The only accepted statuses are:

- `observed`: cloud and region were extracted from the source job's provisioner group.
- `unavailable`: the log was missing, inaccessible, malformed, or did not expose the expected fields.

An unavailable record includes a bounded reason code and null placement fields. It is never filled with a guessed region.

## 4. Security and privacy

- The token requires only `actions: read` and `contents: read`.
- The log download redirect is followed without forwarding the GitHub API token.
- The archive, extracted file sizes, entry count, and candidate log files are bounded.
- The parser reads only the provisioner and runner-image groups. Other log content is discarded.
- No public runner IP lookup, geolocation lookup, third-party ASN service, operator identity, user identifier, device identifier, exact user location, proxy URI, or credential is collected.
- Country, ISP/ASN, fixed/mobile network, or consumer-region values must never be copied from repository variables or labels and represented as measured runner provenance.
- Failure to collect metadata never fails or changes the underlying observation run.

## 5. Evidence use

Runner placement is descriptive provenance. It may be used for diagnostics or evaluation stratification only when enough distinct runs and observed placement groups exist. It is not a candidate feature, quality score, selection input, eligibility rule, quota, validation shortcut, or publication control.

If GitHub keeps placing runs in one region, no cross-region comparison can be claimed. If it reports multiple cloud regions, those support only runner-placement comparisons, not ISP or user-geography claims.

## 6. Retired design

The earlier independent-operator Regional Probe Protocol is cancelled. GitHub-hosted runners cannot become independent volunteer operators by adding secrets or environment variables. A remote operator, operator-owned private key, distributed task service, public intake endpoint, self-hosted machine, VPS, or external regional data store is outside the product's permitted architecture and must not be reintroduced.

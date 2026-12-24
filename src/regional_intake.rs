use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ring::{digest, hmac, signature};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

pub const REGIONAL_SCHEMA_VERSION: u8 = 1;
pub const REGIONAL_RETENTION_SECONDS: u64 = 30 * 24 * 60 * 60;
pub const MAX_TASK_BYTES: usize = 64 * 1024;
pub const MAX_BUNDLE_BYTES: usize = 1024 * 1024;
pub const MAX_POLICY_BYTES: usize = 1024 * 1024;
pub const MAX_CANDIDATES_PER_TASK: usize = 50;
pub const MAX_CONCURRENCY: u8 = 2;
pub const MAX_BYTES_PER_CANDIDATE: u64 = 9 * 1024 * 1024;
pub const MAX_TASK_RUNTIME_SECONDS: u32 = 30 * 60;
pub const MAX_CLOCK_SKEW_SECONDS: u64 = 300;
pub const MAX_STORED_BUNDLES: usize = 10_000;
pub const MAX_STORE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_PROJECT_KEYS: usize = 32;
const MAX_TRUSTED_OPERATORS: usize = 2_048;
pub const REGIONAL_STORE_KEY_ENV: &str = "PROXYRIFT_REGIONAL_STORE_HMAC_KEY";
const TASK_SIGNATURE_DOMAIN: &[u8] = b"ProxyRift regional task manifest v1\0";
const RESULT_SIGNATURE_DOMAIN: &[u8] = b"ProxyRift regional result v1\0";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegionalTrustPolicy {
    pub schema_version: u8,
    pub approved_target_ids: Vec<String>,
    pub approved_test_profile_ids: Vec<String>,
    pub project_keys: Vec<TrustedProjectKey>,
    pub operators: Vec<TrustedOperatorKey>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrustedProjectKey {
    pub key_id: String,
    pub public_key: String,
    pub valid_from: u64,
    pub expires_at: u64,
    pub revoked_at: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TrustedOperatorKey {
    pub operator_id: String,
    pub campaign_id: String,
    pub key_id: String,
    pub public_key: String,
    pub valid_from: u64,
    pub expires_at: u64,
    pub revoked_at: Option<u64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SignedTaskManifest {
    pub schema_version: u8,
    pub project_key_id: String,
    pub payload: String,
    pub signature: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TaskManifestPayload {
    pub schema_version: u8,
    pub campaign_id: String,
    pub manifest_id: String,
    pub nonce: String,
    pub issued_at: u64,
    pub expires_at: u64,
    pub operator_key_id: String,
    pub operator_id: String,
    pub candidate_bundle_sha256: String,
    pub client_version: String,
    pub assignments: Vec<CandidateAssignment>,
    pub max_concurrency: u8,
    pub attempts_per_candidate: u8,
    pub max_bytes_per_candidate: u64,
    pub max_runtime_seconds: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CandidateAssignment {
    pub candidate_id: String,
    pub target_id: String,
    pub test_profile_id: String,
    pub stage: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SignedRegionalResultBundle {
    pub schema_version: u8,
    pub task: SignedTaskManifest,
    pub operator_key_id: String,
    pub payload: String,
    pub signature: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegionalResultPayload {
    pub schema_version: u8,
    pub campaign_id: String,
    pub manifest_id: String,
    pub manifest_nonce: String,
    pub task_payload_sha256: String,
    pub operator_key_id: String,
    pub operator_id: String,
    pub client_version: String,
    pub created_at: u64,
    pub measurements: Vec<RegionalMeasurement>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegionalMeasurement {
    pub record_id: String,
    pub candidate_id: String,
    pub attempt_id: String,
    pub target_id: String,
    pub test_profile_id: String,
    pub stage: String,
    pub outcome: String,
    pub target_health: String,
    pub failure_category: Option<String>,
    pub observed_at: u64,
    pub ip_family: String,
    pub vantage: RegionalVantageMetadata,
    pub median_latency_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub throughput_kbps: Option<f64>,
    pub bytes_transferred: Option<u64>,
    pub duration_ms: Option<f64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegionalVantageMetadata {
    pub country_code: Option<String>,
    pub country_provenance: Option<String>,
    pub region_code: Option<String>,
    pub region_provenance: Option<String>,
    pub asn: Option<String>,
    pub asn_provenance: Option<String>,
    pub network_type: Option<String>,
    pub network_type_provenance: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StoredRegionalResult {
    pub schema_version: u8,
    pub received_at: u64,
    pub bundle: SignedRegionalResultBundle,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct StoredRegionalEnvelope {
    payload: String,
    hmac_sha256: String,
}

pub struct VerifiedRegionalResult {
    pub campaign_id: String,
    pub manifest_id: String,
    pub nonce: String,
    pub operator_id: String,
    pub measurement_count: usize,
    pub record_ids: Vec<String>,
    pub attempt_ids: Vec<String>,
}

struct VerifiedTask {
    payload: TaskManifestPayload,
    payload_bytes: Vec<u8>,
}

pub fn verify_regional_bundle(
    bundle: &SignedRegionalResultBundle,
    policy: &RegionalTrustPolicy,
    received_at: u64,
) -> Result<VerifiedRegionalResult, String> {
    if bundle.schema_version != REGIONAL_SCHEMA_VERSION {
        return Err("unsupported regional bundle schema version".to_string());
    }
    let encoded_bundle = serde_json::to_vec(bundle)
        .map_err(|error| format!("cannot serialize regional bundle: {error}"))?;
    if encoded_bundle.len() > MAX_BUNDLE_BYTES {
        return Err("regional result bundle exceeds the size limit".to_string());
    }

    validate_policy(policy)?;
    let task = verify_task_manifest(&bundle.task, policy, received_at)?;
    if bundle.operator_key_id != task.payload.operator_key_id {
        return Err("result operator key does not match the signed task".to_string());
    }

    let operator = policy
        .operators
        .iter()
        .find(|entry| {
            entry.key_id == bundle.operator_key_id
                && entry.campaign_id == task.payload.campaign_id
        })
        .ok_or_else(|| "operator key is not enrolled for this campaign".to_string())?;
    validate_key_window(
        operator.valid_from,
        operator.expires_at,
        operator.revoked_at,
        received_at,
        "operator",
    )?;

    let operator_public_key = decode_public_key(&operator.public_key)?;
    if key_id(&operator_public_key) != operator.key_id {
        return Err("operator key fingerprint does not match its public key".to_string());
    }

    let (payload, payload_bytes) =
        decode_canonical_payload::<RegionalResultPayload>(&bundle.payload, MAX_BUNDLE_BYTES)?;
    let signature_bytes = decode_base64(&bundle.signature, 64, "operator signature")?;
    if signature_bytes.len() != 64 {
        return Err("operator signature must be 64 bytes".to_string());
    }
    let signed_message = signature_message(RESULT_SIGNATURE_DOMAIN, &payload_bytes);
    signature::UnparsedPublicKey::new(&signature::ED25519, &operator_public_key)
        .verify(&signed_message, &signature_bytes)
        .map_err(|_| "regional result operator signature is invalid".to_string())?;

    if task.payload.operator_id != operator.operator_id {
        return Err("signed task operator pseudonym does not match the enrolled key".to_string());
    }
    validate_result_payload(
        &payload,
        &task.payload,
        &task.payload_bytes,
        &operator.operator_id,
        received_at,
    )?;

    let mut record_ids = Vec::with_capacity(payload.measurements.len());
    let mut attempt_ids = Vec::with_capacity(payload.measurements.len());
    for measurement in &payload.measurements {
        record_ids.push(measurement.record_id.clone());
        attempt_ids.push(measurement.attempt_id.clone());
    }

    Ok(VerifiedRegionalResult {
        campaign_id: payload.campaign_id,
        manifest_id: payload.manifest_id,
        nonce: payload.manifest_nonce,
        operator_id: operator.operator_id.clone(),
        measurement_count: payload.measurements.len(),
        record_ids,
        attempt_ids,
    })
}

fn verify_task_manifest(
    envelope: &SignedTaskManifest,
    policy: &RegionalTrustPolicy,
    received_at: u64,
) -> Result<VerifiedTask, String> {
    if envelope.schema_version != REGIONAL_SCHEMA_VERSION {
        return Err("unsupported task manifest envelope version".to_string());
    }
    let (payload, payload_bytes) =
        decode_canonical_payload::<TaskManifestPayload>(&envelope.payload, MAX_TASK_BYTES)?;
    if payload.schema_version != REGIONAL_SCHEMA_VERSION {
        return Err("unsupported task manifest payload version".to_string());
    }

    let project_key = policy
        .project_keys
        .iter()
        .find(|entry| entry.key_id == envelope.project_key_id)
        .ok_or_else(|| "task manifest project key is not trusted".to_string())?;
    validate_key_window(
        project_key.valid_from,
        project_key.expires_at,
        project_key.revoked_at,
        received_at,
        "project signing",
    )?;

    let project_public_key = decode_public_key(&project_key.public_key)?;
    if key_id(&project_public_key) != project_key.key_id {
        return Err("project key fingerprint does not match its public key".to_string());
    }
    let signature_bytes = decode_base64(&envelope.signature, 64, "task signature")?;
    if signature_bytes.len() != 64 {
        return Err("task signature must be 64 bytes".to_string());
    }
    let signed_message = signature_message(TASK_SIGNATURE_DOMAIN, &payload_bytes);
    signature::UnparsedPublicKey::new(&signature::ED25519, &project_public_key)
        .verify(&signed_message, &signature_bytes)
        .map_err(|_| "task manifest signature is invalid".to_string())?;

    validate_identifier(&payload.campaign_id, 64, "campaign ID")?;
    validate_lower_hex(&payload.manifest_id, 64, "manifest ID")?;
    validate_lower_hex(&payload.nonce, 64, "manifest nonce")?;
    validate_lower_hex(
        &payload.candidate_bundle_sha256,
        64,
        "candidate bundle digest",
    )?;
    validate_lower_hex(&payload.operator_key_id, 64, "operator key ID")?;
    validate_lower_hex(&payload.operator_id, 64, "operator pseudonym")?;
    validate_version(&payload.client_version, "task client version")?;

    if payload.expires_at <= payload.issued_at
        || payload.expires_at.saturating_sub(payload.issued_at)
            > u64::from(MAX_TASK_RUNTIME_SECONDS)
        || payload.issued_at > received_at.saturating_add(MAX_CLOCK_SKEW_SECONDS)
        || payload.expires_at < received_at
    {
        return Err("task manifest is expired or has an invalid time window".to_string());
    }
    if payload.assignments.is_empty()
        || payload.assignments.len() > MAX_CANDIDATES_PER_TASK
        || payload.max_concurrency == 0
        || payload.max_concurrency > MAX_CONCURRENCY
        || payload.attempts_per_candidate != 1
        || payload.max_bytes_per_candidate == 0
        || payload.max_bytes_per_candidate > MAX_BYTES_PER_CANDIDATE
        || payload.max_runtime_seconds == 0
        || payload.max_runtime_seconds > MAX_TASK_RUNTIME_SECONDS
    {
        return Err("task manifest exceeds a protocol execution limit".to_string());
    }

    let mut candidate_ids = HashSet::new();
    for assignment in &payload.assignments {
        validate_lower_hex(&assignment.candidate_id, 64, "candidate ID")?;
        validate_identifier(&assignment.target_id, 64, "target ID")?;
        validate_identifier(&assignment.test_profile_id, 64, "test profile ID")?;
        validate_stage(&assignment.stage)?;
        if !candidate_ids.insert(assignment.candidate_id.as_str()) {
            return Err("task manifest contains a duplicate candidate ID".to_string());
        }
        if !policy
            .approved_target_ids
            .iter()
            .any(|target| target == &assignment.target_id)
        {
            return Err("task manifest references an unapproved target ID".to_string());
        }
        if !policy
            .approved_test_profile_ids
            .iter()
            .any(|profile| profile == &assignment.test_profile_id)
        {
            return Err("task manifest references an unapproved test profile".to_string());
        }
    }

    Ok(VerifiedTask {
        payload,
        payload_bytes,
    })
}

fn validate_result_payload(
    payload: &RegionalResultPayload,
    task: &TaskManifestPayload,
    task_bytes: &[u8],
    operator_id: &str,
    received_at: u64,
) -> Result<(), String> {
    if payload.schema_version != REGIONAL_SCHEMA_VERSION {
        return Err("unsupported regional result payload version".to_string());
    }
    if payload.campaign_id != task.campaign_id
        || payload.manifest_id != task.manifest_id
        || payload.manifest_nonce != task.nonce
        || payload.operator_key_id != task.operator_key_id
        || payload.operator_id != operator_id
        || payload.client_version != task.client_version
        || payload.task_payload_sha256 != sha256_hex(task_bytes)
    {
        return Err("regional result does not match its signed task manifest".to_string());
    }
    if payload.created_at > received_at.saturating_add(MAX_CLOCK_SKEW_SECONDS)
        || payload.created_at < task.issued_at.saturating_sub(MAX_CLOCK_SKEW_SECONDS)
        || payload.created_at > task.expires_at.saturating_add(MAX_CLOCK_SKEW_SECONDS)
    {
        return Err("regional result creation timestamp is outside the task window".to_string());
    }
    if payload.measurements.len() != task.assignments.len() {
        return Err(
            "regional result does not contain exactly one result per assigned candidate".to_string(),
        );
    }

    let mut candidate_ids = HashSet::new();
    let mut record_ids = HashSet::new();
    let mut attempt_ids = HashSet::new();
    for measurement in &payload.measurements {
        validate_lower_hex(&measurement.record_id, 64, "regional record ID")?;
        validate_lower_hex(&measurement.candidate_id, 64, "candidate ID")?;
        validate_lower_hex(&measurement.attempt_id, 32, "attempt ID")?;
        if !candidate_ids.insert(measurement.candidate_id.as_str()) {
            return Err("regional result contains a duplicate candidate measurement".to_string());
        }
        if !record_ids.insert(measurement.record_id.as_str()) {
            return Err("regional result contains a duplicate record ID".to_string());
        }
        if !attempt_ids.insert(measurement.attempt_id.as_str()) {
            return Err("regional result contains a duplicate attempt ID".to_string());
        }

        let assignment = task
            .assignments
            .iter()
            .find(|entry| entry.candidate_id == measurement.candidate_id)
            .ok_or_else(|| {
                "regional result contains a candidate absent from its task".to_string()
            })?;
        if measurement.target_id != assignment.target_id
            || measurement.test_profile_id != assignment.test_profile_id
            || measurement.stage != assignment.stage
        {
            return Err(
                "regional measurement target, profile, or stage differs from its task".to_string(),
            );
        }
        if measurement.observed_at < task.issued_at.saturating_sub(MAX_CLOCK_SKEW_SECONDS)
            || measurement.observed_at > received_at.saturating_add(MAX_CLOCK_SKEW_SECONDS)
            || measurement.observed_at > task.expires_at.saturating_add(MAX_CLOCK_SKEW_SECONDS)
            || measurement.observed_at > payload.created_at.saturating_add(MAX_CLOCK_SKEW_SECONDS)
        {
            return Err("regional measurement timestamp is outside the task window".to_string());
        }
        validate_measurement(measurement, task)?;
    }
    Ok(())
}

fn validate_measurement(
    measurement: &RegionalMeasurement,
    task: &TaskManifestPayload,
) -> Result<(), String> {
    if measurement.ip_family != "ipv4" && measurement.ip_family != "ipv6" {
        return Err("regional measurement IP family must be ipv4 or ipv6".to_string());
    }
    if !matches!(
        measurement.target_health.as_str(),
        "healthy" | "unavailable" | "unknown" | "not_evaluated"
    ) {
        return Err("regional measurement target health is invalid".to_string());
    }
    if !matches!(
        measurement.outcome.as_str(),
        "pass" | "fail" | "not_tested" | "unknown" | "target_unavailable"
    ) {
        return Err("regional measurement outcome is invalid".to_string());
    }
    if let Some(category) = &measurement.failure_category {
        if !matches!(
            category.as_str(),
            "malformed_config"
                | "unsupported_protocol"
                | "consumer_incompatible"
                | "selection_policy_rejected"
                | "hard_validation_failed"
                | "dns_failure"
                | "connection_refused"
                | "connection_timeout"
                | "proxy_connection"
                | "proxy_timeout"
                | "tls_failure"
                | "authentication_failure"
                | "protocol_mismatch"
                | "upstream_blocked"
                | "proxy_reset"
                | "malformed_response"
                | "target_rate_limited"
                | "target_unavailable"
                | "core_unavailable"
                | "measurement_incomplete"
                | "measurement_error"
                | "unknown"
        ) {
            return Err("regional measurement failure category is invalid".to_string());
        }
    }

    for value in [
        measurement.median_latency_ms,
        measurement.jitter_ms,
        measurement.throughput_kbps,
        measurement.duration_ms,
    ]
    .into_iter()
    .flatten()
    {
        if !value.is_finite() || value < 0.0 {
            return Err("regional measurement contains a non-finite or negative metric".to_string());
        }
    }
    if measurement.bytes_transferred.is_some_and(|bytes| bytes > task.max_bytes_per_candidate)
        || measurement
            .duration_ms
            .is_some_and(|duration| duration > f64::from(task.max_runtime_seconds) * 1000.0)
    {
        return Err("regional measurement exceeds the signed task resource limits".to_string());
    }

    match measurement.outcome.as_str() {
        "pass" => {
            if measurement.target_health != "healthy" || measurement.failure_category.is_some() {
                return Err(
                    "pass outcome requires a healthy target and no failure category".to_string(),
                );
            }
        }
        "fail" => {
            if measurement.target_health != "healthy" || measurement.failure_category.is_none() {
                return Err(
                    "fail outcome requires a healthy target and a failure category".to_string(),
                );
            }
        }
        "target_unavailable" => {
            if measurement.target_health != "unavailable"
                || measurement.failure_category.is_none()
                || has_measurements(measurement)
            {
                return Err(
                    "target-unavailable outcome has inconsistent target or measurement fields"
                        .to_string(),
                );
            }
        }
        "not_tested" => {
            if measurement.target_health != "not_evaluated"
                || measurement.failure_category.is_some()
                || has_measurements(measurement)
            {
                return Err(
                    "not-tested outcome must not contain measurements or a failure category"
                        .to_string(),
                );
            }
        }
        "unknown" => {
            if measurement.failure_category.is_none() {
                return Err("unknown outcome requires an explicit failure category".to_string());
            }
        }
        _ => return Err("regional measurement outcome is invalid".to_string()),
    }

    validate_vantage(&measurement.vantage)
}

fn has_measurements(measurement: &RegionalMeasurement) -> bool {
    measurement.median_latency_ms.is_some()
        || measurement.jitter_ms.is_some()
        || measurement.throughput_kbps.is_some()
        || measurement.bytes_transferred.is_some()
        || measurement.duration_ms.is_some()
}

fn validate_vantage(vantage: &RegionalVantageMetadata) -> Result<(), String> {
    validate_provenance(
        vantage.country_code.as_deref(),
        vantage.country_provenance.as_deref(),
        "country",
    )?;
    if let Some(country) = &vantage.country_code {
        if country.len() != 2 || !country.bytes().all(|byte| byte.is_ascii_uppercase()) {
            return Err("country code must be an uppercase ISO alpha-2 code".to_string());
        }
    }
    validate_provenance(
        vantage.region_code.as_deref(),
        vantage.region_provenance.as_deref(),
        "region",
    )?;
    if let Some(region) = &vantage.region_code {
        if region.len() < 4
            || region.len() > 16
            || !region
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'-')
            || !region.as_bytes().get(2).is_some_and(|byte| *byte == b'-')
        {
            return Err("region code must be a coarse uppercase ISO subdivision code".to_string());
        }
    }
    if vantage.region_code.is_some() && vantage.country_code.is_none() {
        return Err("region code requires its country code".to_string());
    }
    validate_provenance(vantage.asn.as_deref(), vantage.asn_provenance.as_deref(), "ASN")?;
    if let Some(asn) = &vantage.asn {
        if asn.len() < 3
            || asn.len() > 12
            || !asn.starts_with("AS")
            || !asn[2..].bytes().all(|byte| byte.is_ascii_digit())
            || asn[2..].parse::<u32>().ok().filter(|value| *value > 0).is_none()
        {
            return Err("ASN must use the AS<number> form".to_string());
        }
    }
    validate_provenance(
        vantage.network_type.as_deref(),
        vantage.network_type_provenance.as_deref(),
        "network type",
    )?;
    if vantage.network_type.as_deref().is_some_and(|value| {
        !matches!(value, "fixed" | "mobile" | "datacenter" | "other")
    }) {
        return Err("regional network type is invalid".to_string());
    }
    Ok(())
}

fn validate_provenance(
    value: Option<&str>,
    provenance: Option<&str>,
    field: &str,
) -> Result<(), String> {
    match (value, provenance) {
        (Some(value), Some("operator_declared" | "independently_verified"))
            if !value.trim().is_empty() =>
        {
            Ok(())
        }
        (None, None) => Ok(()),
        _ => Err(format!(
            "regional {field} metadata requires a value and explicit provenance"
        )),
    }
}

fn validate_policy(policy: &RegionalTrustPolicy) -> Result<(), String> {
    if policy.schema_version != REGIONAL_SCHEMA_VERSION {
        return Err("unsupported regional trust policy version".to_string());
    }
    if policy.project_keys.is_empty()
        || policy.operators.is_empty()
        || policy.approved_target_ids.is_empty()
        || policy.approved_test_profile_ids.is_empty()
        || policy.approved_target_ids.len() > 128
        || policy.approved_test_profile_ids.len() > 128
        || policy.project_keys.len() > MAX_PROJECT_KEYS
        || policy.operators.len() > MAX_TRUSTED_OPERATORS
    {
        return Err("regional trust policy is incomplete or exceeds its limits".to_string());
    }
    ensure_unique_identifiers(&policy.approved_target_ids, "approved target ID")?;
    ensure_unique_identifiers(&policy.approved_test_profile_ids, "approved test profile ID")?;

    let mut project_ids = HashSet::new();
    for entry in &policy.project_keys {
        validate_lower_hex(&entry.key_id, 64, "project key ID")?;
        if !project_ids.insert(entry.key_id.as_str()) {
            return Err("regional trust policy contains a duplicate project key".to_string());
        }
        validate_key_window_shape(entry.valid_from, entry.expires_at, "project signing")?;
        let public_key = decode_public_key(&entry.public_key)?;
        if key_id(&public_key) != entry.key_id {
            return Err("project key fingerprint does not match its public key".to_string());
        }
    }

    let mut operator_keys = HashSet::new();
    let mut operator_pseudonyms = HashSet::new();
    for entry in &policy.operators {
        validate_lower_hex(&entry.operator_id, 64, "operator pseudonym")?;
        validate_lower_hex(&entry.key_id, 64, "operator key ID")?;
        validate_identifier(&entry.campaign_id, 64, "operator campaign ID")?;
        if !operator_keys.insert(entry.key_id.as_str()) {
            return Err("regional trust policy contains a duplicate operator key".to_string());
        }
        if project_ids.contains(entry.key_id.as_str()) {
            return Err("project and operator signing keys must be distinct".to_string());
        }
        if !operator_pseudonyms.insert(entry.operator_id.as_str()) {
            return Err(
                "regional trust policy contains a repeated campaign-scoped operator pseudonym"
                    .to_string(),
            );
        }
        validate_key_window_shape(entry.valid_from, entry.expires_at, "operator")?;
        let public_key = decode_public_key(&entry.public_key)?;
        if key_id(&public_key) != entry.key_id {
            return Err("operator key fingerprint does not match its public key".to_string());
        }
    }
    Ok(())
}

fn validate_key_window_shape(valid_from: u64, expires_at: u64, name: &str) -> Result<(), String> {
    if expires_at <= valid_from {
        return Err(format!("{name} key validity window is invalid"));
    }
    Ok(())
}

fn validate_key_window(
    valid_from: u64,
    expires_at: u64,
    revoked_at: Option<u64>,
    timestamp: u64,
    name: &str,
) -> Result<(), String> {
    if timestamp < valid_from
        || timestamp > expires_at
        || revoked_at.is_some_and(|revoked_at| timestamp >= revoked_at)
    {
        return Err(format!("{name} key is not active at the receipt time"));
    }
    Ok(())
}

fn ensure_unique_identifiers(values: &[String], name: &str) -> Result<(), String> {
    let mut seen = HashSet::new();
    for value in values {
        validate_identifier(value, 64, name)?;
        if !seen.insert(value.as_str()) {
            return Err(format!("regional trust policy contains a duplicate {name}"));
        }
    }
    Ok(())
}

fn validate_stage(stage: &str) -> Result<(), String> {
    if !matches!(
        stage,
        "transport_reachability"
            | "http_handshake"
            | "light_precheck"
            | "strict_validation"
            | "stability_1_mib"
            | "sustained_stream_9_mib"
            | "reconnect"
    ) {
        return Err("task references an unsupported regional probe stage".to_string());
    }
    Ok(())
}

fn validate_version(value: &str, name: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > 64
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'+' | b'_'))
    {
        return Err(format!("{name} is invalid"));
    }
    Ok(())
}

fn validate_identifier(value: &str, max_length: usize, name: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > max_length
        || !value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_')
        })
    {
        return Err(format!("{name} is invalid"));
    }
    Ok(())
}

fn validate_lower_hex(value: &str, length: usize, name: &str) -> Result<(), String> {
    if value.len() != length
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(format!("{name} must be {length} lowercase hexadecimal characters"));
    }
    Ok(())
}

fn decode_public_key(value: &str) -> Result<Vec<u8>, String> {
    let bytes = decode_base64(value, 32, "Ed25519 public key")?;
    if bytes.len() != 32 {
        return Err("Ed25519 public key must be 32 bytes".to_string());
    }
    Ok(bytes)
}

fn decode_base64(value: &str, max_bytes: usize, name: &str) -> Result<Vec<u8>, String> {
    if value.len() > max_bytes.saturating_mul(2) {
        return Err(format!("{name} exceeds its encoded size limit"));
    }
    let bytes = URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| format!("{name} is not valid unpadded URL-safe base64"))?;
    if bytes.len() > max_bytes || URL_SAFE_NO_PAD.encode(&bytes) != value {
        return Err(format!("{name} exceeds its limit or is not canonical base64"));
    }
    Ok(bytes)
}

fn decode_canonical_payload<T: DeserializeOwned + Serialize>(
    encoded: &str,
    max_bytes: usize,
) -> Result<(T, Vec<u8>), String> {
    let bytes = decode_base64(encoded, max_bytes, "signed payload")?;
    let payload = serde_json::from_slice::<T>(&bytes)
        .map_err(|error| format!("signed payload schema is invalid: {error}"))?;
    let canonical = serde_json::to_vec(&payload)
        .map_err(|error| format!("cannot canonicalize signed payload: {error}"))?;
    if canonical != bytes {
        return Err("signed payload is not canonical JSON".to_string());
    }
    Ok((payload, bytes))
}

fn signature_message(domain: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut message = Vec::with_capacity(domain.len() + payload.len());
    message.extend_from_slice(domain);
    message.extend_from_slice(payload);
    message
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(digest::digest(&digest::SHA256, bytes).as_ref())
}

fn key_id(public_key: &[u8]) -> String {
    sha256_hex(public_key)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(char::from(HEX[usize::from(byte >> 4)]));
        output.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    output
}

pub struct RegionalStoreKey {
    key: hmac::Key,
}

impl RegionalStoreKey {
    pub fn from_secret(secret: &str) -> Result<Self, String> {
        if secret.len() < 32
            || secret
                .chars()
                .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err(
                "regional store HMAC key must contain at least 32 bytes and no whitespace or control characters"
                    .to_string(),
            );
        }
        Ok(Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
        })
    }

    fn sign(&self, payload: &[u8]) -> String {
        hex_encode(hmac::sign(&self.key, &store_signing_message(payload)).as_ref())
    }

    fn verify(&self, payload: &[u8], signature_hex: &str) -> Result<(), String> {
        let signature_bytes = decode_hex(signature_hex, 32, "regional store HMAC")?;
        hmac::verify(
            &self.key,
            &store_signing_message(payload),
            &signature_bytes,
        )
        .map_err(|_| "regional store HMAC verification failed".to_string())
    }
}

fn store_signing_message(payload: &[u8]) -> Vec<u8> {
    let mut message = b"ProxyRift regional result store v1\0".to_vec();
    message.extend_from_slice(payload);
    message
}

fn decode_hex(value: &str, expected_bytes: usize, name: &str) -> Result<Vec<u8>, String> {
    if value.len() != expected_bytes * 2
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(format!("{name} encoding is invalid"));
    }
    let mut bytes = Vec::with_capacity(expected_bytes);
    for pair in value.as_bytes().chunks_exact(2) {
        let high = char::from(pair[0])
            .to_digit(16)
            .ok_or_else(|| format!("{name} encoding is invalid"))?;
        let low = char::from(pair[1])
            .to_digit(16)
            .ok_or_else(|| format!("{name} encoding is invalid"))?;
        bytes.push(((high << 4) | low) as u8);
    }
    Ok(bytes)
}

pub struct RegionalResultStore {
    path: PathBuf,
    key: RegionalStoreKey,
}

impl RegionalResultStore {
    pub fn new(path: impl Into<PathBuf>, key: RegionalStoreKey) -> Self {
        Self {
            path: path.into(),
            key,
        }
    }

    pub fn append(
        &self,
        bundle: SignedRegionalResultBundle,
        policy: &RegionalTrustPolicy,
        received_at: u64,
    ) -> Result<usize, String> {
        verify_regional_bundle(&bundle, policy, received_at)?;
        let bundle_bytes = serde_json::to_vec(&bundle)
            .map_err(|error| format!("cannot serialize regional bundle: {error}"))?;
        if bundle_bytes.len() > MAX_BUNDLE_BYTES {
            return Err("regional result bundle exceeds the size limit".to_string());
        }

        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|error| {
                    format!("cannot create regional store directory: {error}")
                })?;
            }
        }
        let _lock = StoreLock::acquire(&self.path)?;
        let mut retained = Vec::<StoredRegionalResult>::new();
        let mut nonce_keys = HashSet::<String>::new();
        let mut manifest_keys = HashSet::<String>::new();
        let mut record_ids = HashSet::<String>::new();
        let mut attempt_ids = HashSet::<String>::new();

        if self.path.is_file() {
            let metadata = fs::metadata(&self.path).map_err(|error| {
                format!("cannot inspect regional store {}: {error}", self.path.display())
            })?;
            if metadata.len() > MAX_STORE_BYTES {
                return Err("regional store exceeds its configured byte limit".to_string());
            }
            let contents = fs::read_to_string(&self.path).map_err(|error| {
                format!("cannot read regional store {}: {error}", self.path.display())
            })?;
            if contents.len() as u64 > MAX_STORE_BYTES {
                return Err("regional store exceeds its configured byte limit".to_string());
            }
            for (index, line) in contents.lines().enumerate() {
                if line.len() > MAX_BUNDLE_BYTES * 2 + 256 {
                    return Err(format!("regional store row {} exceeds its size limit", index + 1));
                }
                if line.trim().is_empty() {
                    return Err(format!("regional store contains an empty line at {}", index + 1));
                }
                let envelope = serde_json::from_str::<StoredRegionalEnvelope>(line)
                    .map_err(|error| {
                        format!("invalid regional store envelope on line {}: {error}", index + 1)
                    })?;
                let (stored, bytes) =
                    decode_canonical_payload::<StoredRegionalResult>(
                        &envelope.payload,
                        MAX_BUNDLE_BYTES * 2,
                    )?;
                self.key.verify(&bytes, &envelope.hmac_sha256)?;
                if stored.schema_version != REGIONAL_SCHEMA_VERSION
                    || stored.received_at > received_at
                {
                    return Err(format!(
                        "regional store row {} has invalid version or receipt time",
                        index + 1
                    ));
                }
                let verified = verify_regional_bundle(&stored.bundle, policy, stored.received_at)
                    .map_err(|error| {
                        format!("regional store row {} is not verifiable: {error}", index + 1)
                    })?;
                if received_at.saturating_sub(stored.received_at) <= REGIONAL_RETENTION_SECONDS {
                    let nonce_key = nonce_key(&verified);
                    if !nonce_keys.insert(nonce_key) {
                        return Err("regional store contains a repeated task nonce".to_string());
                    }
                    if !manifest_keys.insert(manifest_key(&verified)) {
                        return Err(
                            "regional store contains a repeated task manifest ID".to_string(),
                        );
                    }
                    for record_id in verified.record_ids {
                        if !record_ids.insert(record_id) {
                            return Err("regional store contains a duplicate record ID".to_string());
                        }
                    }
                    for attempt_id in verified.attempt_ids {
                        if !attempt_ids.insert(attempt_id) {
                            return Err(
                                "regional store contains a duplicate attempt ID".to_string(),
                            );
                        }
                    }
                    retained.push(stored);
                }
            }
        }

        let incoming = verify_regional_bundle(&bundle, policy, received_at)?;
        if !nonce_keys.insert(nonce_key(&incoming)) {
            return Err("regional result task nonce has already been accepted".to_string());
        }
        if !manifest_keys.insert(manifest_key(&incoming)) {
            return Err("regional result manifest ID has already been accepted".to_string());
        }
        for record_id in incoming.record_ids {
            if !record_ids.insert(record_id) {
                return Err("regional result record ID has already been accepted".to_string());
            }
        }
        for attempt_id in incoming.attempt_ids {
            if !attempt_ids.insert(attempt_id) {
                return Err("regional result attempt ID has already been accepted".to_string());
            }
        }

        retained.push(StoredRegionalResult {
            schema_version: REGIONAL_SCHEMA_VERSION,
            received_at,
            bundle,
        });
        if retained.len() > MAX_STORED_BUNDLES {
            eprintln!(
                "[WARN] [Regional result store] Bundle cap reached | retained: {} | new bundle rejected",
                retained.len().saturating_sub(1)
            );
            return Err(
                "regional store bundle cap reached; new bundle rejected without evicting retained evidence"
                    .to_string(),
            );
        }

        let mut output = Vec::new();
        for stored in &retained {
            let payload = serde_json::to_vec(stored)
                .map_err(|error| format!("cannot serialize regional store row: {error}"))?;
            let envelope = StoredRegionalEnvelope {
                payload: URL_SAFE_NO_PAD.encode(&payload),
                hmac_sha256: self.key.sign(&payload),
            };
            serde_json::to_writer(&mut output, &envelope)
                .map_err(|error| format!("cannot serialize regional store envelope: {error}"))?;
            output.push(b'\n');
        }
        if output.len() as u64 > MAX_STORE_BYTES {
            eprintln!(
                "[WARN] [Regional result store] Byte cap reached | bytes: {} | new bundle rejected",
                output.len()
            );
            return Err(
                "regional store byte cap reached; new bundle rejected without evicting retained evidence"
                    .to_string(),
            );
        }

        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let file_name = self
            .path
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| "regional store path must have a valid file name".to_string())?;
        let temporary = self.path.with_file_name(format!(
            "{file_name}.tmp-{}-{nonce}",
            std::process::id()
        ));
        let write_result = (|| -> Result<(), String> {
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options
                .open(&temporary)
                .map_err(|error| format!("cannot create regional store temporary file: {error}"))?;
            file.write_all(&output)
                .map_err(|error| format!("cannot write regional store temporary file: {error}"))?;
            file.sync_all()
                .map_err(|error| format!("cannot sync regional store temporary file: {error}"))?;
            fs::rename(&temporary, &self.path)
                .map_err(|error| format!("cannot replace regional store: {error}"))?;
            Ok(())
        })();
        if write_result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        write_result?;
        Ok(1)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn nonce_key(verified: &VerifiedRegionalResult) -> String {
    format!("{}:{}", verified.campaign_id, verified.nonce)
}

fn manifest_key(verified: &VerifiedRegionalResult) -> String {
    format!("{}:{}", verified.campaign_id, verified.manifest_id)
}

const STORE_LOCK_TIMEOUT: Duration = Duration::from_secs(10);

struct StoreLock {
    _file: File,
}

impl StoreLock {
    fn acquire(store_path: &Path) -> Result<Self, String> {
        let file_name = store_path
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| "regional store path must have a valid file name".to_string())?;
        let lock_path = store_path.with_file_name(format!("{file_name}.lock"));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|error| format!("cannot open regional store lock: {error}"))?;
        let started = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { _file: file }),
                Err(TryLockError::WouldBlock) => {
                    if started.elapsed() >= STORE_LOCK_TIMEOUT {
                        return Err("timed out waiting for regional store lock".to_string());
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                Err(TryLockError::Error(error)) => {
                    return Err(format!("cannot acquire regional store lock: {error}"));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_PATH: AtomicU64 = AtomicU64::new(0);

    fn temp_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "proxyrift-regional-{label}-{}-{}",
            std::process::id(),
            NEXT_PATH.fetch_add(1, Ordering::Relaxed)
        ))
    }

    fn make_bundle(received_at: u64) -> (RegionalTrustPolicy, SignedRegionalResultBundle) {
        let project_seed = [41u8; 32];
        let operator_seed = [73u8; 32];
        let project_key = Ed25519KeyPair::from_seed_unchecked(&project_seed).unwrap();
        let operator_key = Ed25519KeyPair::from_seed_unchecked(&operator_seed).unwrap();
        let project_public_key = project_key.public_key().as_ref().to_vec();
        let operator_public_key = operator_key.public_key().as_ref().to_vec();
        let project_key_id = key_id(&project_public_key);
        let operator_key_id = key_id(&operator_public_key);
        let operator_id = "9".repeat(64);
        let issued_at = received_at.saturating_sub(100);
        let expires_at = received_at + 600;

        let task_payload = TaskManifestPayload {
            schema_version: REGIONAL_SCHEMA_VERSION,
            campaign_id: "pilot-2026".to_string(),
            manifest_id: format!("{:064x}", received_at),
            nonce: format!("{:064x}", received_at + 1),
            issued_at,
            expires_at,
            operator_key_id: operator_key_id.clone(),
            operator_id: operator_id.clone(),
            candidate_bundle_sha256: "c".repeat(64),
            client_version: "1.0.0".to_string(),
            assignments: vec![CandidateAssignment {
                candidate_id: "d".repeat(64),
                target_id: "target-a".to_string(),
                test_profile_id: "http-handshake".to_string(),
                stage: "http_handshake".to_string(),
            }],
            max_concurrency: 2,
            attempts_per_candidate: 1,
            max_bytes_per_candidate: MAX_BYTES_PER_CANDIDATE,
            max_runtime_seconds: MAX_TASK_RUNTIME_SECONDS,
        };
        let task_bytes = serde_json::to_vec(&task_payload).unwrap();
        let task_envelope = SignedTaskManifest {
            schema_version: REGIONAL_SCHEMA_VERSION,
            project_key_id: project_key_id.clone(),
            payload: URL_SAFE_NO_PAD.encode(&task_bytes),
            signature: URL_SAFE_NO_PAD.encode(
                project_key
                    .sign(&signature_message(TASK_SIGNATURE_DOMAIN, &task_bytes))
                    .as_ref(),
            ),
        };

        let result_payload = RegionalResultPayload {
            schema_version: REGIONAL_SCHEMA_VERSION,
            campaign_id: task_payload.campaign_id.clone(),
            manifest_id: task_payload.manifest_id.clone(),
            manifest_nonce: task_payload.nonce.clone(),
            task_payload_sha256: sha256_hex(&task_bytes),
            operator_key_id: operator_key_id.clone(),
            operator_id: operator_id.clone(),
            client_version: task_payload.client_version.clone(),
            created_at: received_at.saturating_sub(10),
            measurements: vec![RegionalMeasurement {
                record_id: format!("{:064x}", received_at + 2),
                candidate_id: "d".repeat(64),
                attempt_id: format!("{:032x}", received_at),
                target_id: "target-a".to_string(),
                test_profile_id: "http-handshake".to_string(),
                stage: "http_handshake".to_string(),
                outcome: "pass".to_string(),
                target_health: "healthy".to_string(),
                failure_category: None,
                observed_at: received_at.saturating_sub(5),
                ip_family: "ipv4".to_string(),
                vantage: RegionalVantageMetadata {
                    country_code: Some("NL".to_string()),
                    country_provenance: Some("operator_declared".to_string()),
                    region_code: None,
                    region_provenance: None,
                    asn: Some("AS64500".to_string()),
                    asn_provenance: Some("operator_declared".to_string()),
                    network_type: Some("fixed".to_string()),
                    network_type_provenance: Some("operator_declared".to_string()),
                },
                median_latency_ms: Some(24.0),
                jitter_ms: None,
                throughput_kbps: None,
                bytes_transferred: Some(128),
                duration_ms: Some(100.0),
            }],
        };
        let result_bytes = serde_json::to_vec(&result_payload).unwrap();
        let bundle = SignedRegionalResultBundle {
            schema_version: REGIONAL_SCHEMA_VERSION,
            task: task_envelope,
            operator_key_id: operator_key_id.clone(),
            payload: URL_SAFE_NO_PAD.encode(&result_bytes),
            signature: URL_SAFE_NO_PAD.encode(
                operator_key
                    .sign(&signature_message(RESULT_SIGNATURE_DOMAIN, &result_bytes))
                    .as_ref(),
            ),
        };
        let policy = RegionalTrustPolicy {
            schema_version: REGIONAL_SCHEMA_VERSION,
            approved_target_ids: vec!["target-a".to_string()],
            approved_test_profile_ids: vec!["http-handshake".to_string()],
            project_keys: vec![TrustedProjectKey {
                key_id: project_key_id,
                public_key: URL_SAFE_NO_PAD.encode(project_public_key),
                valid_from: received_at.saturating_sub(60 * 24 * 60 * 60),
                expires_at: received_at + 60 * 24 * 60 * 60,
                revoked_at: None,
            }],
            operators: vec![TrustedOperatorKey {
                operator_id: operator_id.clone(),
                campaign_id: "pilot-2026".to_string(),
                key_id: operator_key_id,
                public_key: URL_SAFE_NO_PAD.encode(operator_public_key),
                valid_from: received_at.saturating_sub(60 * 24 * 60 * 60),
                expires_at: received_at + 60 * 24 * 60 * 60,
                revoked_at: None,
            }],
        };
        (policy, bundle)
    }

    fn result_payload(bundle: &SignedRegionalResultBundle) -> RegionalResultPayload {
        decode_canonical_payload(&bundle.payload, MAX_BUNDLE_BYTES)
            .unwrap()
            .0
    }

    fn resign_result(
        bundle: &mut SignedRegionalResultBundle,
        payload: &RegionalResultPayload,
    ) {
        let seed = [73u8; 32];
        let key = Ed25519KeyPair::from_seed_unchecked(&seed).unwrap();
        let bytes = serde_json::to_vec(payload).unwrap();
        bundle.payload = URL_SAFE_NO_PAD.encode(&bytes);
        bundle.signature = URL_SAFE_NO_PAD.encode(
            key.sign(&signature_message(RESULT_SIGNATURE_DOMAIN, &bytes))
                .as_ref(),
        );
    }

    fn store_key() -> RegionalStoreKey {
        RegionalStoreKey::from_secret(&"regional-store-secret-".repeat(2)).unwrap()
    }

    fn change_manifest_id(bundle: &mut SignedRegionalResultBundle, manifest_id: &str) {
        let (mut task, _) =
            decode_canonical_payload::<TaskManifestPayload>(&bundle.task.payload, MAX_TASK_BYTES)
                .unwrap();
        task.manifest_id = manifest_id.to_string();
        let task_bytes = serde_json::to_vec(&task).unwrap();
        let project_key = Ed25519KeyPair::from_seed_unchecked(&[41u8; 32]).unwrap();
        bundle.task.payload = URL_SAFE_NO_PAD.encode(&task_bytes);
        bundle.task.signature = URL_SAFE_NO_PAD.encode(
            project_key
                .sign(&signature_message(TASK_SIGNATURE_DOMAIN, &task_bytes))
                .as_ref(),
        );
        let mut result = result_payload(bundle);
        result.manifest_id = manifest_id.to_string();
        result.task_payload_sha256 = sha256_hex(&task_bytes);
        resign_result(bundle, &result);
    }

    #[test]
    fn valid_signed_bundle_passes_offline_verification() {
        let now = 1_800_000_000;
        let (policy, bundle) = make_bundle(now);
        let verified = verify_regional_bundle(&bundle, &policy, now).unwrap();
        assert_eq!(verified.measurement_count, 1);
        assert_eq!(verified.operator_id, "9".repeat(64));
    }

    #[test]
    fn task_and_operator_signature_tampering_is_rejected() {
        let now = 1_800_000_000;
        let (policy, mut bundle) = make_bundle(now);
        let replacement = if bundle.signature.starts_with('A') { "B" } else { "A" };
        bundle.signature.replace_range(0..1, replacement);
        assert!(verify_regional_bundle(&bundle, &policy, now).is_err());

        let (policy, mut bundle) = make_bundle(now);
        let replacement = if bundle.task.signature.starts_with('A') { "B" } else { "A" };
        bundle.task.signature.replace_range(0..1, replacement);
        assert!(verify_regional_bundle(&bundle, &policy, now).is_err());
    }

    #[test]
    fn expired_task_and_revoked_operator_are_rejected() {
        let now = 1_800_000_000;
        let (policy, bundle) = make_bundle(now);
        assert!(verify_regional_bundle(&bundle, &policy, now + 10_000).is_err());

        let (mut policy, bundle) = make_bundle(now);
        policy.operators[0].revoked_at = Some(now - 1);
        assert!(verify_regional_bundle(&bundle, &policy, now).is_err());
    }

    #[test]
    fn task_target_and_profile_allowlists_are_enforced() {
        let now = 1_800_000_000;
        let (mut policy, bundle) = make_bundle(now);
        policy.approved_target_ids.clear();
        assert!(verify_regional_bundle(&bundle, &policy, now).is_err());

        let (mut policy, bundle) = make_bundle(now);
        policy.approved_test_profile_ids.clear();
        assert!(verify_regional_bundle(&bundle, &policy, now).is_err());
    }

    #[test]
    fn candidate_identity_and_measurement_metadata_are_enforced() {
        let now = 1_800_000_000;
        let (policy, mut bundle) = make_bundle(now);
        let mut payload = result_payload(&bundle);
        payload.measurements[0].candidate_id = "1".repeat(64);
        resign_result(&mut bundle, &payload);
        assert!(verify_regional_bundle(&bundle, &policy, now).is_err());

        let (policy, mut bundle) = make_bundle(now);
        let mut payload = result_payload(&bundle);
        payload.measurements[0].vantage.country_code = Some("Netherlands".to_string());
        resign_result(&mut bundle, &payload);
        assert!(verify_regional_bundle(&bundle, &policy, now).is_err());
    }

    #[test]
    fn invalid_ip_family_and_duplicate_record_ids_are_rejected() {
        let now = 1_800_000_000;
        let (policy, mut bundle) = make_bundle(now);
        let mut payload = result_payload(&bundle);
        payload.measurements[0].ip_family = "dual".to_string();
        resign_result(&mut bundle, &payload);
        assert!(verify_regional_bundle(&bundle, &policy, now).is_err());

        let (policy, mut bundle) = make_bundle(now);
        let mut payload = result_payload(&bundle);
        let mut duplicate = payload.measurements[0].clone();
        duplicate.candidate_id = "1".repeat(64);
        payload.measurements.push(duplicate);
        resign_result(&mut bundle, &payload);
        assert!(verify_regional_bundle(&bundle, &policy, now).is_err());

        let (policy, mut bundle) = make_bundle(now);
        let mut payload = result_payload(&bundle);
        let mut duplicate = payload.measurements[0].clone();
        duplicate.candidate_id = "1".repeat(64);
        duplicate.record_id = "2".repeat(64);
        payload.measurements.push(duplicate);
        resign_result(&mut bundle, &payload);
        assert!(verify_regional_bundle(&bundle, &policy, now).is_err());
    }

    #[test]
    fn canonical_payload_and_size_limits_are_enforced() {
        let now = 1_800_000_000;
        let (policy, mut bundle) = make_bundle(now);
        let bytes = URL_SAFE_NO_PAD.decode(&bundle.payload).unwrap();
        let mut noncanonical = bytes;
        noncanonical.push(b' ');
        bundle.payload = URL_SAFE_NO_PAD.encode(&noncanonical);
        assert!(verify_regional_bundle(&bundle, &policy, now).is_err());

        let (_, mut oversized) = make_bundle(now);
        oversized.payload = "A".repeat(MAX_BUNDLE_BYTES + 1);
        assert!(verify_regional_bundle(&oversized, &policy, now).is_err());
    }

    #[test]
    fn store_accepts_a_verified_bundle_and_rejects_replay() {
        let now = 1_800_000_000;
        let (policy, bundle) = make_bundle(now);
        let path = temp_path("replay");
        let store = RegionalResultStore::new(&path, store_key());
        assert_eq!(store.append(bundle.clone(), &policy, now).unwrap(), 1);
        assert!(store.append(bundle, &policy, now).is_err());
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_file_name(format!(
            "{}.lock",
            path.file_name().unwrap().to_string_lossy()
        )));
    }

    #[test]
    fn one_use_nonce_cannot_be_reused_with_a_new_manifest_id() {
        let now = 1_800_000_000;
        let (policy, bundle) = make_bundle(now);
        let path = temp_path("nonce");
        let store = RegionalResultStore::new(&path, store_key());
        store.append(bundle.clone(), &policy, now).unwrap();

        let mut replay = bundle;
        change_manifest_id(&mut replay, &"8".repeat(64));
        assert!(store.append(replay, &policy, now).is_err());
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_file_name(format!(
            "{}.lock",
            path.file_name().unwrap().to_string_lossy()
        )));
    }

    #[test]
    fn project_and_operator_signing_keys_must_be_distinct() {
        let now = 1_800_000_000;
        let (mut policy, _) = make_bundle(now);
        policy.operators[0].key_id = policy.project_keys[0].key_id.clone();
        policy.operators[0].public_key = policy.project_keys[0].public_key.clone();
        assert!(validate_policy(&policy).is_err());
    }

    #[test]
    fn corrupt_store_is_rejected_without_mutation() {
        let now = 1_800_000_000;
        let (policy, bundle) = make_bundle(now);
        let path = temp_path("corrupt");
        fs::write(&path, "{not-json}\n").unwrap();
        let before = fs::read(&path).unwrap();
        let store = RegionalResultStore::new(&path, store_key());
        assert!(store.append(bundle, &policy, now).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_file_name(format!(
            "{}.lock",
            path.file_name().unwrap().to_string_lossy()
        )));
    }

    #[test]
    fn regional_store_keeps_its_own_thirty_day_window() {
        let now = 1_800_000_000;
        let old_received_at = now - REGIONAL_RETENTION_SECONDS - 1;
        let (_, old_bundle) = make_bundle(old_received_at);
        let (current_policy, current_bundle) = make_bundle(now);
        let path = temp_path("retention");
        let key = store_key();
        let store = RegionalResultStore::new(&path, key);
        let old_payload = StoredRegionalResult {
            schema_version: REGIONAL_SCHEMA_VERSION,
            received_at: old_received_at,
            bundle: old_bundle,
        };
        let bytes = serde_json::to_vec(&old_payload).unwrap();
        let envelope = StoredRegionalEnvelope {
            payload: URL_SAFE_NO_PAD.encode(&bytes),
            hmac_sha256: store.key.sign(&bytes),
        };
        let mut line = serde_json::to_vec(&envelope).unwrap();
        line.push(b'\n');
        fs::write(&path, line).unwrap();

        assert_eq!(store.append(current_bundle, &current_policy, now).unwrap(), 1);
        let contents = fs::read_to_string(&path).unwrap();
        assert_eq!(contents.lines().count(), 1);
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_file_name(format!(
            "{}.lock",
            path.file_name().unwrap().to_string_lossy()
        )));
    }

    #[test]
    fn regional_store_key_is_separate_and_requires_entropy() {
        assert!(RegionalStoreKey::from_secret("short").is_err());
        assert!(RegionalStoreKey::from_secret(&"x".repeat(32)).is_ok());
    }
}

use crate::observation_v2::{
    EvidenceKind, FailureCategory, ObservationOutcome, ObservationRecord, ObservationStage,
    TargetHealth,
};
use ring::digest::{SHA256, digest};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

pub const MODEL_VERSION: &str = "ml-intelligence-v2.6.0";
pub const FEATURE_SCHEMA_VERSION: u32 = 3;
pub const REPORT_SCHEMA_VERSION: u32 = 5;
pub const MIN_TRAIN_ROWS: usize = 80;
pub const MIN_CALIBRATION_ROWS: usize = 30;
pub const MIN_TEST_ROWS: usize = 40;
pub const MIN_SUBGROUP_ROWS: usize = 20;
const LOGISTIC_ITERATIONS: usize = 600;
const RIDGE_ITERATIONS: usize = 800;
const CLASSIFIER_L2: f64 = 0.02;
const REGRESSOR_L2: f64 = 0.03;
const NINE_MIB_BYTES: u64 = 9 * 1_048_576;
const STABILITY_MIN_DELAY_SECONDS: u64 = 25 * 60;
const STABILITY_MAX_DELAY_SECONDS: u64 = 24 * 60 * 60;
const STABILITY_FOLLOWUP_RUN_ID_SUFFIX: &str = "_stability_followup";

const PROTOCOLS: &[&str] = &[
    "vless",
    "vmess",
    "trojan",
    "shadowsocks",
    "hysteria",
    "hysteria2",
    "tuic",
    "socks",
    "http",
    "wireguard",
    "unknown",
];
const BACKENDS: &[&str] = &["sing_box", "xray", "fallback", "unknown"];
const TRANSPORTS: &[&str] = &[
    "tcp",
    "web_socket",
    "grpc",
    "xhttp",
    "http_upgrade",
    "http2",
    "quic",
    "wireguard",
    "other",
    "unknown",
];
const SECURITIES: &[&str] = &["none", "tls", "reality", "xtls", "other", "unknown"];
const PORT_BUCKETS: &[&str] = &["web", "alternate_service", "other", "unknown"];
const PROBE_PROFILES: &[&str] = &[
    "transport_tcp_connect",
    "transport_quic_handshake",
    "transport_wireguard_handshake",
    "http_handshake_204",
    "http_fallback_204",
    "light_precheck",
    "stability_1_mib",
    "sustained_stream_9_mib",
    "reconnect",
    "unknown",
];
const TARGET_PROFILES: &[&str] = &[
    "none",
    "http_handshake_primary",
    "http_handshake_fallback",
    "light_precheck_primary",
    "light_precheck_fallback",
    "transfer_stability_pool",
    "sustained_stream_target_pool",
    "unknown",
];

fn feature_specs() -> [(&'static str, &'static [&'static str]); 7] {
    [
        ("protocol", PROTOCOLS),
        ("backend", BACKENDS),
        ("transport", TRANSPORTS),
        ("security", SECURITIES),
        ("port_bucket", PORT_BUCKETS),
        ("probe_profile", PROBE_PROFILES),
        ("target_profile", TARGET_PROFILES),
    ]
}

fn enum_name<T: Serialize>(value: &T) -> Option<String> {
    serde_json::to_value(value)
        .ok()?
        .as_str()
        .map(str::to_string)
}

fn binary(value: bool) -> f64 {
    if value { 1.0 } else { 0.0 }
}

fn append_one_hot(value: Option<&str>, categories: &[&str], output: &mut Vec<f64>) {
    let selected = value
        .filter(|value| categories.contains(value))
        .unwrap_or("unknown");
    output.extend(
        categories
            .iter()
            .map(|category| binary(selected == *category)),
    );
}

fn feature_vector(record: &ObservationRecord) -> Vec<f64> {
    let mut output = Vec::new();
    append_one_hot(
        enum_name(&record.protocol).as_deref(),
        PROTOCOLS,
        &mut output,
    );
    append_one_hot(
        record.backend.as_ref().and_then(enum_name).as_deref(),
        BACKENDS,
        &mut output,
    );
    append_one_hot(
        record
            .transport_profile
            .as_ref()
            .and_then(enum_name)
            .as_deref(),
        TRANSPORTS,
        &mut output,
    );
    append_one_hot(
        record
            .security_profile
            .as_ref()
            .and_then(enum_name)
            .as_deref(),
        SECURITIES,
        &mut output,
    );
    append_one_hot(
        record.port_bucket.as_ref().and_then(enum_name).as_deref(),
        PORT_BUCKETS,
        &mut output,
    );
    append_one_hot(
        record.probe_profile.as_ref().and_then(enum_name).as_deref(),
        PROBE_PROFILES,
        &mut output,
    );
    append_one_hot(
        enum_name(&record.target_profile).as_deref(),
        TARGET_PROFILES,
        &mut output,
    );
    output.push(record.speed_prior_score.unwrap_or(0.5));
    output.push(binary(record.speed_prior_available.unwrap_or(false)));
    output
}

fn feature_names() -> Vec<String> {
    let mut names = feature_specs()
        .into_iter()
        .flat_map(|(name, categories)| {
            categories
                .iter()
                .map(move |category| format!("{name}={category}"))
        })
        .collect::<Vec<_>>();
    names.push("speed_prior_score".to_string());
    names.push("speed_prior_available".to_string());
    names
}

fn stability_feature_vector(record: &ObservationRecord, elapsed_seconds: u64) -> Vec<f64> {
    let mut features = feature_vector(record);
    let elapsed_minutes = elapsed_seconds as f64 / 60.0;
    features.push(elapsed_minutes.ln_1p() / (STABILITY_MAX_DELAY_SECONDS as f64 / 60.0).ln_1p());
    features
}

fn stability_feature_names() -> Vec<String> {
    let mut names = feature_names();
    names.push("elapsed_time_log_minutes_normalized".to_string());
    names
}

#[derive(Clone, Debug)]
struct Sample {
    candidate: String,
    endpoint: Option<String>,
    source: Option<String>,
    target: Option<String>,
    run_id: Option<String>,
    secondary_run_id: Option<String>,
    observed_at: u64,
    label_observed_at: u64,
    features: Vec<f64>,
    label: bool,
    protocol: String,
    backend: String,
    transport: String,
    country: Option<String>,
    region: Option<String>,
    asn: Option<String>,
    network_type: Option<String>,
    speed_prior_score: Option<f64>,
    speed_prior_available: Option<bool>,
}

#[derive(Clone, Debug)]
struct RegressionSample {
    candidate: String,
    endpoint: Option<String>,
    source: Option<String>,
    target: Option<String>,
    run_id: Option<String>,
    secondary_run_id: Option<String>,
    observed_at: u64,
    label_observed_at: u64,
    features: Vec<f64>,
    value: f64,
    target_log: f64,
    protocol: String,
    speed_prior_score: Option<f64>,
    speed_prior_available: Option<bool>,
}

trait GroupedRow: Clone {
    fn candidate(&self) -> &str;
    fn source(&self) -> Option<&str>;
    fn target(&self) -> Option<&str>;
    fn endpoint(&self) -> Option<&str>;
    fn run_id(&self) -> Option<&str>;
    fn secondary_run_id(&self) -> Option<&str>;
    fn observed_at(&self) -> u64;
    fn label_observed_at(&self) -> u64;
}

impl GroupedRow for Sample {
    fn candidate(&self) -> &str {
        &self.candidate
    }
    fn source(&self) -> Option<&str> {
        self.source.as_deref()
    }
    fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }
    fn endpoint(&self) -> Option<&str> {
        self.endpoint.as_deref()
    }
    fn run_id(&self) -> Option<&str> {
        self.run_id.as_deref()
    }
    fn secondary_run_id(&self) -> Option<&str> {
        self.secondary_run_id.as_deref()
    }
    fn observed_at(&self) -> u64 {
        self.observed_at
    }
    fn label_observed_at(&self) -> u64 {
        self.label_observed_at
    }
}

impl GroupedRow for RegressionSample {
    fn candidate(&self) -> &str {
        &self.candidate
    }
    fn source(&self) -> Option<&str> {
        self.source.as_deref()
    }
    fn target(&self) -> Option<&str> {
        self.target.as_deref()
    }
    fn endpoint(&self) -> Option<&str> {
        self.endpoint.as_deref()
    }
    fn run_id(&self) -> Option<&str> {
        self.run_id.as_deref()
    }
    fn secondary_run_id(&self) -> Option<&str> {
        self.secondary_run_id.as_deref()
    }
    fn observed_at(&self) -> u64 {
        self.observed_at
    }
    fn label_observed_at(&self) -> u64 {
        self.label_observed_at
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DatasetAudit {
    pub stage_records: usize,
    pub accepted_samples: usize,
    pub positive_samples: usize,
    pub negative_samples: usize,
    pub unique_candidates: usize,
    pub unique_sources: usize,
    pub unique_runs: usize,
    pub excluded: BTreeMap<String, usize>,
}

impl DatasetAudit {
    fn exclude(&mut self, reason: &str) {
        *self.excluded.entry(reason.to_string()).or_default() += 1;
    }

    fn finish(
        &mut self,
        candidates: &HashSet<String>,
        sources: &HashSet<String>,
        runs: &HashSet<String>,
    ) {
        self.accepted_samples = self.positive_samples + self.negative_samples;
        self.unique_candidates = candidates.len();
        self.unique_sources = sources.len();
        self.unique_runs = runs.len();
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SplitSummary {
    pub train_rows: usize,
    pub calibration_rows: usize,
    pub test_rows: usize,
    pub train_candidates: usize,
    pub calibration_candidates: usize,
    pub test_candidates: usize,
    pub candidate_groups_disjoint: bool,
    pub source_disjoint_test_rows: usize,
    pub source_overlapping_or_missing_test_rows: usize,
    pub target_disjoint_test_rows: usize,
    pub target_overlapping_or_missing_test_rows: usize,
    pub endpoint_disjoint_test_rows: usize,
    pub endpoint_overlapping_or_missing_test_rows: usize,
    pub cross_partition_run_rows_excluded: usize,
    #[serde(default)]
    pub label_maturity_rows_excluded: usize,
    pub run_groups_disjoint: bool,
    pub train_sources: usize,
    pub calibration_sources: usize,
    pub test_sources: usize,
    pub train_runs: usize,
    pub calibration_runs: usize,
    pub test_runs: usize,
    pub train_start: Option<u64>,
    pub train_end: Option<u64>,
    pub calibration_start: Option<u64>,
    pub calibration_end: Option<u64>,
    pub test_start: Option<u64>,
    pub test_end: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ReadinessDiagnostics {
    pub blocking_reasons: Vec<String>,
    pub observed: BTreeMap<String, usize>,
    pub minimums: BTreeMap<String, usize>,
    pub coverage: BTreeMap<String, usize>,
}

struct Split<T> {
    train: Vec<T>,
    calibration: Vec<T>,
    test: Vec<T>,
    source_disjoint_test: Vec<T>,
    target_disjoint_test: Vec<T>,
    endpoint_disjoint_test: Vec<T>,
    summary: SplitSummary,
}

fn unique_candidates<T: GroupedRow>(rows: &[T]) -> usize {
    rows.iter()
        .map(|row| row.candidate())
        .collect::<HashSet<_>>()
        .len()
}

fn unique_sources<T: GroupedRow>(rows: &[T]) -> usize {
    rows.iter()
        .filter_map(|row| row.source())
        .collect::<HashSet<_>>()
        .len()
}

fn workflow_run_group_id(run_id: &str) -> &str {
    run_id
        .strip_suffix(STABILITY_FOLLOWUP_RUN_ID_SUFFIX)
        .unwrap_or(run_id)
}

fn unique_runs<T: GroupedRow>(rows: &[T]) -> usize {
    rows.iter()
        .flat_map(|row| [row.run_id(), row.secondary_run_id()])
        .flatten()
        .map(workflow_run_group_id)
        .collect::<HashSet<_>>()
        .len()
}

fn time_bound<T: GroupedRow>(rows: &[T], percent: usize) -> Option<u64> {
    let mut times = rows.iter().map(|row| row.observed_at()).collect::<Vec<_>>();
    times.sort_unstable();
    times.dedup();
    if times.len() < 5 {
        return None;
    }
    let index = (times.len() - 1).saturating_mul(percent) / 100;
    times.get(index).copied()
}

fn latest_per_candidate<T: GroupedRow>(rows: Vec<T>) -> Vec<T> {
    let mut latest = HashMap::<String, T>::new();
    for row in rows {
        let candidate = row.candidate().to_string();
        let replace = latest.get(&candidate).is_none_or(|previous| {
            row.observed_at() > previous.observed_at()
                || (row.observed_at() == previous.observed_at()
                    && row.run_id().unwrap_or_default() > previous.run_id().unwrap_or_default())
        });
        if replace {
            latest.insert(candidate, row);
        }
    }
    let mut output = latest.into_values().collect::<Vec<_>>();
    output.sort_by(|left, right| left.candidate().cmp(right.candidate()));
    output
}

fn split_rows<T: GroupedRow>(rows: &[T]) -> Split<T> {
    let empty = || Split {
        train: Vec::new(),
        calibration: Vec::new(),
        test: Vec::new(),
        source_disjoint_test: Vec::new(),
        target_disjoint_test: Vec::new(),
        endpoint_disjoint_test: Vec::new(),
        summary: SplitSummary::default(),
    };
    let Some(train_cutoff) = time_bound(rows, 60) else {
        return empty();
    };
    let Some(calibration_cutoff) = time_bound(rows, 80) else {
        return empty();
    };
    if calibration_cutoff <= train_cutoff {
        return empty();
    }

    let mut first_seen = HashMap::<String, u64>::new();
    for row in rows {
        first_seen
            .entry(row.candidate().to_string())
            .and_modify(|time| *time = (*time).min(row.observed_at()))
            .or_insert(row.observed_at());
    }

    let mut train = Vec::new();
    let mut calibration = Vec::new();
    let mut test = Vec::new();
    for row in rows {
        let Some(first) = first_seen.get(row.candidate()).copied() else {
            continue;
        };
        if first <= train_cutoff && row.observed_at() <= train_cutoff {
            train.push(row.clone());
        } else if first > train_cutoff
            && first <= calibration_cutoff
            && row.observed_at() <= calibration_cutoff
        {
            calibration.push(row.clone());
        } else if first > calibration_cutoff && row.observed_at() > calibration_cutoff {
            test.push(row.clone());
        }
    }

    let mut run_partitions = HashMap::<String, HashSet<u8>>::new();
    for row in &train {
        for run in [row.run_id(), row.secondary_run_id()].into_iter().flatten() {
            run_partitions
                .entry(workflow_run_group_id(run).to_string())
                .or_default()
                .insert(0);
        }
    }
    for row in &calibration {
        for run in [row.run_id(), row.secondary_run_id()].into_iter().flatten() {
            run_partitions
                .entry(workflow_run_group_id(run).to_string())
                .or_default()
                .insert(1);
        }
    }
    for row in &test {
        for run in [row.run_id(), row.secondary_run_id()].into_iter().flatten() {
            run_partitions
                .entry(workflow_run_group_id(run).to_string())
                .or_default()
                .insert(2);
        }
    }
    let overlapping_runs = run_partitions
        .iter()
        .filter(|(_, partitions)| partitions.len() > 1)
        .map(|(run, _)| run.clone())
        .collect::<HashSet<_>>();
    let cross_partition_run_rows_excluded = train
        .iter()
        .chain(calibration.iter())
        .chain(test.iter())
        .filter(|row| {
            [row.run_id(), row.secondary_run_id()]
                .into_iter()
                .flatten()
                .any(|run| overlapping_runs.contains(workflow_run_group_id(run)))
        })
        .count();
    train.retain(|row| {
        [row.run_id(), row.secondary_run_id()]
            .into_iter()
            .flatten()
            .all(|run| !overlapping_runs.contains(workflow_run_group_id(run)))
    });
    calibration.retain(|row| {
        [row.run_id(), row.secondary_run_id()]
            .into_iter()
            .flatten()
            .all(|run| !overlapping_runs.contains(workflow_run_group_id(run)))
    });
    test.retain(|row| {
        [row.run_id(), row.secondary_run_id()]
            .into_iter()
            .flatten()
            .all(|run| !overlapping_runs.contains(workflow_run_group_id(run)))
    });

    let calibration_prediction_start = calibration.iter().map(|row| row.observed_at()).min();
    let test_prediction_start = test.iter().map(|row| row.observed_at()).min();
    let mut label_maturity_rows_excluded = 0;
    if let Some(prediction_start) = calibration_prediction_start {
        let before = train.len();
        train.retain(|row| row.label_observed_at() < prediction_start);
        label_maturity_rows_excluded += before.saturating_sub(train.len());
    }
    if let Some(prediction_start) = test_prediction_start {
        let before = calibration.len();
        calibration.retain(|row| row.label_observed_at() < prediction_start);
        label_maturity_rows_excluded += before.saturating_sub(calibration.len());
    }

    train = latest_per_candidate(train);
    calibration = latest_per_candidate(calibration);
    test = latest_per_candidate(test);

    let known_training_sources = train
        .iter()
        .chain(calibration.iter())
        .filter_map(|row| row.source())
        .collect::<HashSet<_>>();
    let source_disjoint_test = test
        .iter()
        .filter(|row| {
            row.source()
                .is_some_and(|source| !known_training_sources.contains(source))
        })
        .cloned()
        .collect::<Vec<_>>();
    let known_training_targets = train
        .iter()
        .chain(calibration.iter())
        .filter_map(|row| row.target())
        .collect::<HashSet<_>>();
    let target_disjoint_test = test
        .iter()
        .filter(|row| {
            row.target()
                .is_some_and(|target| !known_training_targets.contains(target))
        })
        .cloned()
        .collect::<Vec<_>>();
    let known_training_endpoints = train
        .iter()
        .chain(calibration.iter())
        .filter_map(|row| row.endpoint())
        .collect::<HashSet<_>>();
    let endpoint_disjoint_test = test
        .iter()
        .filter(|row| {
            row.endpoint()
                .is_some_and(|endpoint| !known_training_endpoints.contains(endpoint))
        })
        .cloned()
        .collect::<Vec<_>>();
    let train_candidate_ids = train
        .iter()
        .map(|row| row.candidate())
        .collect::<HashSet<_>>();
    let calibration_candidate_ids = calibration
        .iter()
        .map(|row| row.candidate())
        .collect::<HashSet<_>>();
    let test_candidate_ids = test
        .iter()
        .map(|row| row.candidate())
        .collect::<HashSet<_>>();
    let candidate_groups_disjoint = train_candidate_ids.is_disjoint(&calibration_candidate_ids)
        && train_candidate_ids.is_disjoint(&test_candidate_ids)
        && calibration_candidate_ids.is_disjoint(&test_candidate_ids);

    let summary = SplitSummary {
        train_rows: train.len(),
        calibration_rows: calibration.len(),
        test_rows: test.len(),
        train_candidates: unique_candidates(&train),
        calibration_candidates: unique_candidates(&calibration),
        test_candidates: unique_candidates(&test),
        candidate_groups_disjoint,
        source_disjoint_test_rows: source_disjoint_test.len(),
        source_overlapping_or_missing_test_rows: test
            .len()
            .saturating_sub(source_disjoint_test.len()),
        target_disjoint_test_rows: target_disjoint_test.len(),
        target_overlapping_or_missing_test_rows: test
            .len()
            .saturating_sub(target_disjoint_test.len()),
        endpoint_disjoint_test_rows: endpoint_disjoint_test.len(),
        endpoint_overlapping_or_missing_test_rows: test
            .len()
            .saturating_sub(endpoint_disjoint_test.len()),
        cross_partition_run_rows_excluded,
        label_maturity_rows_excluded,
        run_groups_disjoint: true,
        train_sources: unique_sources(&train),
        calibration_sources: unique_sources(&calibration),
        test_sources: unique_sources(&test),
        train_runs: unique_runs(&train),
        calibration_runs: unique_runs(&calibration),
        test_runs: unique_runs(&test),
        train_start: train.iter().map(|row| row.observed_at()).min(),
        train_end: train.iter().map(|row| row.observed_at()).max(),
        calibration_start: calibration.iter().map(|row| row.observed_at()).min(),
        calibration_end: calibration.iter().map(|row| row.observed_at()).max(),
        test_start: test.iter().map(|row| row.observed_at()).min(),
        test_end: test.iter().map(|row| row.observed_at()).max(),
    };
    Split {
        train,
        calibration,
        test,
        source_disjoint_test,
        target_disjoint_test,
        endpoint_disjoint_test,
        summary,
    }
}

fn is_local_rejection(category: FailureCategory) -> bool {
    matches!(
        category,
        FailureCategory::MalformedConfig
            | FailureCategory::UnsupportedProtocol
            | FailureCategory::ConsumerIncompatible
            | FailureCategory::SelectionPolicyRejected
    )
}

fn is_candidate_failure(category: FailureCategory) -> bool {
    matches!(
        category,
        FailureCategory::MalformedConfig
            | FailureCategory::UnsupportedProtocol
            | FailureCategory::ConsumerIncompatible
            | FailureCategory::SelectionPolicyRejected
            | FailureCategory::HardValidationFailed
            | FailureCategory::DnsFailure
            | FailureCategory::ConnectionRefused
            | FailureCategory::ConnectionTimeout
            | FailureCategory::ProxyConnection
            | FailureCategory::ProxyTimeout
            | FailureCategory::TlsFailure
            | FailureCategory::AuthenticationFailure
            | FailureCategory::ProtocolMismatch
            | FailureCategory::UpstreamBlocked
            | FailureCategory::ProxyReset
            | FailureCategory::MalformedResponse
            | FailureCategory::MeasurementIncomplete
    )
}

fn eligible_failure(record: &ObservationRecord) -> bool {
    let Some(category) = record.failure_category else {
        return false;
    };
    if !is_candidate_failure(category) || record.successes != 0 {
        return false;
    }
    if is_local_rejection(category) {
        return record.target_health == TargetHealth::NotEvaluated;
    }
    if category == FailureCategory::ConnectionRefused
        && record.stage == ObservationStage::TransportReachability
    {
        return record.target_health == TargetHealth::NotEvaluated;
    }
    record.target_health == TargetHealth::Healthy
}

fn classify_observation(record: &ObservationRecord) -> Result<bool, &'static str> {
    if record.evidence_kind != Some(EvidenceKind::DirectProbe) {
        return Err("non_direct_or_unspecified_evidence");
    }
    if record.attempt_index != 0 {
        return Err("attempt_level_rows_excluded_from_stage_labels");
    }
    match record.outcome {
        ObservationOutcome::Pass => {
            if record.successes == 0
                || record.failure_category.is_some()
                || !matches!(
                    record.target_health,
                    TargetHealth::Healthy | TargetHealth::NotEvaluated
                )
            {
                return Err("invalid_pass_semantics");
            }
            if record.stage == ObservationStage::SustainedStream9MiB
                && record
                    .bytes_transferred
                    .is_none_or(|bytes| bytes < NINE_MIB_BYTES)
            {
                return Err("incomplete_sustained_stream_pass");
            }
            Ok(true)
        }
        ObservationOutcome::Fail => {
            if eligible_failure(record) {
                Ok(false)
            } else {
                Err("ambiguous_or_non_candidate_failure")
            }
        }
        ObservationOutcome::NotTested => Err("not_tested"),
        ObservationOutcome::Unknown => Err("unknown"),
        ObservationOutcome::TargetUnavailable => Err("target_unavailable"),
    }
}

fn protocol_name(record: &ObservationRecord) -> String {
    enum_name(&record.protocol).unwrap_or_else(|| "unknown".to_string())
}

fn backend_name(record: &ObservationRecord) -> String {
    record
        .backend
        .as_ref()
        .and_then(enum_name)
        .unwrap_or_else(|| "unknown".to_string())
}

fn transport_name(record: &ObservationRecord) -> String {
    record
        .transport_profile
        .as_ref()
        .and_then(enum_name)
        .unwrap_or_else(|| "unknown".to_string())
}

fn build_classifier_samples(
    records: &[ObservationRecord],
    stage: ObservationStage,
    now: u64,
) -> (Vec<Sample>, DatasetAudit) {
    let mut samples = Vec::new();
    let mut audit = DatasetAudit::default();
    let mut candidates = HashSet::new();
    let mut sources = HashSet::new();
    let mut runs = HashSet::new();

    for record in records.iter().filter(|record| record.stage == stage) {
        audit.stage_records += 1;
        if record.observed_at > now {
            audit.exclude("future_timestamp");
            continue;
        }
        if record.run_id.is_none() {
            audit.exclude("missing_run_id_for_holdout");
            continue;
        }
        let label = match classify_observation(record) {
            Ok(label) => label,
            Err(reason) => {
                audit.exclude(reason);
                continue;
            }
        };
        candidates.insert(record.candidate_fingerprint.clone());
        if let Some(source) = &record.source_fingerprint {
            sources.insert(source.clone());
        }
        if let Some(run) = &record.run_id {
            runs.insert(run.clone());
        }
        if label {
            audit.positive_samples += 1;
        } else {
            audit.negative_samples += 1;
        }
        samples.push(Sample {
            candidate: record.candidate_fingerprint.clone(),
            endpoint: record.endpoint_fingerprint.clone(),
            source: record.source_fingerprint.clone(),
            target: record.target_fingerprint.clone(),
            run_id: record.run_id.clone(),
            secondary_run_id: None,
            observed_at: record.observed_at,
            label_observed_at: record.observed_at,
            features: feature_vector(record),
            label,
            protocol: protocol_name(record),
            backend: backend_name(record),
            transport: transport_name(record),
            country: record
                .probe_vantage
                .as_ref()
                .and_then(|vantage| vantage.country_code.clone()),
            region: record
                .probe_vantage
                .as_ref()
                .and_then(|vantage| vantage.region_code.clone()),
            asn: record
                .probe_vantage
                .as_ref()
                .and_then(|vantage| vantage.asn.clone()),
            network_type: record
                .probe_vantage
                .as_ref()
                .and_then(|vantage| vantage.network_type.as_ref())
                .and_then(enum_name),
            speed_prior_score: record.speed_prior_score,
            speed_prior_available: record.speed_prior_available,
        });
    }
    audit.finish(&candidates, &sources, &runs);
    (samples, audit)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClassificationMetrics {
    pub samples: usize,
    pub positives: usize,
    pub negatives: usize,
    pub brier_score: f64,
    pub log_loss: f64,
    pub expected_calibration_error: f64,
    pub accuracy: f64,
    pub precision: f64,
    pub recall: f64,
    pub f1: f64,
    pub precision_lower_95: f64,
    pub recall_lower_95: f64,
    pub precision_recall_auc: f64,
    pub precision_at_top_10_percent: f64,
    pub true_positive: usize,
    pub false_positive: usize,
    pub true_negative: usize,
    pub false_negative: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FeatureWeight {
    pub feature: String,
    pub weight: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlattCalibration {
    pub slope: f64,
    pub intercept: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClassifierModelArtifact {
    pub model_version: String,
    pub task: String,
    pub feature_schema_version: u32,
    pub feature_names: Vec<String>,
    pub weights: Vec<f64>,
    pub intercept: f64,
    pub calibration: PlattCalibration,
    pub training_rows: usize,
    pub training_positives: usize,
    pub training_negatives: usize,
    pub training_start: Option<u64>,
    pub training_end: Option<u64>,
    pub optimizer: String,
    pub l2: f64,
    pub dataset_fingerprint: String,
    pub top_feature_weights: Vec<FeatureWeight>,
    pub mode: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RankingUtilityMetrics {
    pub samples: usize,
    pub positives: usize,
    pub negatives: usize,
    pub precision_at_top_10_percent: f64,
    pub lift_at_top_10_percent: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubgroupMetrics {
    pub dimension: String,
    pub group: String,
    pub metrics: ClassificationMetrics,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClassifierTaskReport {
    pub task: String,
    pub stage: String,
    pub status: String,
    pub dataset: DatasetAudit,
    pub split: SplitSummary,
    pub readiness: ReadinessDiagnostics,
    pub model: Option<ClassifierModelArtifact>,
    pub holdout_metrics: Option<ClassificationMetrics>,
    pub global_prior_metrics: Option<ClassificationMetrics>,
    pub protocol_prior_metrics: Option<ClassificationMetrics>,
    pub source_prior_metrics: Option<ClassificationMetrics>,
    pub source_disjoint_holdout_metrics: Option<ClassificationMetrics>,
    pub target_disjoint_holdout_metrics: Option<ClassificationMetrics>,
    pub endpoint_disjoint_holdout_metrics: Option<ClassificationMetrics>,
    pub model_top_10_percent_metrics: Option<RankingUtilityMetrics>,
    pub speed_prior_top_10_percent_metrics: Option<RankingUtilityMetrics>,
    pub beats_speed_prior_at_top_10_percent: Option<bool>,
    pub subgroup_metrics: Vec<SubgroupMetrics>,
    pub beats_protocol_prior: Option<bool>,
    pub beats_source_prior: Option<bool>,
}

#[derive(Clone)]
struct LogisticModel {
    weights: Vec<f64>,
    intercept: f64,
}

impl LogisticModel {
    fn logit(&self, features: &[f64]) -> f64 {
        self.intercept + dot(&self.weights, features)
    }

    fn probability(&self, features: &[f64], calibration: &PlattCalibration) -> f64 {
        sigmoid(calibration.slope * self.logit(features) + calibration.intercept)
    }
}

fn dot(left: &[f64], right: &[f64]) -> f64 {
    left.iter().zip(right).map(|(a, b)| a * b).sum()
}

fn sigmoid(value: f64) -> f64 {
    if value >= 0.0 {
        1.0 / (1.0 + (-value).exp())
    } else {
        let exponential = value.exp();
        exponential / (1.0 + exponential)
    }
}

fn fit_logistic(samples: &[Sample]) -> LogisticModel {
    let feature_count = samples.first().map_or(0, |sample| sample.features.len());
    let positives = samples.iter().filter(|sample| sample.label).count();
    let negatives = samples.len().saturating_sub(positives);
    let mut model = LogisticModel {
        weights: vec![0.0; feature_count],
        intercept: ((positives as f64 + 1.0) / (negatives as f64 + 1.0)).ln(),
    };
    for _ in 0..LOGISTIC_ITERATIONS {
        let mut bias_gradient = 0.0;
        let mut gradients = vec![0.0; feature_count];
        for sample in samples {
            let error = sigmoid(model.logit(&sample.features)) - binary(sample.label);
            bias_gradient += error;
            for (index, value) in sample.features.iter().enumerate() {
                gradients[index] += error * value;
            }
        }
        let count = samples.len().max(1) as f64;
        model.intercept -= 0.08 * bias_gradient / count;
        for (weight, gradient) in model.weights.iter_mut().zip(gradients) {
            *weight -= 0.08 * (gradient / count + CLASSIFIER_L2 * *weight);
        }
    }
    model
}

fn fit_calibration(samples: &[Sample], model: &LogisticModel) -> PlattCalibration {
    let mut slope = 1.0_f64;
    let mut intercept = 0.0_f64;
    for _ in 0..500 {
        let mut slope_gradient = 0.0;
        let mut intercept_gradient = 0.0;
        for sample in samples {
            let logit = model.logit(&sample.features);
            let error = sigmoid(slope * logit + intercept) - binary(sample.label);
            slope_gradient += error * logit;
            intercept_gradient += error;
        }
        let count = samples.len().max(1) as f64;
        slope -= 0.02 * (slope_gradient / count + 0.001 * (slope - 1.0));
        slope = slope.clamp(0.0, 20.0);
        intercept -= 0.02 * intercept_gradient / count;
    }
    PlattCalibration { slope, intercept }
}

fn wilson_lower(successes: usize, total: usize) -> f64 {
    if total == 0 {
        return 0.0;
    }
    let z = 1.96_f64;
    let n = total as f64;
    let p = successes as f64 / n;
    let z2 = z * z;
    let center = p + z2 / (2.0 * n);
    let margin = z * ((p * (1.0 - p) / n) + z2 / (4.0 * n * n)).sqrt();
    ((center - margin) / (1.0 + z2 / n)).clamp(0.0, 1.0)
}

fn classification_metrics(labels: &[bool], probabilities: &[f64]) -> Option<ClassificationMetrics> {
    if labels.is_empty() || labels.len() != probabilities.len() {
        return None;
    }
    let positives = labels.iter().filter(|label| **label).count();
    let negatives = labels.len() - positives;
    if labels.len() < MIN_TEST_ROWS || positives < 10 || negatives < 10 {
        return None;
    }

    let mut brier = 0.0;
    let mut log_loss = 0.0;
    let mut true_positive = 0;
    let mut false_positive = 0;
    let mut true_negative = 0;
    let mut false_negative = 0;
    let mut bins = vec![(0.0, 0.0, 0_usize); 10];
    let mut ranked = Vec::with_capacity(labels.len());

    for (label, probability) in labels.iter().zip(probabilities) {
        let probability = probability.clamp(1e-12, 1.0 - 1e-12);
        let target = binary(*label);
        brier += (probability - target).powi(2);
        log_loss -= target * probability.ln() + (1.0 - target) * (1.0 - probability).ln();
        let predicted = probability >= 0.5;
        match (*label, predicted) {
            (true, true) => true_positive += 1,
            (false, true) => false_positive += 1,
            (false, false) => true_negative += 1,
            (true, false) => false_negative += 1,
        }
        let bin = ((probability * 10.0).floor() as usize).min(9);
        bins[bin].0 += probability;
        bins[bin].1 += target;
        bins[bin].2 += 1;
        ranked.push((probability, *label));
    }

    let precision = true_positive as f64 / (true_positive + false_positive).max(1) as f64;
    let recall = true_positive as f64 / positives as f64;
    let f1 = if precision + recall > 0.0 {
        2.0 * precision * recall / (precision + recall)
    } else {
        0.0
    };
    let expected_calibration_error = bins
        .iter()
        .filter(|(_, _, count)| *count > 0)
        .map(|(sum_probability, sum_label, count)| {
            (*count as f64 / labels.len() as f64)
                * (sum_probability / *count as f64 - sum_label / *count as f64).abs()
        })
        .sum();

    ranked.sort_by(|left, right| right.0.total_cmp(&left.0));
    let mut seen_positive = 0_usize;
    let mut precision_sum = 0.0;
    for (rank, (_, label)) in ranked.iter().enumerate() {
        if *label {
            seen_positive += 1;
            precision_sum += seen_positive as f64 / (rank + 1) as f64;
        }
    }
    let precision_recall_auc = precision_sum / positives as f64;
    let top_count = ((labels.len() as f64 * 0.10).ceil() as usize).max(1);
    let top_positive = ranked
        .iter()
        .take(top_count)
        .filter(|(_, label)| *label)
        .count();

    Some(ClassificationMetrics {
        samples: labels.len(),
        positives,
        negatives,
        brier_score: brier / labels.len() as f64,
        log_loss: log_loss / labels.len() as f64,
        expected_calibration_error,
        accuracy: (true_positive + true_negative) as f64 / labels.len() as f64,
        precision,
        recall,
        f1,
        precision_lower_95: wilson_lower(true_positive, true_positive + false_positive),
        recall_lower_95: wilson_lower(true_positive, positives),
        precision_recall_auc,
        precision_at_top_10_percent: top_positive as f64 / top_count as f64,
        true_positive,
        false_positive,
        true_negative,
        false_negative,
    })
}

fn global_prior(samples: &[Sample]) -> f64 {
    let positives = samples.iter().filter(|sample| sample.label).count();
    (positives as f64 + 1.0) / (samples.len() as f64 + 2.0)
}

fn protocol_priors(samples: &[Sample]) -> HashMap<String, f64> {
    let global = global_prior(samples);
    let mut counts = HashMap::<String, (usize, usize)>::new();
    for sample in samples {
        let entry = counts.entry(sample.protocol.clone()).or_default();
        entry.1 += 1;
        if sample.label {
            entry.0 += 1;
        }
    }
    counts
        .into_iter()
        .map(|(protocol, (positives, total))| {
            (
                protocol,
                (positives as f64 + 10.0 * global) / (total as f64 + 10.0),
            )
        })
        .collect()
}

fn model_probabilities(
    samples: &[Sample],
    model: &LogisticModel,
    calibration: &PlattCalibration,
) -> Vec<f64> {
    samples
        .iter()
        .map(|sample| model.probability(&sample.features, calibration))
        .collect()
}

fn baseline_probabilities(samples: &[Sample], train: &[Sample], by_protocol: bool) -> Vec<f64> {
    let global = global_prior(train);
    let protocol = protocol_priors(train);
    samples
        .iter()
        .map(|sample| {
            if by_protocol {
                protocol.get(&sample.protocol).copied().unwrap_or(global)
            } else {
                global
            }
        })
        .collect()
}

fn source_prior_probabilities(samples: &[Sample], train: &[Sample]) -> Vec<f64> {
    let global = global_prior(train);
    let mut counts = HashMap::<String, (usize, usize)>::new();
    for sample in train {
        let Some(source) = &sample.source else {
            continue;
        };
        let entry = counts.entry(source.clone()).or_default();
        entry.1 += 1;
        if sample.label {
            entry.0 += 1;
        }
    }
    let priors = counts
        .into_iter()
        .map(|(source, (positives, total))| {
            (
                source,
                (positives as f64 + 10.0 * global) / (total as f64 + 10.0),
            )
        })
        .collect::<HashMap<_, _>>();
    samples
        .iter()
        .map(|sample| {
            sample
                .source
                .as_ref()
                .and_then(|source| priors.get(source))
                .copied()
                .unwrap_or(global)
        })
        .collect()
}

fn top_feature_weights(weights: &[f64], names: &[String], limit: usize) -> Vec<FeatureWeight> {
    let mut values = weights
        .iter()
        .zip(names)
        .map(|(weight, name)| FeatureWeight {
            feature: name.clone(),
            weight: *weight,
        })
        .collect::<Vec<_>>();
    values.sort_by(|left, right| right.weight.abs().total_cmp(&left.weight.abs()));
    values.truncate(limit);
    values
}

fn subgroup_reports(samples: &[Sample], probabilities: &[f64]) -> Vec<SubgroupMetrics> {
    let mut groups = BTreeMap::<(String, String), Vec<usize>>::new();
    for (index, sample) in samples.iter().enumerate() {
        for (dimension, value) in [
            ("protocol", Some(sample.protocol.as_str())),
            ("backend", Some(sample.backend.as_str())),
            ("transport", Some(sample.transport.as_str())),
            ("country", sample.country.as_deref()),
            ("region", sample.region.as_deref()),
            ("asn", sample.asn.as_deref()),
            ("network_type", sample.network_type.as_deref()),
        ] {
            if let Some(value) = value {
                groups
                    .entry((dimension.to_string(), value.to_string()))
                    .or_default()
                    .push(index);
            }
        }
    }
    let mut output = Vec::new();
    for ((dimension, group), indices) in groups {
        if indices.len() < MIN_SUBGROUP_ROWS {
            continue;
        }
        let labels = indices
            .iter()
            .map(|index| samples[*index].label)
            .collect::<Vec<_>>();
        let probabilities = indices
            .iter()
            .map(|index| probabilities[*index])
            .collect::<Vec<_>>();
        if let Some(metrics) = classification_metrics(&labels, &probabilities) {
            output.push(SubgroupMetrics {
                dimension,
                group,
                metrics,
            });
        }
    }
    output
}

fn class_counts(samples: &[Sample]) -> (usize, usize) {
    let positives = samples.iter().filter(|sample| sample.label).count();
    (positives, samples.len().saturating_sub(positives))
}

fn ranking_utility_metrics(labels: &[bool], scores: &[f64]) -> Option<RankingUtilityMetrics> {
    if labels.is_empty() || labels.len() != scores.len() {
        return None;
    }
    let positives = labels.iter().filter(|label| **label).count();
    let negatives = labels.len().saturating_sub(positives);
    if labels.len() < MIN_TEST_ROWS || positives < 10 || negatives < 10 {
        return None;
    }
    let mut ranked = scores
        .iter()
        .zip(labels)
        .map(|(score, label)| (*score, *label))
        .collect::<Vec<_>>();
    ranked.sort_by(|left, right| right.0.total_cmp(&left.0));
    let top_count = ((ranked.len() as f64 * 0.10).ceil() as usize).max(1);
    let top_positive = ranked
        .iter()
        .take(top_count)
        .filter(|(_, label)| *label)
        .count();
    let precision_at_top_10_percent = top_positive as f64 / top_count as f64;
    let prevalence = positives as f64 / ranked.len() as f64;
    Some(RankingUtilityMetrics {
        samples: ranked.len(),
        positives,
        negatives,
        precision_at_top_10_percent,
        lift_at_top_10_percent: precision_at_top_10_percent / prevalence,
    })
}

fn stability_reconnect_label(record: &ObservationRecord) -> Result<bool, &'static str> {
    if record.evidence_kind != Some(EvidenceKind::DirectProbe) {
        return Err("non_direct_or_unspecified_evidence");
    }
    if record.attempt_index != 0 {
        return Err("attempt_level_rows_excluded_from_stability");
    }
    if record.run_id.is_none() {
        return Err("missing_reconnect_run_id");
    }
    if record.source_fingerprint.is_none() {
        return Err("missing_reconnect_source_identity");
    }
    if record.target_health != TargetHealth::Healthy {
        return Err("reconnect_target_not_healthy");
    }
    match record.outcome {
        ObservationOutcome::Pass => {
            if record.successes > 0 && record.failure_category.is_none() {
                Ok(true)
            } else {
                Err("invalid_reconnect_pass")
            }
        }
        ObservationOutcome::Fail => {
            let category = record.failure_category;
            let deterministic_reconnect_failure = category.is_some_and(|category| {
                matches!(
                    category,
                    FailureCategory::DnsFailure
                        | FailureCategory::ConnectionRefused
                        | FailureCategory::ConnectionTimeout
                        | FailureCategory::ProxyConnection
                        | FailureCategory::ProxyTimeout
                        | FailureCategory::TlsFailure
                        | FailureCategory::AuthenticationFailure
                        | FailureCategory::ProtocolMismatch
                        | FailureCategory::UpstreamBlocked
                        | FailureCategory::ProxyReset
                        | FailureCategory::MalformedResponse
                        | FailureCategory::HardValidationFailed
                )
            });
            if deterministic_reconnect_failure && eligible_failure(record) {
                Ok(false)
            } else {
                Err("ambiguous_or_non_candidate_reconnect_failure")
            }
        }
        ObservationOutcome::NotTested => Err("not_tested"),
        ObservationOutcome::Unknown => Err("unknown"),
        ObservationOutcome::TargetUnavailable => Err("target_unavailable"),
    }
}

fn valid_stability_base(record: &ObservationRecord) -> bool {
    record.stage == ObservationStage::SustainedStream9MiB
        && record.evidence_kind == Some(EvidenceKind::DirectProbe)
        && record.attempt_index == 0
        && record.run_id.is_some()
        && record.source_fingerprint.is_some()
        && record.outcome == ObservationOutcome::Pass
        && record.successes > 0
        && record.failure_category.is_none()
        && record.target_health == TargetHealth::Healthy
        && record
            .bytes_transferred
            .is_some_and(|bytes| bytes >= NINE_MIB_BYTES)
}

fn intervening_stability_disruption(
    records: &[ObservationRecord],
    base: &ObservationRecord,
    reconnect: &ObservationRecord,
) -> Option<&'static str> {
    records
        .iter()
        .filter(|record| {
            record.candidate_fingerprint == base.candidate_fingerprint
                && record.source_fingerprint == base.source_fingerprint
                && record.observed_at > base.observed_at
                && record.observed_at < reconnect.observed_at
                && record.evidence_kind == Some(EvidenceKind::DirectProbe)
                && record.attempt_index == 0
                && record.run_id.is_some()
        })
        .find_map(|record| match record.outcome {
            ObservationOutcome::Pass => None,
            ObservationOutcome::Fail if eligible_failure(record) => {
                Some("candidate_failed_before_reconnect")
            }
            ObservationOutcome::Fail => Some("ambiguous_intervening_failure"),
            ObservationOutcome::NotTested
            | ObservationOutcome::Unknown
            | ObservationOutcome::TargetUnavailable => Some("ambiguous_intervening_evidence"),
        })
}

fn build_stability_samples(records: &[ObservationRecord], now: u64) -> (Vec<Sample>, DatasetAudit) {
    let bases = records
        .iter()
        .filter(|record| valid_stability_base(record) && record.observed_at <= now)
        .collect::<Vec<_>>();
    let mut samples = Vec::new();
    let mut audit = DatasetAudit::default();
    let mut candidates = HashSet::new();
    let mut sources = HashSet::new();
    let mut runs = HashSet::new();

    for reconnect in records
        .iter()
        .filter(|record| record.stage == ObservationStage::Reconnect)
    {
        audit.stage_records += 1;
        if reconnect.observed_at > now {
            audit.exclude("future_timestamp");
            continue;
        }
        let label = match stability_reconnect_label(reconnect) {
            Ok(label) => label,
            Err(reason) => {
                audit.exclude(reason);
                continue;
            }
        };
        let source = reconnect.source_fingerprint.as_deref().unwrap_or_default();
        let base = bases
            .iter()
            .copied()
            .filter(|base| {
                base.candidate_fingerprint == reconnect.candidate_fingerprint
                    && base.source_fingerprint.as_deref() == Some(source)
                    && base.run_id.as_deref().map(workflow_run_group_id)
                        != reconnect.run_id.as_deref().map(workflow_run_group_id)
                    && reconnect.observed_at > base.observed_at
                    && (STABILITY_MIN_DELAY_SECONDS..=STABILITY_MAX_DELAY_SECONDS)
                        .contains(&(reconnect.observed_at - base.observed_at))
            })
            .max_by_key(|base| base.observed_at);
        let Some(base) = base else {
            audit.exclude("no_matching_cross_run_elapsed_window");
            continue;
        };
        if let Some(reason) = intervening_stability_disruption(records, base, reconnect) {
            audit.exclude(reason);
            continue;
        }

        candidates.insert(base.candidate_fingerprint.clone());
        sources.insert(source.to_string());
        runs.insert(workflow_run_group_id(base.run_id.as_deref().unwrap_or_default()).to_string());
        runs.insert(
            workflow_run_group_id(reconnect.run_id.as_deref().unwrap_or_default()).to_string(),
        );
        if label {
            audit.positive_samples += 1;
        } else {
            audit.negative_samples += 1;
        }
        let elapsed_seconds = reconnect.observed_at.saturating_sub(base.observed_at);
        samples.push(Sample {
            candidate: base.candidate_fingerprint.clone(),
            endpoint: base.endpoint_fingerprint.clone(),
            source: base.source_fingerprint.clone(),
            target: base.target_fingerprint.clone(),
            run_id: reconnect.run_id.clone(),
            secondary_run_id: base.run_id.clone(),
            observed_at: base.observed_at,
            label_observed_at: reconnect.observed_at,
            features: stability_feature_vector(base, elapsed_seconds),
            label,
            protocol: protocol_name(base),
            backend: backend_name(base),
            transport: transport_name(base),
            country: base
                .probe_vantage
                .as_ref()
                .and_then(|vantage| vantage.country_code.clone()),
            region: base
                .probe_vantage
                .as_ref()
                .and_then(|vantage| vantage.region_code.clone()),
            asn: base
                .probe_vantage
                .as_ref()
                .and_then(|vantage| vantage.asn.clone()),
            network_type: base
                .probe_vantage
                .as_ref()
                .and_then(|vantage| vantage.network_type.as_ref())
                .and_then(enum_name),
            speed_prior_score: base.speed_prior_score,
            speed_prior_available: base.speed_prior_available,
        });
    }
    audit.finish(&candidates, &sources, &runs);
    (samples, audit)
}

fn add_readiness_check(
    diagnostics: &mut ReadinessDiagnostics,
    name: &str,
    observed: usize,
    minimum: usize,
) {
    diagnostics.observed.insert(name.to_string(), observed);
    diagnostics.minimums.insert(name.to_string(), minimum);
    if observed < minimum {
        diagnostics.blocking_reasons.push(name.to_string());
    }
}

fn classifier_readiness(split: &Split<Sample>) -> ReadinessDiagnostics {
    let (train_positive, train_negative) = class_counts(&split.train);
    let (calibration_positive, calibration_negative) = class_counts(&split.calibration);
    let (test_positive, test_negative) = class_counts(&split.test);
    let mut readiness = ReadinessDiagnostics::default();

    add_readiness_check(
        &mut readiness,
        "candidate_groups_disjoint",
        usize::from(split.summary.candidate_groups_disjoint),
        1,
    );
    add_readiness_check(
        &mut readiness,
        "train_rows",
        split.train.len(),
        MIN_TRAIN_ROWS,
    );
    add_readiness_check(&mut readiness, "train_positive_samples", train_positive, 20);
    add_readiness_check(&mut readiness, "train_negative_samples", train_negative, 20);
    add_readiness_check(
        &mut readiness,
        "train_candidates",
        split.summary.train_candidates,
        30,
    );
    add_readiness_check(
        &mut readiness,
        "calibration_rows",
        split.summary.calibration_rows,
        MIN_CALIBRATION_ROWS,
    );
    add_readiness_check(
        &mut readiness,
        "calibration_positive_samples",
        calibration_positive,
        8,
    );
    add_readiness_check(
        &mut readiness,
        "calibration_negative_samples",
        calibration_negative,
        8,
    );
    add_readiness_check(
        &mut readiness,
        "calibration_candidates",
        split.summary.calibration_candidates,
        15,
    );
    add_readiness_check(
        &mut readiness,
        "test_rows",
        split.summary.test_rows,
        MIN_TEST_ROWS,
    );
    add_readiness_check(&mut readiness, "test_positive_samples", test_positive, 10);
    add_readiness_check(&mut readiness, "test_negative_samples", test_negative, 10);
    add_readiness_check(
        &mut readiness,
        "test_candidates",
        split.summary.test_candidates,
        20,
    );

    readiness.coverage.insert(
        "source_disjoint_test_rows".to_string(),
        split.summary.source_disjoint_test_rows,
    );
    readiness.coverage.insert(
        "target_disjoint_test_rows".to_string(),
        split.summary.target_disjoint_test_rows,
    );
    readiness.coverage.insert(
        "endpoint_disjoint_test_rows".to_string(),
        split.summary.endpoint_disjoint_test_rows,
    );
    readiness.coverage.insert(
        "cross_partition_run_rows_excluded".to_string(),
        split.summary.cross_partition_run_rows_excluded,
    );
    readiness.coverage.insert(
        "label_maturity_rows_excluded".to_string(),
        split.summary.label_maturity_rows_excluded,
    );
    readiness
}

fn classifier_report(
    records: &[ObservationRecord],
    stage: ObservationStage,
    task: &str,
    now: u64,
    dataset_fingerprint: &str,
) -> ClassifierTaskReport {
    let (samples, dataset) = build_classifier_samples(records, stage, now);
    classifier_report_from_samples(stage, task, samples, dataset, dataset_fingerprint)
}

fn stability_classifier_report(
    records: &[ObservationRecord],
    now: u64,
    dataset_fingerprint: &str,
) -> ClassifierTaskReport {
    let (samples, dataset) = build_stability_samples(records, now);
    classifier_report_from_samples(
        ObservationStage::Reconnect,
        "stability_usability_probability_at_observed_elapsed_time",
        samples,
        dataset,
        dataset_fingerprint,
    )
}

fn classifier_report_from_samples(
    stage: ObservationStage,
    task: &str,
    samples: Vec<Sample>,
    dataset: DatasetAudit,
    dataset_fingerprint: &str,
) -> ClassifierTaskReport {
    let split = split_rows(&samples);
    let split_summary = split.summary.clone();
    let readiness = classifier_readiness(&split);
    if !readiness.blocking_reasons.is_empty() {
        return ClassifierTaskReport {
            task: task.to_string(),
            stage: enum_name(&stage).unwrap_or_default(),
            status: "not_ready".to_string(),
            dataset,
            split: split_summary,
            readiness,
            model: None,
            holdout_metrics: None,
            global_prior_metrics: None,
            protocol_prior_metrics: None,
            source_prior_metrics: None,
            source_disjoint_holdout_metrics: None,
            target_disjoint_holdout_metrics: None,
            endpoint_disjoint_holdout_metrics: None,
            model_top_10_percent_metrics: None,
            speed_prior_top_10_percent_metrics: None,
            beats_speed_prior_at_top_10_percent: None,
            subgroup_metrics: Vec::new(),
            beats_protocol_prior: None,
            beats_source_prior: None,
        };
    }

    let model = fit_logistic(&split.train);
    let calibration = fit_calibration(&split.calibration, &model);
    let test_probabilities = model_probabilities(&split.test, &model, &calibration);
    let test_labels = split
        .test
        .iter()
        .map(|sample| sample.label)
        .collect::<Vec<_>>();
    let holdout_metrics = classification_metrics(&test_labels, &test_probabilities);
    let global_prior_metrics = classification_metrics(
        &test_labels,
        &baseline_probabilities(&split.test, &split.train, false),
    );
    let protocol_prior_metrics = classification_metrics(
        &test_labels,
        &baseline_probabilities(&split.test, &split.train, true),
    );
    let source_prior_metrics = classification_metrics(
        &test_labels,
        &source_prior_probabilities(&split.test, &split.train),
    );
    let source_probabilities =
        model_probabilities(&split.source_disjoint_test, &model, &calibration);
    let source_labels = split
        .source_disjoint_test
        .iter()
        .map(|sample| sample.label)
        .collect::<Vec<_>>();
    let source_disjoint_holdout_metrics =
        classification_metrics(&source_labels, &source_probabilities);
    let target_probabilities =
        model_probabilities(&split.target_disjoint_test, &model, &calibration);
    let target_labels = split
        .target_disjoint_test
        .iter()
        .map(|sample| sample.label)
        .collect::<Vec<_>>();
    let target_disjoint_holdout_metrics =
        classification_metrics(&target_labels, &target_probabilities);
    let endpoint_probabilities =
        model_probabilities(&split.endpoint_disjoint_test, &model, &calibration);
    let endpoint_labels = split
        .endpoint_disjoint_test
        .iter()
        .map(|sample| sample.label)
        .collect::<Vec<_>>();
    let endpoint_disjoint_holdout_metrics =
        classification_metrics(&endpoint_labels, &endpoint_probabilities);

    let matched_speed_prior = split
        .test
        .iter()
        .enumerate()
        .filter_map(|(index, sample)| {
            (sample.speed_prior_available == Some(true))
                .then_some(sample.speed_prior_score)
                .flatten()
                .map(|score| (sample.label, test_probabilities[index], score))
        })
        .collect::<Vec<_>>();
    let matched_labels = matched_speed_prior
        .iter()
        .map(|(label, _, _)| *label)
        .collect::<Vec<_>>();
    let matched_model_scores = matched_speed_prior
        .iter()
        .map(|(_, score, _)| *score)
        .collect::<Vec<_>>();
    let matched_speed_scores = matched_speed_prior
        .iter()
        .map(|(_, _, score)| *score)
        .collect::<Vec<_>>();
    let model_top_10_percent_metrics =
        ranking_utility_metrics(&matched_labels, &matched_model_scores);
    let speed_prior_top_10_percent_metrics =
        ranking_utility_metrics(&matched_labels, &matched_speed_scores);
    let beats_speed_prior_at_top_10_percent = model_top_10_percent_metrics
        .as_ref()
        .zip(speed_prior_top_10_percent_metrics.as_ref())
        .map(|(model, baseline)| {
            model.precision_at_top_10_percent > baseline.precision_at_top_10_percent
                && model.lift_at_top_10_percent > baseline.lift_at_top_10_percent
        });
    let subgroup_metrics = subgroup_reports(&split.test, &test_probabilities);
    let beats_protocol_prior = holdout_metrics
        .as_ref()
        .zip(protocol_prior_metrics.as_ref())
        .map(|(model, baseline)| {
            model.brier_score < baseline.brier_score && model.log_loss < baseline.log_loss
        });
    let beats_source_prior = holdout_metrics
        .as_ref()
        .zip(source_prior_metrics.as_ref())
        .map(|(model, baseline)| {
            model.brier_score < baseline.brier_score && model.log_loss < baseline.log_loss
        });
    let names = if task == "stability_usability_probability_at_observed_elapsed_time" {
        stability_feature_names()
    } else {
        feature_names()
    };
    let (train_positive, train_negative) = class_counts(&split.train);
    let model_artifact = ClassifierModelArtifact {
        model_version: MODEL_VERSION.to_string(),
        task: task.to_string(),
        feature_schema_version: FEATURE_SCHEMA_VERSION,
        feature_names: names.clone(),
        weights: model.weights.clone(),
        intercept: model.intercept,
        calibration,
        training_rows: split.train.len(),
        training_positives: train_positive,
        training_negatives: train_negative,
        training_start: split.summary.train_start,
        training_end: split.summary.train_end,
        optimizer: format!("batch_logistic_gradient_descent_{LOGISTIC_ITERATIONS}_iterations"),
        l2: CLASSIFIER_L2,
        dataset_fingerprint: dataset_fingerprint.to_string(),
        top_feature_weights: top_feature_weights(&model.weights, &names, 12),
        mode: "shadow_only".to_string(),
    };

    ClassifierTaskReport {
        task: task.to_string(),
        stage: enum_name(&stage).unwrap_or_default(),
        status: "shadow_ready".to_string(),
        dataset,
        split: split_summary,
        readiness,
        model: Some(model_artifact),
        holdout_metrics,
        global_prior_metrics,
        protocol_prior_metrics,
        source_prior_metrics,
        source_disjoint_holdout_metrics,
        target_disjoint_holdout_metrics,
        endpoint_disjoint_holdout_metrics,
        model_top_10_percent_metrics,
        speed_prior_top_10_percent_metrics,
        beats_speed_prior_at_top_10_percent,
        subgroup_metrics,
        beats_protocol_prior,
        beats_source_prior,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RegressionMetrics {
    pub samples: usize,
    pub mae: f64,
    pub rmse: f64,
    pub global_mean_baseline_mae: f64,
    pub global_mean_baseline_rmse: f64,
    pub protocol_mean_baseline_mae: f64,
    pub protocol_mean_baseline_rmse: f64,
    pub source_mean_baseline_mae: f64,
    pub source_mean_baseline_rmse: f64,
    pub model_top_10_percent_lift: Option<f64>,
    pub protocol_prior_top_10_percent_lift: Option<f64>,
    pub model_top_10_percent_lift_on_speed_prior_cohort: Option<f64>,
    pub speed_prior_top_10_percent_lift: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RegressorModelArtifact {
    pub model_version: String,
    pub task: String,
    pub target_transform: String,
    pub feature_schema_version: u32,
    pub feature_names: Vec<String>,
    pub weights: Vec<f64>,
    pub intercept: f64,
    pub training_rows: usize,
    pub training_start: Option<u64>,
    pub training_end: Option<u64>,
    pub optimizer: String,
    pub l2: f64,
    pub dataset_fingerprint: String,
    pub top_feature_weights: Vec<FeatureWeight>,
    pub mode: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RegressionTaskReport {
    pub task: String,
    pub status: String,
    pub dataset: DatasetAudit,
    pub split: SplitSummary,
    pub readiness: ReadinessDiagnostics,
    pub model: Option<RegressorModelArtifact>,
    pub holdout_metrics: Option<RegressionMetrics>,
    pub source_disjoint_holdout_rows: usize,
    pub target_disjoint_holdout_rows: usize,
    pub endpoint_disjoint_holdout_rows: usize,
    pub source_disjoint_holdout_metrics: Option<RegressionMetrics>,
    pub target_disjoint_holdout_metrics: Option<RegressionMetrics>,
    pub endpoint_disjoint_holdout_metrics: Option<RegressionMetrics>,
    pub beats_protocol_prior: Option<bool>,
    pub beats_source_prior: Option<bool>,
    pub beats_speed_prior_at_top_10_percent: Option<bool>,
}

#[derive(Clone)]
struct RidgeModel {
    weights: Vec<f64>,
    intercept: f64,
}

impl RidgeModel {
    fn predict_log(&self, features: &[f64]) -> f64 {
        self.intercept + dot(&self.weights, features)
    }
}

fn fit_ridge(samples: &[RegressionSample]) -> RidgeModel {
    let feature_count = samples.first().map_or(0, |sample| sample.features.len());
    let mean =
        samples.iter().map(|sample| sample.target_log).sum::<f64>() / samples.len().max(1) as f64;
    let mut model = RidgeModel {
        weights: vec![0.0; feature_count],
        intercept: mean,
    };
    for _ in 0..RIDGE_ITERATIONS {
        let mut bias_gradient = 0.0;
        let mut gradients = vec![0.0; feature_count];
        for sample in samples {
            let error = model.predict_log(&sample.features) - sample.target_log;
            bias_gradient += error;
            for (index, value) in sample.features.iter().enumerate() {
                gradients[index] += error * value;
            }
        }
        let count = samples.len().max(1) as f64;
        model.intercept -= 0.04 * bias_gradient / count;
        for (weight, gradient) in model.weights.iter_mut().zip(gradients) {
            *weight -= 0.04 * (gradient / count + REGRESSOR_L2 * *weight);
        }
    }
    model
}

fn build_regression_samples(
    records: &[ObservationRecord],
    metric: &str,
    now: u64,
) -> (Vec<RegressionSample>, DatasetAudit) {
    let mut samples = Vec::new();
    let mut audit = DatasetAudit::default();
    let mut candidates = HashSet::new();
    let mut sources = HashSet::new();
    let mut runs = HashSet::new();

    for record in records
        .iter()
        .filter(|record| record.stage == ObservationStage::SustainedStream9MiB)
    {
        audit.stage_records += 1;
        if record.observed_at > now {
            audit.exclude("future_timestamp");
            continue;
        }
        if record.run_id.is_none() {
            audit.exclude("missing_run_id_for_holdout");
            continue;
        }
        if record.evidence_kind != Some(EvidenceKind::DirectProbe) {
            audit.exclude("non_direct_or_unspecified_evidence");
            continue;
        }
        if record.attempt_index != 0 {
            audit.exclude("attempt_level_rows_excluded_from_regression");
            continue;
        }
        if record.outcome != ObservationOutcome::Pass
            || record.target_health != TargetHealth::Healthy
            || record.failure_category.is_some()
            || record
                .bytes_transferred
                .is_none_or(|bytes| bytes < NINE_MIB_BYTES)
        {
            audit.exclude("not_a_measured_usable_stream");
            continue;
        }
        let value = match metric {
            "throughput_kbps" => record
                .throughput_kbps
                .filter(|value| value.is_finite() && *value > 0.0),
            "median_latency_ms" => record
                .median_latency_ms
                .filter(|value| value.is_finite() && *value > 0.0),
            "jitter_ms" => record
                .jitter_ms
                .filter(|value| value.is_finite() && *value >= 0.0),
            _ => None,
        };
        let Some(value) = value else {
            audit.exclude("missing_or_invalid_measurement");
            continue;
        };
        candidates.insert(record.candidate_fingerprint.clone());
        if let Some(source) = &record.source_fingerprint {
            sources.insert(source.clone());
        }
        if let Some(run) = &record.run_id {
            runs.insert(run.clone());
        }
        audit.positive_samples += 1;
        samples.push(RegressionSample {
            candidate: record.candidate_fingerprint.clone(),
            endpoint: record.endpoint_fingerprint.clone(),
            source: record.source_fingerprint.clone(),
            target: record.target_fingerprint.clone(),
            run_id: record.run_id.clone(),
            secondary_run_id: None,
            observed_at: record.observed_at,
            label_observed_at: record.observed_at,
            features: feature_vector(record),
            value,
            target_log: value.ln_1p(),
            protocol: protocol_name(record),
            speed_prior_score: record.speed_prior_score,
            speed_prior_available: record.speed_prior_available,
        });
    }
    audit.finish(&candidates, &sources, &runs);
    (samples, audit)
}

fn regression_target_has_variance(split: &Split<RegressionSample>) -> bool {
    let mut values = split
        .train
        .iter()
        .chain(split.calibration.iter())
        .map(|sample| sample.value);
    let Some(first) = values.next() else {
        return false;
    };
    values.any(|value| (value - first).abs() > 1e-9 * first.abs().max(1.0))
}

fn regression_readiness(split: &Split<RegressionSample>) -> ReadinessDiagnostics {
    let training_rows = split.train.len() + split.calibration.len();
    let training_candidates = split.summary.train_candidates + split.summary.calibration_candidates;
    let mut readiness = ReadinessDiagnostics::default();

    add_readiness_check(
        &mut readiness,
        "target_variance",
        if regression_target_has_variance(split) {
            1
        } else {
            0
        },
        1,
    );
    add_readiness_check(
        &mut readiness,
        "training_rows",
        training_rows,
        MIN_TRAIN_ROWS,
    );
    add_readiness_check(
        &mut readiness,
        "training_candidates",
        training_candidates,
        30,
    );
    add_readiness_check(
        &mut readiness,
        "test_rows",
        split.summary.test_rows,
        MIN_TEST_ROWS,
    );
    add_readiness_check(
        &mut readiness,
        "test_candidates",
        split.summary.test_candidates,
        20,
    );
    add_readiness_check(
        &mut readiness,
        "candidate_groups_disjoint",
        usize::from(split.summary.candidate_groups_disjoint),
        1,
    );
    add_readiness_check(
        &mut readiness,
        "run_groups_disjoint",
        usize::from(split.summary.run_groups_disjoint),
        1,
    );

    readiness.coverage.insert(
        "source_disjoint_test_rows".to_string(),
        split.source_disjoint_test.len(),
    );
    readiness.coverage.insert(
        "target_disjoint_test_rows".to_string(),
        split.target_disjoint_test.len(),
    );
    readiness.coverage.insert(
        "endpoint_disjoint_test_rows".to_string(),
        split.endpoint_disjoint_test.len(),
    );
    readiness.coverage.insert(
        "cross_partition_run_rows_excluded".to_string(),
        split.summary.cross_partition_run_rows_excluded,
    );
    readiness.coverage.insert(
        "label_maturity_rows_excluded".to_string(),
        split.summary.label_maturity_rows_excluded,
    );
    readiness
}

fn mean(values: impl Iterator<Item = f64>) -> f64 {
    let collected = values.collect::<Vec<_>>();
    collected.iter().sum::<f64>() / collected.len().max(1) as f64
}

fn regression_metrics(
    samples: &[RegressionSample],
    model: &RidgeModel,
    training: &[RegressionSample],
    rank_high_is_good: bool,
) -> Option<RegressionMetrics> {
    if samples.is_empty() {
        return None;
    }
    let global_mean = mean(training.iter().map(|sample| sample.value));
    let mut protocol_means = HashMap::<String, (f64, usize)>::new();
    let mut source_means = HashMap::<String, (f64, usize)>::new();
    for sample in training {
        let entry = protocol_means.entry(sample.protocol.clone()).or_default();
        entry.0 += sample.value;
        entry.1 += 1;
        if let Some(source) = &sample.source {
            let entry = source_means.entry(source.clone()).or_default();
            entry.0 += sample.value;
            entry.1 += 1;
        }
    }
    let protocol_means = protocol_means
        .into_iter()
        .map(|(protocol, (sum, count))| (protocol, sum / count.max(1) as f64))
        .collect::<HashMap<_, _>>();
    let source_means = source_means
        .into_iter()
        .map(|(source, (sum, count))| (source, sum / count.max(1) as f64))
        .collect::<HashMap<_, _>>();

    let mut model_predictions = Vec::with_capacity(samples.len());
    let mut protocol_predictions = Vec::with_capacity(samples.len());
    let mut absolute_error = 0.0;
    let mut squared_error = 0.0;
    let mut global_absolute_error = 0.0;
    let mut global_squared_error = 0.0;
    let mut protocol_absolute_error = 0.0;
    let mut protocol_squared_error = 0.0;
    let mut source_absolute_error = 0.0;
    let mut source_squared_error = 0.0;
    for sample in samples {
        let predicted_log = model.predict_log(&sample.features).clamp(-20.0, 20.0);
        let predicted = predicted_log.exp_m1().max(0.0);
        let protocol_prediction = protocol_means
            .get(&sample.protocol)
            .copied()
            .unwrap_or(global_mean);
        let source_prediction = sample
            .source
            .as_ref()
            .and_then(|source| source_means.get(source))
            .copied()
            .unwrap_or(global_mean);
        let error = predicted - sample.value;
        let global_error = global_mean - sample.value;
        let protocol_error = protocol_prediction - sample.value;
        let source_error = source_prediction - sample.value;
        absolute_error += error.abs();
        squared_error += error.powi(2);
        global_absolute_error += global_error.abs();
        global_squared_error += global_error.powi(2);
        protocol_absolute_error += protocol_error.abs();
        protocol_squared_error += protocol_error.powi(2);
        source_absolute_error += source_error.abs();
        source_squared_error += source_error.powi(2);
        model_predictions.push((predicted, sample.value));
        protocol_predictions.push((protocol_prediction, sample.value));
    }
    let matched_model_predictions = samples
        .iter()
        .zip(&model_predictions)
        .filter_map(|(sample, prediction)| {
            (sample.speed_prior_available == Some(true)).then_some(*prediction)
        })
        .collect::<Vec<_>>();
    let speed_prior_predictions = samples
        .iter()
        .filter_map(|sample| {
            (sample.speed_prior_available == Some(true))
                .then_some(sample.speed_prior_score)
                .flatten()
                .map(|score| (score, sample.value))
        })
        .collect::<Vec<_>>();
    Some(RegressionMetrics {
        samples: samples.len(),
        mae: absolute_error / samples.len() as f64,
        rmse: (squared_error / samples.len() as f64).sqrt(),
        global_mean_baseline_mae: global_absolute_error / samples.len() as f64,
        global_mean_baseline_rmse: (global_squared_error / samples.len() as f64).sqrt(),
        protocol_mean_baseline_mae: protocol_absolute_error / samples.len() as f64,
        protocol_mean_baseline_rmse: (protocol_squared_error / samples.len() as f64).sqrt(),
        source_mean_baseline_mae: source_absolute_error / samples.len() as f64,
        source_mean_baseline_rmse: (source_squared_error / samples.len() as f64).sqrt(),
        model_top_10_percent_lift: if rank_high_is_good {
            top_group_mean(&model_predictions, true)
        } else {
            None
        },
        protocol_prior_top_10_percent_lift: if rank_high_is_good {
            top_group_mean(&protocol_predictions, true)
        } else {
            None
        },
        model_top_10_percent_lift_on_speed_prior_cohort: if rank_high_is_good
            && matched_model_predictions.len() >= MIN_TEST_ROWS
        {
            top_group_mean(&matched_model_predictions, true)
        } else {
            None
        },
        speed_prior_top_10_percent_lift: if rank_high_is_good
            && speed_prior_predictions.len() >= MIN_TEST_ROWS
        {
            top_group_mean(&speed_prior_predictions, true)
        } else {
            None
        },
    })
}

fn top_group_mean(values: &[(f64, f64)], high_is_good: bool) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    if high_is_good {
        sorted.sort_by(|left, right| right.0.total_cmp(&left.0));
    } else {
        sorted.sort_by(|left, right| left.0.total_cmp(&right.0));
    }
    let count = ((sorted.len() as f64 * 0.10).ceil() as usize).max(1);
    let top_mean = mean(sorted.iter().take(count).map(|(_, actual)| *actual));
    let overall_mean = mean(sorted.iter().map(|(_, actual)| *actual));
    (overall_mean > 0.0).then_some(top_mean / overall_mean)
}

fn regressor_report(
    records: &[ObservationRecord],
    metric: &str,
    now: u64,
    dataset_fingerprint: &str,
) -> RegressionTaskReport {
    let (samples, dataset) = build_regression_samples(records, metric, now);
    let split = split_rows(&samples);
    let split_summary = split.summary.clone();
    let readiness = regression_readiness(&split);
    if !readiness.blocking_reasons.is_empty() {
        return RegressionTaskReport {
            task: metric.to_string(),
            status: "not_ready".to_string(),
            dataset,
            split: split_summary,
            readiness,
            model: None,
            holdout_metrics: None,
            source_disjoint_holdout_rows: split.source_disjoint_test.len(),
            target_disjoint_holdout_rows: split.target_disjoint_test.len(),
            endpoint_disjoint_holdout_rows: split.endpoint_disjoint_test.len(),
            source_disjoint_holdout_metrics: None,
            target_disjoint_holdout_metrics: None,
            endpoint_disjoint_holdout_metrics: None,
            beats_protocol_prior: None,
            beats_source_prior: None,
            beats_speed_prior_at_top_10_percent: None,
        };
    }
    let training = split
        .train
        .iter()
        .chain(split.calibration.iter())
        .cloned()
        .collect::<Vec<_>>();
    let model = fit_ridge(&training);
    let metrics = regression_metrics(&split.test, &model, &training, metric == "throughput_kbps");
    let source_disjoint_holdout_metrics = regression_metrics(
        &split.source_disjoint_test,
        &model,
        &training,
        metric == "throughput_kbps",
    );
    let target_disjoint_holdout_metrics = regression_metrics(
        &split.target_disjoint_test,
        &model,
        &training,
        metric == "throughput_kbps",
    );
    let endpoint_disjoint_holdout_metrics = regression_metrics(
        &split.endpoint_disjoint_test,
        &model,
        &training,
        metric == "throughput_kbps",
    );
    let beats_protocol_prior = metrics.as_ref().map(|metrics| {
        metrics.mae < metrics.protocol_mean_baseline_mae
            && metrics.rmse < metrics.protocol_mean_baseline_rmse
    });
    let beats_source_prior = metrics.as_ref().map(|metrics| {
        metrics.mae < metrics.source_mean_baseline_mae
            && metrics.rmse < metrics.source_mean_baseline_rmse
    });
    let beats_speed_prior_at_top_10_percent = metrics.as_ref().and_then(|metrics| {
        metrics
            .model_top_10_percent_lift_on_speed_prior_cohort
            .zip(metrics.speed_prior_top_10_percent_lift)
            .map(|(model, baseline)| model > baseline)
    });
    let names = feature_names();
    let model_artifact = RegressorModelArtifact {
        model_version: MODEL_VERSION.to_string(),
        task: metric.to_string(),
        target_transform: "natural_log_1p".to_string(),
        feature_schema_version: FEATURE_SCHEMA_VERSION,
        feature_names: names.clone(),
        weights: model.weights.clone(),
        intercept: model.intercept,
        training_rows: training.len(),
        training_start: training.iter().map(|sample| sample.observed_at).min(),
        training_end: training.iter().map(|sample| sample.observed_at).max(),
        optimizer: format!("batch_ridge_gradient_descent_{RIDGE_ITERATIONS}_iterations"),
        l2: REGRESSOR_L2,
        dataset_fingerprint: dataset_fingerprint.to_string(),
        top_feature_weights: top_feature_weights(&model.weights, &names, 12),
        mode: "shadow_only".to_string(),
    };
    RegressionTaskReport {
        task: metric.to_string(),
        status: "shadow_ready".to_string(),
        dataset,
        split: split_summary,
        readiness,
        model: Some(model_artifact),
        holdout_metrics: metrics,
        source_disjoint_holdout_rows: split.source_disjoint_test.len(),
        target_disjoint_holdout_rows: split.target_disjoint_test.len(),
        endpoint_disjoint_holdout_rows: split.endpoint_disjoint_test.len(),
        source_disjoint_holdout_metrics,
        target_disjoint_holdout_metrics,
        endpoint_disjoint_holdout_metrics,
        beats_protocol_prior,
        beats_source_prior,
        beats_speed_prior_at_top_10_percent,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeferredTaskStatus {
    pub status: String,
    pub label_definition: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VantageCoverage {
    pub opt_in_records: usize,
    pub distinct_countries: usize,
    pub distinct_regions: usize,
    pub distinct_network_types: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EvaluationReport {
    pub report_schema_version: u32,
    pub model_version: String,
    pub feature_schema_version: u32,
    pub mode: String,
    pub input_status: String,
    pub phase4_acceptance_status: String,
    pub phase4_acceptance_blockers: Vec<String>,
    pub code_sha: Option<String>,
    pub created_at: u64,
    pub observation_records: usize,
    pub direct_probe_records: usize,
    pub non_direct_or_unspecified_records: usize,
    pub vantage_coverage: VantageCoverage,
    pub dataset_fingerprint: String,
    pub classifiers: Vec<ClassifierTaskReport>,
    pub regressors: Vec<RegressionTaskReport>,
    pub stability_classifier: ClassifierTaskReport,
    pub stability: DeferredTaskStatus,
    pub regional_model: DeferredTaskStatus,
    pub limitations: Vec<String>,
}

fn classifier_phase4_blockers(task: &ClassifierTaskReport) -> Vec<String> {
    let mut blockers = Vec::new();
    if task.status != "shadow_ready" {
        blockers.push(format!("{}:training_data_not_ready", task.task));
        return blockers;
    }
    let Some(holdout) = task.holdout_metrics.as_ref() else {
        blockers.push(format!("{}:holdout_metrics_missing", task.task));
        return blockers;
    };
    let Some(protocol_prior) = task.protocol_prior_metrics.as_ref() else {
        blockers.push(format!("{}:protocol_prior_missing", task.task));
        return blockers;
    };
    let Some(source_prior) = task.source_prior_metrics.as_ref() else {
        blockers.push(format!("{}:source_prior_missing", task.task));
        return blockers;
    };
    if task.beats_protocol_prior != Some(true) {
        blockers.push(format!("{}:protocol_prior_not_beaten", task.task));
    }
    if task.beats_source_prior != Some(true) {
        blockers.push(format!("{}:source_prior_not_beaten", task.task));
    }
    if holdout.precision_recall_auc <= protocol_prior.precision_recall_auc {
        blockers.push(format!("{}:protocol_prior_pr_auc_not_beaten", task.task));
    }
    if holdout.precision_recall_auc <= source_prior.precision_recall_auc {
        blockers.push(format!("{}:source_prior_pr_auc_not_beaten", task.task));
    }
    if holdout.true_positive == 0 || holdout.true_negative == 0 {
        blockers.push(format!(
            "{}:default_threshold_misses_a_holdout_class",
            task.task
        ));
    }
    if task.subgroup_metrics.is_empty() {
        blockers.push(format!("{}:subgroup_diagnostics_missing", task.task));
    }
    for (name, metrics) in [
        ("source", task.source_disjoint_holdout_metrics.as_ref()),
        ("target", task.target_disjoint_holdout_metrics.as_ref()),
        ("endpoint", task.endpoint_disjoint_holdout_metrics.as_ref()),
    ] {
        if metrics.map_or(0, |value| value.samples) < MIN_TEST_ROWS {
            blockers.push(format!(
                "{}:{}_disjoint_holdout_insufficient",
                task.task, name
            ));
        }
    }
    if task.task == "sustained_transfer_probability"
        && task.beats_speed_prior_at_top_10_percent != Some(true)
    {
        blockers.push(format!(
            "{}:speed_prior_top_10_percent_not_beaten",
            task.task
        ));
    }
    blockers
}

fn regressor_phase4_blockers(task: &RegressionTaskReport) -> Vec<String> {
    let mut blockers = Vec::new();
    if task.status != "shadow_ready" {
        blockers.push(format!("{}:training_data_not_ready", task.task));
        return blockers;
    }
    if task.holdout_metrics.is_none() {
        blockers.push(format!("{}:holdout_metrics_missing", task.task));
    }
    if task.beats_protocol_prior != Some(true) {
        blockers.push(format!("{}:protocol_prior_not_beaten", task.task));
    }
    if task.beats_source_prior != Some(true) {
        blockers.push(format!("{}:source_prior_not_beaten", task.task));
    }
    if task.task == "throughput_kbps" && task.beats_speed_prior_at_top_10_percent != Some(true) {
        blockers.push(format!(
            "{}:speed_prior_top_10_percent_not_beaten",
            task.task
        ));
    }
    for (name, rows) in [
        ("source", task.source_disjoint_holdout_rows),
        ("target", task.target_disjoint_holdout_rows),
        ("endpoint", task.endpoint_disjoint_holdout_rows),
    ] {
        if rows < MIN_TEST_ROWS {
            blockers.push(format!(
                "{}:{}_disjoint_holdout_insufficient",
                task.task, name
            ));
        }
    }
    blockers
}

fn dataset_fingerprint(records: &[ObservationRecord]) -> String {
    let mut identifiers = records
        .iter()
        .map(|record| record.observation_id.as_str())
        .collect::<Vec<_>>();
    identifiers.sort_unstable();
    let payload = identifiers.join("\n");
    digest(&SHA256, payload.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn vantage_coverage(records: &[ObservationRecord]) -> VantageCoverage {
    let mut countries = HashSet::new();
    let mut regions = HashSet::new();
    let mut network_types = HashSet::new();
    let mut opt_in_records = 0;
    for record in records {
        if let Some(vantage) = &record.probe_vantage {
            opt_in_records += 1;
            if let Some(value) = &vantage.country_code {
                countries.insert(value.clone());
            }
            if let Some(value) = &vantage.region_code {
                regions.insert(value.clone());
            }
            if let Some(value) = &vantage.network_type
                && let Some(value) = enum_name(value)
            {
                network_types.insert(value);
            }
        }
    }
    VantageCoverage {
        opt_in_records,
        distinct_countries: countries.len(),
        distinct_regions: regions.len(),
        distinct_network_types: network_types.len(),
    }
}

pub fn evaluate(
    records: &[ObservationRecord],
    now: u64,
    code_sha: Option<&str>,
) -> EvaluationReport {
    let fingerprint = dataset_fingerprint(records);
    let direct_probe_records = records
        .iter()
        .filter(|record| record.evidence_kind == Some(EvidenceKind::DirectProbe))
        .count();
    let non_direct_or_unspecified_records = records.len().saturating_sub(direct_probe_records);

    let classifiers = vec![
        classifier_report(
            records,
            ObservationStage::TransportReachability,
            "connectivity_probability",
            now,
            &fingerprint,
        ),
        classifier_report(
            records,
            ObservationStage::StrictValidation,
            "strict_usability_probability",
            now,
            &fingerprint,
        ),
        classifier_report(
            records,
            ObservationStage::SustainedStream9MiB,
            "sustained_transfer_probability",
            now,
            &fingerprint,
        ),
    ];
    let regressors = vec![
        regressor_report(records, "throughput_kbps", now, &fingerprint),
        regressor_report(records, "median_latency_ms", now, &fingerprint),
        regressor_report(records, "jitter_ms", now, &fingerprint),
    ];
    let stability_classifier = stability_classifier_report(records, now, &fingerprint);
    let stability_status = if stability_classifier.status == "shadow_ready" {
        "time_aware_labels_available_shadow_only"
    } else {
        "not_ready_waiting_for_cross_run_followups"
    };
    let stability_reason = format!(
        "The stability classifier uses direct same-candidate/same-source reconnect observations from a different run 25 minutes to 24 hours after a completed 9 MiB pass; actual elapsed time is included as a predictor and missed runs create no proxy labels; current eligible pairs: {}.",
        stability_classifier.dataset.accepted_samples
    );

    let mut phase4_acceptance_blockers = classifiers
        .iter()
        .flat_map(classifier_phase4_blockers)
        .collect::<Vec<_>>();
    phase4_acceptance_blockers.extend(regressors.iter().flat_map(regressor_phase4_blockers));
    phase4_acceptance_blockers.extend(classifier_phase4_blockers(&stability_classifier));
    let phase4_acceptance_status = if phase4_acceptance_blockers.is_empty() {
        "ready_for_formal_acceptance_review"
    } else {
        "not_accepted_model_or_evidence_gates"
    };

    EvaluationReport {
        report_schema_version: REPORT_SCHEMA_VERSION,
        model_version: MODEL_VERSION.to_string(),
        feature_schema_version: FEATURE_SCHEMA_VERSION,
        mode: "shadow_only".to_string(),
        input_status: "verified_records_supplied".to_string(),
        phase4_acceptance_status: phase4_acceptance_status.to_string(),
        phase4_acceptance_blockers,
        code_sha: code_sha.map(str::to_string),
        created_at: now,
        observation_records: records.len(),
        direct_probe_records,
        non_direct_or_unspecified_records,
        vantage_coverage: vantage_coverage(records),
        dataset_fingerprint: fingerprint,
        classifiers,
        regressors,
        stability_classifier,
        stability: DeferredTaskStatus {
            status: stability_status.to_string(),
            label_definition: "A direct reconnect pass/fail in a different run, 25 minutes to 24 hours after a completed direct 9 MiB stream pass for the same candidate and source, with actual elapsed time as a model feature and no intervening failure or ambiguous evidence.".to_string(),
            reason: stability_reason,
        },
        regional_model: DeferredTaskStatus {
            status: "deferred_insufficient_opt_in_coverage".to_string(),
            label_definition: "Predict usability only within a sufficiently sampled, independently held-out coarse region/network cohort.".to_string(),
            reason: "Vantage metadata is optional and is excluded from predictor features; train a regional model only after privacy review and adequate independent opt-in samples.".to_string(),
        },
        limitations: vec![
            "The legacy light-training dataset is success-only throughput history and is not imported as a classifier dataset.".to_string(),
            "Only signed Observation V2 records classified as direct probes are eligible; synthetic, derived, reused, unknown, not-tested, and target-unavailable evidence is excluded.".to_string(),
            "Candidate-group chronological holdouts are mandatory; source-disjoint metrics are reported separately where source fingerprints exist.".to_string(),
            "Historical speed-prior comparisons use the exact test candidates with confirmed candidate/family history; neutral fallback scores are never counted as history-backed comparisons.".to_string(),
            "Endpoint-disjoint holdouts use keyed HMAC endpoint-family fingerprints; raw hosts and proxy credentials are not stored.".to_string(),
            "Stability holdouts use the base stream timestamp as prediction time; train and calibration labels are excluded unless the delayed reconnect outcome was available before the next cohort's first prediction.".to_string(),
            "A stability label requires a direct reconnect in a different workflow run 25 minutes to 24 hours after the base stream pass; logical Stability sub-batches are normalized to their parent workflow for holdout grouping, and skipped or unavailable workflow runs create no proxy labels.".to_string(),
            "No model in this report changes candidate ranking, eligibility, quotas, validation, or publication.".to_string(),
            "A shadow-ready model is not accepted until repeated holdout windows demonstrate calibrated improvement over baselines without material subgroup regressions.".to_string(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MIN_TRAIN_ROWS, MODEL_VERSION, NINE_MIB_BYTES, evaluate, feature_names, feature_vector,
        workflow_run_group_id,
    };
    use crate::observation_v2::{
        Backend, EvidenceKind, FailureCategory, ObservationInput, ObservationKey,
        ObservationMetadata, ObservationOutcome, ObservationRecord, ObservationStage, ProbeProfile,
        TargetHealth, TargetProfile,
    };
    use std::collections::HashSet;

    #[allow(clippy::too_many_arguments)]
    fn make_record(
        key: &ObservationKey,
        index: usize,
        stage: ObservationStage,
        passed: bool,
        evidence_kind: EvidenceKind,
        now: u64,
        metric_value: Option<f64>,
    ) -> ObservationRecord {
        let high = index.is_multiple_of(2);
        let transport = if high { "ws" } else { "tcp" };
        let config = format!("vless://user@node-{index}.example:443?type={transport}&security=tls");
        let source = format!("source-{index}");
        let target = format!("https://target-{index}.example/check");
        let run = format!("run-{index}");
        let (target_health, target_profile, probe_profile, failure_category) = match stage {
            ObservationStage::TransportReachability => (
                TargetHealth::NotEvaluated,
                TargetProfile::None,
                Some(ProbeProfile::TransportTcpConnect),
                (!passed).then_some(FailureCategory::ConnectionRefused),
            ),
            ObservationStage::StrictValidation => (
                TargetHealth::Healthy,
                TargetProfile::HttpHandshakePrimary,
                Some(ProbeProfile::HttpHandshake204),
                (!passed).then_some(FailureCategory::HardValidationFailed),
            ),
            ObservationStage::SustainedStream9MiB => (
                TargetHealth::Healthy,
                TargetProfile::SustainedStreamTargetPool,
                Some(ProbeProfile::SustainedStream9MiB),
                (!passed).then_some(FailureCategory::MeasurementIncomplete),
            ),
            _ => unreachable!(),
        };
        let throughput = if stage == ObservationStage::SustainedStream9MiB && passed {
            metric_value.or(Some(if high { 18_000.0 } else { 4_000.0 }))
        } else {
            None
        };
        let latency = if stage == ObservationStage::SustainedStream9MiB && passed {
            Some(if high { 40.0 } else { 160.0 })
        } else {
            Some(50.0)
        };
        let jitter = if stage == ObservationStage::SustainedStream9MiB && passed {
            Some(if high { 2.0 } else { 18.0 })
        } else {
            None
        };
        key.create_record_with_metadata(
            ObservationInput {
                config: &config,
                source_identity: Some(&source),
                target_identity: Some(&target),
                pipeline_version: Some("2"),
                validator_version: Some("2.6.0"),
                model_version: None,
                target_version: None,
                probe_profile,
                run_id: Some(&run),
                observed_at: now + index as u64 * 60,
                attempt_index: 0,
                stage,
                outcome: if passed {
                    ObservationOutcome::Pass
                } else {
                    ObservationOutcome::Fail
                },
                target_profile,
                target_health,
                backend: Some(Backend::SingBox),
                failure_category,
                attempts: 1,
                successes: if passed { 1 } else { 0 },
                median_latency_ms: latency,
                jitter_ms: jitter,
                throughput_kbps: throughput,
                bytes_transferred: (stage == ObservationStage::SustainedStream9MiB && passed)
                    .then_some(NINE_MIB_BYTES),
                duration_ms: (stage == ObservationStage::SustainedStream9MiB && passed)
                    .then_some(3_000.0),
            },
            ObservationMetadata {
                evidence_kind: Some(evidence_kind),
                target_count: (target_health == TargetHealth::Healthy).then_some(2),
                target_success_count: (target_health == TargetHealth::Healthy).then_some(2),
                speed_prior_score: Some(if high { 0.8 } else { 0.2 }),
                speed_prior_available: Some(true),
                ..ObservationMetadata::default()
            },
        )
        .unwrap()
    }

    fn make_stability_record(
        key: &ObservationKey,
        index: usize,
        stage: ObservationStage,
        run_id: &str,
        observed_at: u64,
        passed: bool,
        failure_category: Option<FailureCategory>,
    ) -> ObservationRecord {
        let config = format!("vless://user@stable-node-{index}.example:443?type=tcp&security=tls");
        let source = format!("stable-source-{index}");
        let target = match stage {
            ObservationStage::SustainedStream9MiB => {
                format!("https://stable-stream-target-{index}.example/check")
            }
            ObservationStage::Reconnect => {
                format!("https://stable-reconnect-target-{index}.example/check")
            }
            ObservationStage::StrictValidation => {
                format!("https://stable-strict-target-{index}.example/check")
            }
            _ => unreachable!(),
        };
        let (probe_profile, target_profile, bytes_transferred, throughput_kbps, duration_ms) =
            match stage {
                ObservationStage::SustainedStream9MiB => (
                    ProbeProfile::SustainedStream9MiB,
                    TargetProfile::SustainedStreamTargetPool,
                    passed.then_some(NINE_MIB_BYTES),
                    passed.then_some(12_000.0),
                    passed.then_some(4_000.0),
                ),
                ObservationStage::Reconnect => (
                    ProbeProfile::Reconnect,
                    TargetProfile::SustainedStreamTargetPool,
                    None,
                    None,
                    None,
                ),
                ObservationStage::StrictValidation => (
                    ProbeProfile::HttpHandshake204,
                    TargetProfile::HttpHandshakePrimary,
                    None,
                    None,
                    None,
                ),
                _ => unreachable!(),
            };
        key.create_record_with_metadata(
            ObservationInput {
                config: &config,
                source_identity: Some(&source),
                target_identity: Some(&target),
                pipeline_version: Some("2"),
                validator_version: Some("2.6.0"),
                model_version: None,
                target_version: None,
                probe_profile: Some(probe_profile),
                run_id: Some(run_id),
                observed_at,
                attempt_index: 0,
                stage,
                outcome: if passed {
                    ObservationOutcome::Pass
                } else {
                    ObservationOutcome::Fail
                },
                target_profile,
                target_health: TargetHealth::Healthy,
                backend: Some(Backend::SingBox),
                failure_category: if passed { None } else { failure_category },
                attempts: 1,
                successes: if passed { 1 } else { 0 },
                median_latency_ms: Some(80.0),
                jitter_ms: Some(4.0),
                throughput_kbps,
                bytes_transferred,
                duration_ms,
            },
            ObservationMetadata {
                evidence_kind: Some(EvidenceKind::DirectProbe),
                target_count: Some(2),
                target_success_count: Some(2),
                speed_prior_score: Some(0.7),
                speed_prior_available: Some(true),
                ..ObservationMetadata::default()
            },
        )
        .unwrap()
    }

    #[allow(clippy::too_many_arguments)]
    fn make_outcome_record(
        key: &ObservationKey,
        index: usize,
        now: u64,
        outcome: ObservationOutcome,
        target_health: TargetHealth,
        failure_category: FailureCategory,
        target_count: Option<u32>,
        target_success_count: Option<u32>,
    ) -> ObservationRecord {
        let config = format!("vless://user@unknown-{index}.example:443?type=tcp");
        let source = format!("unknown-source-{index}");
        let target = format!("https://unknown-target-{index}.example/check");
        let run = format!("unknown-run-{index}");
        key.create_record_with_metadata(
            ObservationInput {
                config: &config,
                source_identity: Some(&source),
                target_identity: Some(&target),
                pipeline_version: Some("2"),
                validator_version: Some("2.6.0"),
                model_version: None,
                target_version: None,
                probe_profile: Some(ProbeProfile::TransportTcpConnect),
                run_id: Some(&run),
                observed_at: now,
                attempt_index: 0,
                stage: ObservationStage::TransportReachability,
                outcome,
                target_profile: TargetProfile::None,
                target_health,
                backend: Some(Backend::SingBox),
                failure_category: Some(failure_category),
                attempts: 1,
                successes: 0,
                median_latency_ms: None,
                jitter_ms: None,
                throughput_kbps: None,
                bytes_transferred: None,
                duration_ms: None,
            },
            ObservationMetadata {
                evidence_kind: Some(EvidenceKind::DirectProbe),
                target_count,
                target_success_count,
                ..ObservationMetadata::default()
            },
        )
        .unwrap()
    }

    fn test_key() -> ObservationKey {
        ObservationKey::from_secret(&"phase-four-unit-test-key".repeat(2)).unwrap()
    }

    fn classifier_records(
        key: &ObservationKey,
        stage: ObservationStage,
        count: usize,
        now: u64,
    ) -> Vec<ObservationRecord> {
        (0..count)
            .map(|index| {
                make_record(
                    key,
                    index,
                    stage,
                    index.is_multiple_of(2),
                    EvidenceKind::DirectProbe,
                    now,
                    None,
                )
            })
            .collect()
    }

    #[test]
    fn feature_contract_is_fixed_and_excludes_measurement_outcomes() {
        let key = test_key();
        let record = make_record(
            &key,
            0,
            ObservationStage::SustainedStream9MiB,
            true,
            EvidenceKind::DirectProbe,
            1_800_000_000,
            Some(10_000.0),
        );
        let features = feature_vector(&record);
        assert_eq!(features.len(), feature_names().len());
        assert_eq!(features.iter().filter(|value| **value == 1.0).count(), 8);
        assert_eq!(features.len(), 55);
        assert_eq!(features[features.len() - 2], 0.8);
        assert_eq!(features[features.len() - 1], 1.0);
        let transport_index = feature_names()
            .iter()
            .position(|name| name == "transport=web_socket")
            .unwrap();
        assert_eq!(features[transport_index], 1.0);
        let mut changed_outcome = record.clone();
        changed_outcome.outcome = ObservationOutcome::Fail;
        changed_outcome.throughput_kbps = Some(99_999.0);
        assert_eq!(features, feature_vector(&changed_outcome));
    }

    #[test]
    fn matched_speed_prior_metrics_require_minimum_sample_and_class_coverage() {
        let small_labels = (0_usize..20)
            .map(|index| index.is_multiple_of(2))
            .collect::<Vec<_>>();
        let small_scores = (0..20).map(|index| index as f64).collect::<Vec<_>>();
        assert!(super::ranking_utility_metrics(&small_labels, &small_scores).is_none());

        let balanced_labels = (0..super::MIN_TEST_ROWS)
            .map(|index| index.is_multiple_of(2))
            .collect::<Vec<_>>();
        let balanced_scores = (0..super::MIN_TEST_ROWS)
            .map(|index| index as f64)
            .collect::<Vec<_>>();
        assert!(super::ranking_utility_metrics(&balanced_labels, &balanced_scores).is_some());
    }

    #[test]
    fn classifiers_train_on_candidate_disjoint_chronological_holdouts() {
        let key = test_key();
        let now = 1_800_000_000;
        let mut records = Vec::new();
        for stage in [
            ObservationStage::TransportReachability,
            ObservationStage::StrictValidation,
            ObservationStage::SustainedStream9MiB,
        ] {
            records.extend(classifier_records(&key, stage, 300, now));
        }
        let report = evaluate(&records, now + 300 * 60, Some("test-sha"));
        assert_eq!(report.model_version, MODEL_VERSION);
        assert_eq!(report.mode, "shadow_only");
        assert_eq!(report.classifiers.len(), 3);
        for task in report.classifiers {
            assert_eq!(task.status, "shadow_ready");
            assert!(task.split.candidate_groups_disjoint);
            assert!(task.split.run_groups_disjoint);
            assert!(task.readiness.blocking_reasons.is_empty());
            assert_eq!(task.readiness.minimums["train_negative_samples"], 20);
            assert!(task.model.is_some());
            assert!(task.holdout_metrics.is_some());
            assert!(task.endpoint_disjoint_holdout_metrics.is_some());
            assert_eq!(
                task.speed_prior_top_10_percent_metrics
                    .as_ref()
                    .unwrap()
                    .samples,
                task.split.test_rows
            );
            assert_eq!(
                task.split.train_candidates
                    + task.split.calibration_candidates
                    + task.split.test_candidates,
                300
            );
        }
    }

    #[test]
    fn regressors_use_only_direct_measured_usable_streams() {
        let key = test_key();
        let now = 1_800_000_000;
        let records = (0..300)
            .map(|index| {
                make_record(
                    &key,
                    index,
                    ObservationStage::SustainedStream9MiB,
                    true,
                    EvidenceKind::DirectProbe,
                    now,
                    Some(if index.is_multiple_of(2) {
                        18_000.0
                    } else {
                        4_000.0
                    }),
                )
            })
            .collect::<Vec<_>>();
        let report = evaluate(&records, now + 300 * 60, None);
        let throughput = report
            .regressors
            .iter()
            .find(|task| task.task == "throughput_kbps")
            .unwrap();
        assert_eq!(throughput.status, "shadow_ready");
        assert!(throughput.readiness.blocking_reasons.is_empty());
        assert_eq!(
            throughput.readiness.minimums["training_rows"],
            MIN_TRAIN_ROWS
        );
        assert_eq!(throughput.dataset.accepted_samples, 300);
        assert!(throughput.holdout_metrics.as_ref().unwrap().mae.is_finite());
        assert!(
            throughput
                .holdout_metrics
                .as_ref()
                .unwrap()
                .speed_prior_top_10_percent_lift
                .is_some()
        );
        assert!(throughput.endpoint_disjoint_holdout_metrics.is_some());
    }

    #[test]
    fn zero_variance_regression_targets_are_not_training_ready() {
        let key = test_key();
        let now = 1_800_000_000;
        let mut records = (0..300)
            .map(|index| {
                make_record(
                    &key,
                    index,
                    ObservationStage::SustainedStream9MiB,
                    true,
                    EvidenceKind::DirectProbe,
                    now,
                    Some(if index.is_multiple_of(2) {
                        18_000.0
                    } else {
                        4_000.0
                    }),
                )
            })
            .collect::<Vec<_>>();
        for record in &mut records {
            record.jitter_ms = Some(0.0);
        }
        let report = evaluate(&records, now + 300 * 60, None);
        let jitter = report
            .regressors
            .iter()
            .find(|task| task.task == "jitter_ms")
            .unwrap();
        assert_eq!(jitter.status, "not_ready");
        assert!(
            jitter
                .readiness
                .blocking_reasons
                .contains(&"target_variance".to_string())
        );
        assert!(jitter.model.is_none());
    }

    #[test]
    fn stability_labels_require_a_delayed_reconnect_in_a_different_run() {
        let key = test_key();
        let now = 1_800_000_000;
        let base = make_stability_record(
            &key,
            1,
            ObservationStage::SustainedStream9MiB,
            "stable-base-run",
            now,
            true,
            None,
        );
        let reconnect = make_stability_record(
            &key,
            1,
            ObservationStage::Reconnect,
            "stable-followup-run",
            now + 30 * 60,
            true,
            None,
        );
        let (samples, audit) =
            super::build_stability_samples(&[base.clone(), reconnect.clone()], now + 30 * 60);
        assert_eq!(samples.len(), 1);
        assert!(samples[0].label);
        assert_eq!(samples[0].target, base.target_fingerprint);
        assert_ne!(samples[0].target, reconnect.target_fingerprint);
        assert_eq!(samples[0].run_id.as_deref(), Some("stable-followup-run"));
        assert_eq!(
            samples[0].secondary_run_id.as_deref(),
            Some("stable-base-run")
        );
        assert_eq!(audit.unique_runs, 2);

        let same_run = make_stability_record(
            &key,
            1,
            ObservationStage::Reconnect,
            "stable-base-run",
            now + 30 * 60,
            true,
            None,
        );
        let (same_run_samples, same_run_audit) =
            super::build_stability_samples(&[base, same_run], now + 30 * 60);
        assert!(same_run_samples.is_empty());
        assert_eq!(
            same_run_audit
                .excluded
                .get("no_matching_cross_run_elapsed_window"),
            Some(&1)
        );
    }

    #[test]
    fn stability_labels_accept_hourly_and_catchup_delays_and_encode_elapsed_time() {
        let key = test_key();
        let base_time = 1_800_000_000;
        let delays = [60 * 60, 2 * 60 * 60, 3 * 60 * 60, 25 * 60 * 60];
        let mut records = Vec::new();
        for (index, delay) in delays.into_iter().enumerate() {
            records.push(make_stability_record(
                &key,
                index + 20,
                ObservationStage::SustainedStream9MiB,
                &format!("hourly-base-run-{index}"),
                base_time + index as u64 * 60,
                true,
                None,
            ));
            records.push(make_stability_record(
                &key,
                index + 20,
                ObservationStage::Reconnect,
                &format!("hourly-reconnect-run-{index}"),
                base_time + index as u64 * 60 + delay,
                index != 1,
                (index == 1).then_some(FailureCategory::ConnectionTimeout),
            ));
        }

        let now = base_time + 25 * 60 * 60 + 10 * 60;
        let (samples, audit) = super::build_stability_samples(&records, now);
        assert_eq!(samples.len(), 3);
        assert_eq!(audit.accepted_samples, 3);
        assert_eq!(audit.positive_samples, 2);
        assert_eq!(audit.negative_samples, 1);
        assert_eq!(
            audit.excluded.get("no_matching_cross_run_elapsed_window"),
            Some(&1)
        );
        let elapsed_features = samples
            .iter()
            .map(|sample| *sample.features.last().unwrap())
            .collect::<Vec<_>>();
        assert!(elapsed_features.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(
            elapsed_features
                .iter()
                .all(|value| *value > 0.0 && *value <= 1.0)
        );
    }

    #[test]
    fn delayed_stability_holdouts_use_prediction_time_and_matured_labels() {
        let key = test_key();
        let base_time = 1_800_000_000;
        let mut records = Vec::new();
        for index in 0_usize..300 {
            let passed = index.is_multiple_of(2);
            records.push(make_stability_record(
                &key,
                index,
                ObservationStage::SustainedStream9MiB,
                &format!("stability-base-run-{index}"),
                base_time + index as u64 * 60,
                true,
                None,
            ));
            records.push(make_stability_record(
                &key,
                index,
                ObservationStage::Reconnect,
                &format!("stability-reconnect-run-{index}"),
                base_time + index as u64 * 60 + 30 * 60,
                passed,
                (!passed).then_some(FailureCategory::ConnectionTimeout),
            ));
        }

        let now = base_time + 299 * 60 + 30 * 60;
        let (samples, audit) = super::build_stability_samples(&records, now);
        assert_eq!(samples.len(), 300);
        assert_eq!(samples[0].observed_at, base_time);
        assert_eq!(samples[0].label_observed_at, base_time + 30 * 60);

        let split = super::split_rows(&samples);
        assert_eq!(split.summary.train_rows, 150);
        assert_eq!(split.summary.calibration_rows, 30);
        assert_eq!(split.summary.test_rows, 60);
        assert_eq!(split.summary.label_maturity_rows_excluded, 60);
        let calibration_start = split.summary.calibration_start.unwrap();
        let test_start = split.summary.test_start.unwrap();
        assert!(
            split
                .train
                .iter()
                .all(|sample| sample.label_observed_at < calibration_start)
        );
        assert!(
            split
                .calibration
                .iter()
                .all(|sample| sample.label_observed_at < test_start)
        );
        assert_eq!(audit.accepted_samples, 300);

        let report = super::evaluate(&records, now, None);
        assert_eq!(report.stability_classifier.status, "shadow_ready");
        assert_eq!(
            report
                .stability_classifier
                .split
                .label_maturity_rows_excluded,
            60
        );
    }

    #[test]
    fn stability_followup_batch_is_not_a_separate_workflow_run() {
        assert_eq!(
            workflow_run_group_id("51545140068_1_stability_followup"),
            "51545140068_1"
        );
        assert_eq!(workflow_run_group_id("51545140068_1"), "51545140068_1");
    }

    #[test]
    fn stability_reconnect_from_same_workflow_is_not_a_cross_run_label() {
        let key = test_key();
        let now = 1_800_000_000;
        let base = make_stability_record(
            &key,
            11,
            ObservationStage::SustainedStream9MiB,
            "51545140068_1",
            now,
            true,
            None,
        );
        let reconnect = make_stability_record(
            &key,
            11,
            ObservationStage::Reconnect,
            "51545140068_1_stability_followup",
            now + 30 * 60,
            true,
            None,
        );
        let (samples, audit) = super::build_stability_samples(&[base, reconnect], now + 30 * 60);
        assert!(samples.is_empty());
        assert_eq!(
            audit.excluded.get("no_matching_cross_run_elapsed_window"),
            Some(&1)
        );
        assert_eq!(audit.unique_runs, 0);
    }

    #[test]
    fn stability_workflow_groups_do_not_leak_across_holdout_partitions() {
        let key = test_key();
        let base_time = 1_800_000_000;
        let mut records = Vec::new();
        for index in 0_usize..10 {
            let base_run = if index == 9 {
                "shared-workflow".to_string()
            } else {
                format!("stability-base-{index}")
            };
            let reconnect_run = if index == 0 {
                "shared-workflow_stability_followup".to_string()
            } else {
                format!("stability-reconnect-{index}_stability_followup")
            };
            records.push(make_stability_record(
                &key,
                index + 400,
                ObservationStage::SustainedStream9MiB,
                &base_run,
                base_time + index as u64 * 60 * 60,
                true,
                None,
            ));
            records.push(make_stability_record(
                &key,
                index + 400,
                ObservationStage::Reconnect,
                &reconnect_run,
                base_time + index as u64 * 60 * 60 + 30 * 60,
                true,
                None,
            ));
        }

        let now = base_time + 9 * 60 * 60 + 30 * 60;
        let (samples, _) = super::build_stability_samples(&records, now);
        assert_eq!(samples.len(), 10);

        let split = super::split_rows(&samples);
        assert_eq!(split.summary.cross_partition_run_rows_excluded, 2);

        let run_ids = |rows: &[super::Sample]| {
            rows.iter()
                .flat_map(|sample| [sample.run_id.as_deref(), sample.secondary_run_id.as_deref()])
                .flatten()
                .map(|run| super::workflow_run_group_id(run).to_string())
                .collect::<HashSet<_>>()
        };
        let train_runs = run_ids(&split.train);
        let calibration_runs = run_ids(&split.calibration);
        let test_runs = run_ids(&split.test);
        assert!(train_runs.is_disjoint(&calibration_runs));
        assert!(train_runs.is_disjoint(&test_runs));
        assert!(calibration_runs.is_disjoint(&test_runs));
    }

    #[test]
    fn stability_failure_labels_require_healthy_target_and_no_intervening_failure() {
        let key = test_key();
        let now = 1_800_000_000;
        let base = make_stability_record(
            &key,
            2,
            ObservationStage::SustainedStream9MiB,
            "stability-base-run",
            now,
            true,
            None,
        );
        let reconnect_failure = make_stability_record(
            &key,
            2,
            ObservationStage::Reconnect,
            "stability-reconnect-run",
            now + 30 * 60,
            false,
            Some(FailureCategory::ConnectionTimeout),
        );
        let (failed_samples, _) =
            super::build_stability_samples(&[base.clone(), reconnect_failure], now + 30 * 60);
        assert_eq!(failed_samples.len(), 1);
        assert!(!failed_samples[0].label);

        let intervening_failure = make_stability_record(
            &key,
            2,
            ObservationStage::StrictValidation,
            "stability-intervening-run",
            now + 15 * 60,
            false,
            Some(FailureCategory::HardValidationFailed),
        );
        let reconnect_pass = make_stability_record(
            &key,
            2,
            ObservationStage::Reconnect,
            "stability-later-reconnect-run",
            now + 30 * 60,
            true,
            None,
        );
        let (interrupted_samples, interrupted_audit) = super::build_stability_samples(
            &[base, intervening_failure, reconnect_pass],
            now + 30 * 60,
        );
        assert!(interrupted_samples.is_empty());
        assert_eq!(
            interrupted_audit
                .excluded
                .get("candidate_failed_before_reconnect"),
            Some(&1)
        );
    }

    #[test]
    fn stability_reconnect_hard_validation_failures_are_negative_labels() {
        let key = test_key();
        let now = 1_800_000_000;
        let base = make_stability_record(
            &key,
            17,
            ObservationStage::SustainedStream9MiB,
            "hard-validation-base-run",
            now,
            true,
            None,
        );
        let reconnect = make_stability_record(
            &key,
            17,
            ObservationStage::Reconnect,
            "hard-validation-reconnect-run",
            now + 30 * 60,
            false,
            Some(FailureCategory::HardValidationFailed),
        );

        let (samples, audit) = super::build_stability_samples(&[base, reconnect], now + 30 * 60);
        assert_eq!(samples.len(), 1);
        assert!(!samples[0].label);
        assert_eq!(audit.negative_samples, 1);
        assert!(
            !audit
                .excluded
                .contains_key("ambiguous_or_non_candidate_reconnect_failure")
        );
    }

    #[test]
    fn non_direct_evidence_never_becomes_a_training_label() {
        let key = test_key();
        let now = 1_800_000_000;
        let direct = make_record(
            &key,
            0,
            ObservationStage::TransportReachability,
            true,
            EvidenceKind::DirectProbe,
            now,
            None,
        );
        let synthetic = make_record(
            &key,
            1,
            ObservationStage::TransportReachability,
            true,
            EvidenceKind::Synthetic,
            now,
            None,
        );
        let report = evaluate(&[direct, synthetic], now + 60, None);
        let task = &report.classifiers[0];
        assert_eq!(task.dataset.accepted_samples, 1);
        assert_eq!(
            task.dataset
                .excluded
                .get("non_direct_or_unspecified_evidence"),
            Some(&1)
        );
        assert_eq!(task.status, "not_ready");
        assert!(
            task.readiness
                .blocking_reasons
                .contains(&"train_rows".to_string())
        );
        assert_eq!(task.readiness.observed["train_rows"], 0);
        assert_eq!(task.readiness.minimums["train_rows"], MIN_TRAIN_ROWS);
    }

    #[test]
    fn unknown_and_target_unavailable_are_not_negative_labels() {
        let key = test_key();
        let now = 1_800_000_000;
        let unknown = make_outcome_record(
            &key,
            0,
            now,
            ObservationOutcome::Unknown,
            TargetHealth::Unknown,
            FailureCategory::MeasurementError,
            None,
            None,
        );
        let target_unavailable = make_outcome_record(
            &key,
            1,
            now + 1,
            ObservationOutcome::TargetUnavailable,
            TargetHealth::Unavailable,
            FailureCategory::TargetUnavailable,
            Some(2),
            Some(0),
        );
        let report = evaluate(&[unknown, target_unavailable], now + 60, None);
        let task = &report.classifiers[0];
        assert_eq!(task.dataset.accepted_samples, 0);
        assert_eq!(task.dataset.excluded.get("unknown"), Some(&1));
        assert_eq!(task.dataset.excluded.get("target_unavailable"), Some(&1));
    }

    #[test]
    fn shadow_models_do_not_claim_phase_four_acceptance() {
        let report = evaluate(&[], 1_800_000_000, None);
        assert_eq!(
            report.phase4_acceptance_status,
            "not_accepted_model_or_evidence_gates"
        );
        assert!(!report.phase4_acceptance_blockers.is_empty());
        assert_eq!(
            report.stability.status,
            "not_ready_waiting_for_cross_run_followups"
        );
        assert_eq!(report.stability_classifier.status, "not_ready");
        assert_eq!(
            report.stability_classifier.task,
            "stability_usability_probability_at_observed_elapsed_time"
        );
        assert_eq!(
            report.regional_model.status,
            "deferred_insufficient_opt_in_coverage"
        );
        assert!(
            report.classifiers[0]
                .readiness
                .blocking_reasons
                .contains(&"train_rows".to_string())
        );
        assert!(
            report.regressors[0]
                .readiness
                .blocking_reasons
                .contains(&"training_rows".to_string())
        );
    }
}

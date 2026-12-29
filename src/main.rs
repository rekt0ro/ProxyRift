use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use blake2::{Blake2b, Digest, digest::consts::U32};
use futures::stream::{self, StreamExt};
use percent_encoding::percent_decode_str;
use proxyrift::backend::backend_for_config;
use proxyrift::observation_v2::{
    Backend, EvidenceKind, FailureCategory, ObservationInput, ObservationMetadata,
    ObservationOutcome, ObservationRecord, ObservationStage, ObservationStore, ProbeProfile,
    ProbeVantage, SOURCE_DISCOVERY_CONFIG, TargetHealth, TargetProfile, VALIDATOR_VERSION,
};
use proxyrift::source_discovery::{
    CollectionOutcome, MAX_SOURCE_BYTES, content_fingerprint_changed,
    load_source_content_fingerprints, source_size_exceeds_limit,
};
use proxyrift::speed_ranking::SpeedRankingScores;
use proxyrift::validator::{
    CACHEFLY_SPEEDTEST_100MB_TARGET, GOOGLE_GENERATE_204_TARGET, PRIMARY_TARGET, ProxyMetrics,
    STRICT_THROUGHPUT_TARGET, TRUEFILESIZE_SPEEDTEST_100MB_TARGET, TargetHealthEvidence,
    WOBCOM_SPEEDTEST_100MB_TARGET, cheap_compatibility_rejection_context,
    cheap_compatibility_rejection_reason, config_label, endpoint, inspect_target_health,
    is_locally_supported_config, is_public_ip, resolve_public_tcp_host,
    target_unavailability_failure_category,
};
use quinn::crypto::rustls::QuicClientConfig;
use quinn::{ClientConfig, Endpoint};
use regex::Regex;
use reqwest::{Client, header::LOCATION};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde_json::Value;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};
use std::env;
use std::hash::Hash;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::fs;
use tokio::net::{TcpStream, UdpSocket};
use tokio::time::{Duration, Instant, timeout};
use url::Url;
use wireguard_sans_io::{
    Config as WireGuardConfig, EntropyError, EntropySource, Now as WireGuardNow, PresharedKey,
    PublicKey, Received, StaticSecret, Tunnel,
};

const DOWNLOAD_CONCURRENCY: usize = 8;

const TEST_CONNECTION_CONCURRENCY: usize = 128;

const MAX_TCP_ADDRESS_CONCURRENCY: usize = 8;
const MAX_QUIC_TARGET_CONCURRENCY: usize = 8;
const MAX_WIREGUARD_ADDRESS_CONCURRENCY: usize = 4;

const TCP_TIMEOUT_SECS: u64 = 3;
const MAX_BASE64_BYTES: usize = 8 * 1024 * 1024;
const MAX_SOURCE_REDIRECTS: usize = 2;

const MAX_COLLECTED_CONFIGS: usize = 30_000;
const MAX_MAIN_OBSERVATION_CANDIDATES: usize = 200;
const MAX_MAIN_OBSERVATION_RECORDS: usize = 1_500;
const MAX_CONFIGS_PER_SOURCE: usize = 2_000;
const MAX_SOURCE_CONFIG_CANDIDATES: usize = MAX_COLLECTED_CONFIGS * 2;
const MAX_STALE_PROBE_CONFIGS: usize = 5_000;
const MAX_ALL_CONFIGS: usize = 2000;
const MAX_ALL_PER_ENDPOINT: usize = 5;
const MAX_ALL_PER_HOST: usize = 10;
const MAX_ALL_PER_IP_NETWORK: usize = 40;
const HTTP_HANDSHAKE_TARGET: &str = proxyrift::validator::PRIMARY_TARGET;
const HTTP_HANDSHAKE_FALLBACK_TARGET: &str = proxyrift::validator::GOOGLE_GENERATE_204_TARGET;
const HTTP_HANDSHAKE_TIMEOUT_SECS: u64 = 3;
const HTTP_HANDSHAKE_MAX_LATENCY_MS: f64 = (HTTP_HANDSHAKE_TIMEOUT_SECS * 1000) as f64;
const HTTP_HANDSHAKE_WORKERS: usize = 64;
const HTTP_HANDSHAKE_BATCH_SIZE: usize = 1000;
const HTTP_HANDSHAKE_SETUP_FAILURE_LIMIT: usize = 128;
const SOURCE_RETRIES: usize = 2;
const SOURCE_RETRY_BASE_MS: u64 = 250;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum ProbeObfuscation {
    Salamander(String),
    XPlus(String),
}

impl ProbeObfuscation {
    fn key(&self) -> String {
        match self {
            Self::Salamander(password) => format!("salamander:{password}"),
            Self::XPlus(password) => format!("xplus:{password}"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TransportProbeResult {
    Pass(u64),
    Fail(FailureCategory),
    NotTested,
    Unknown(FailureCategory),
}

#[derive(Clone, Debug)]
struct RuntimeObservationEvent {
    config: String,
    source_identity: Option<String>,
    target_identity: Option<String>,
    stage: ObservationStage,
    outcome: ObservationOutcome,
    target_profile: TargetProfile,
    probe_profile: Option<ProbeProfile>,
    target_health: TargetHealth,
    backend: Option<Backend>,
    failure_category: Option<FailureCategory>,
    attempts: u32,
    successes: u32,
    median_latency_ms: Option<f64>,
    jitter_ms: Option<f64>,
    evidence_kind: Option<EvidenceKind>,
    target_count: Option<u32>,
    target_success_count: Option<u32>,
}

impl RuntimeObservationEvent {
    fn new(
        config: &str,
        sources: Option<&HashSet<String>>,
        stage: ObservationStage,
        outcome: ObservationOutcome,
        target_health: TargetHealth,
        failure_category: Option<FailureCategory>,
        evidence_kind: Option<EvidenceKind>,
    ) -> Self {
        let not_tested = outcome == ObservationOutcome::NotTested;
        Self {
            config: config.to_string(),
            source_identity: observation_source_identity(sources),
            target_identity: None,
            stage,
            outcome,
            target_profile: TargetProfile::None,
            probe_profile: None,
            target_health,
            backend: None,
            failure_category,
            attempts: if not_tested { 0 } else { 1 },
            successes: if outcome == ObservationOutcome::Pass {
                1
            } else {
                0
            },
            median_latency_ms: None,
            jitter_ms: None,
            evidence_kind: if not_tested
                || matches!(
                    stage,
                    ObservationStage::ProtocolCompatibility
                        | ObservationStage::CandidateEligibility
                ) {
                None
            } else {
                evidence_kind
            },
            target_count: None,
            target_success_count: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct HttpHandshakeObservation {
    outcome: ObservationOutcome,
    target_health: TargetHealth,
    failure_category: Option<FailureCategory>,
}

fn classify_http_handshake_observation(
    attempted: bool,
    passed: bool,
    hard_latency_failure: bool,
    target_health: &TargetHealthEvidence,
) -> HttpHandshakeObservation {
    if passed {
        return HttpHandshakeObservation {
            outcome: ObservationOutcome::Pass,
            target_health: TargetHealth::NotEvaluated,
            failure_category: None,
        };
    }
    if !attempted {
        return HttpHandshakeObservation {
            outcome: ObservationOutcome::NotTested,
            target_health: TargetHealth::NotEvaluated,
            failure_category: None,
        };
    }

    match target_health.health {
        TargetHealth::Unavailable => HttpHandshakeObservation {
            outcome: ObservationOutcome::TargetUnavailable,
            target_health: TargetHealth::Unavailable,
            failure_category: Some(target_unavailability_failure_category(target_health)),
        },
        TargetHealth::Healthy if hard_latency_failure => HttpHandshakeObservation {
            outcome: ObservationOutcome::Fail,
            target_health: TargetHealth::Healthy,
            failure_category: Some(FailureCategory::HardValidationFailed),
        },
        TargetHealth::Healthy => HttpHandshakeObservation {
            outcome: ObservationOutcome::Unknown,
            target_health: TargetHealth::Healthy,
            failure_category: Some(FailureCategory::MeasurementIncomplete),
        },
        TargetHealth::Unknown | TargetHealth::NotEvaluated => HttpHandshakeObservation {
            outcome: ObservationOutcome::Unknown,
            target_health: TargetHealth::Unknown,
            failure_category: Some(FailureCategory::MeasurementError),
        },
    }
}

fn http_candidate_is_eligible(config: &str, http_candidate_keys: &HashSet<String>) -> bool {
    http_candidate_keys.contains(&dedup_key(config))
}

fn not_tested_runtime_events(
    configs: &[String],
    source_map: &HashMap<String, HashSet<String>>,
    stage: ObservationStage,
) -> Vec<RuntimeObservationEvent> {
    configs
        .iter()
        .take(MAX_MAIN_OBSERVATION_CANDIDATES)
        .map(|config| {
            RuntimeObservationEvent::new(
                config,
                source_map.get(config),
                stage,
                ObservationOutcome::NotTested,
                TargetHealth::NotEvaluated,
                None,
                None,
            )
        })
        .collect()
}

fn append_http_handshake_not_tested_events(
    events: &mut Vec<RuntimeObservationEvent>,
    configs: &[String],
    http_candidate_keys: &HashSet<String>,
    source_map: &HashMap<String, HashSet<String>>,
) {
    for config in configs.iter().take(MAX_MAIN_OBSERVATION_CANDIDATES) {
        if !http_candidate_is_eligible(config, http_candidate_keys) {
            events.push(RuntimeObservationEvent::new(
                config,
                source_map.get(config),
                ObservationStage::HttpHandshake,
                ObservationOutcome::NotTested,
                TargetHealth::NotEvaluated,
                None,
                None,
            ));
        }
    }
}

fn append_light_downstream_not_tested_events(
    events: &mut Vec<RuntimeObservationEvent>,
    configs: &[String],
    compatibility_rejections: &HashMap<String, &'static str>,
    http_eligible_keys: &HashSet<String>,
    source_map: &HashMap<String, HashSet<String>>,
) {
    let mut rejected_configs = compatibility_rejections
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>();
    rejected_configs.sort_unstable();
    let mut seen = HashSet::new();
    for config in rejected_configs
        .into_iter()
        .chain(configs.iter().map(String::as_str))
    {
        let candidate_key = dedup_key(config);
        if !seen.insert(candidate_key.clone()) || http_eligible_keys.contains(&candidate_key) {
            continue;
        }
        for stage in [
            ObservationStage::LightConsumerCompatibility,
            ObservationStage::LightPrecheck,
            ObservationStage::StrictValidation,
            ObservationStage::Stability1MiB,
            ObservationStage::SustainedStream9MiB,
            ObservationStage::Reconnect,
            ObservationStage::PublicationEligibility,
        ] {
            events.push(RuntimeObservationEvent::new(
                config,
                source_map.get(config),
                stage,
                ObservationOutcome::NotTested,
                TargetHealth::NotEvaluated,
                None,
                None,
            ));
        }
        if events.len() >= MAX_MAIN_OBSERVATION_RECORDS {
            break;
        }
    }
}

fn observation_target_pool_identity(evidence: &TargetHealthEvidence) -> Option<String> {
    evidence.target_identity.map(|identity| {
        identity
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    })
}

fn attach_target_health_metadata(
    event: &mut RuntimeObservationEvent,
    evidence: &TargetHealthEvidence,
) {
    event.target_identity = observation_target_pool_identity(evidence);
    if evidence.target_count == 0 {
        return;
    }
    event.target_count = Some(u32::try_from(evidence.target_count).unwrap_or(u32::MAX));
    let successes = u32::try_from(evidence.target_success_count).unwrap_or(u32::MAX);
    if event.outcome != ObservationOutcome::Pass || successes > 0 {
        event.target_success_count = Some(successes);
    }
}

fn observation_backend_for_config(config: &str) -> Backend {
    match backend_for_config(config) {
        "xray" => Backend::Xray,
        "fallback" => Backend::Fallback,
        _ => Backend::SingBox,
    }
}

fn write_runtime_observations(events: Vec<RuntimeObservationEvent>) {
    write_runtime_observations_with_speed_ranking(events, None);
}

fn append_observation_batches<T>(
    batches: impl IntoIterator<Item = Vec<T>>,
    append: impl FnOnce(Vec<T>) -> Result<usize, String>,
) -> Result<usize, String> {
    let mut records = Vec::new();
    for mut batch in batches {
        records.append(&mut batch);
    }
    if records.is_empty() {
        return Ok(0);
    }
    append(records)
}

fn write_runtime_observations_with_speed_ranking(
    events: Vec<RuntimeObservationEvent>,
    speed_ranking: Option<&SpeedRankingScores>,
) {
    if events.is_empty() {
        return;
    }
    let base_path =
        Path::new(&env::var("PROXYRIFT_TMP_DIR").unwrap_or_else(|_| "/tmp/proxyrift".to_string()))
            .join("observations-v2.jsonl");
    let store = match ObservationStore::from_env(&base_path) {
        Ok(Some(store)) => store,
        Ok(None) => return,
        Err(error) => {
            println!(
                "[ERROR] [Observation V2] Pipeline capture disabled | HMAC store initialization failed: {error}"
            );
            return;
        }
    };
    let observed_at = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(value) => value.as_secs(),
        Err(error) => {
            println!(
                "[ERROR] [Observation V2] Pipeline capture disabled | system clock unavailable: {error}"
            );
            return;
        }
    };
    let run_id = env::var("GITHUB_RUN_ID")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(|value| {
            let attempt = env::var("GITHUB_RUN_ATTEMPT").unwrap_or_else(|_| "1".to_string());
            format!("{value}_{attempt}")
        })
        .unwrap_or_else(|| format!("local_{observed_at}_{}", std::process::id()));
    let probe_vantage: Option<ProbeVantage> = None;

    let original_count = events.len();
    let bounded_events = events
        .into_iter()
        .take(MAX_MAIN_OBSERVATION_RECORDS)
        .collect::<Vec<_>>();
    let truncated = original_count.saturating_sub(bounded_events.len());
    let mut rejected_by_stage = BTreeMap::<String, (usize, String)>::new();
    let mut observation_batches = Vec::new();

    for event_batch in bounded_events.chunks(MAX_MAIN_OBSERVATION_CANDIDATES) {
        let mut records = Vec::with_capacity(event_batch.len());
        for event in event_batch {
            let not_tested = event.outcome == ObservationOutcome::NotTested;
            let record = store.create_record_with_metadata(
                ObservationInput {
                    config: &event.config,
                    source_identity: event.source_identity.as_deref(),
                    target_identity: event.target_identity.as_deref(),
                    pipeline_version: Some("2"),
                    validator_version: Some(VALIDATOR_VERSION),
                    model_version: if event.stage == ObservationStage::HttpHandshake
                        && event.outcome == ObservationOutcome::Pass
                        && speed_ranking.is_some_and(|scores| scores.trained())
                    {
                        Some("proxyrift-ridge-speed-regression")
                    } else {
                        None
                    },
                    target_version: None,
                    probe_profile: event.probe_profile,
                    run_id: Some(&run_id),
                    observed_at,
                    attempt_index: 0,
                    stage: event.stage,
                    outcome: event.outcome,
                    target_profile: event.target_profile,
                    target_health: event.target_health,
                    backend: event.backend,
                    failure_category: event.failure_category,
                    attempts: event.attempts,
                    successes: event.successes,
                    median_latency_ms: event.median_latency_ms,
                    jitter_ms: event.jitter_ms,
                    throughput_kbps: None,
                    bytes_transferred: None,
                    duration_ms: None,
                },
                ObservationMetadata {
                    probe_vantage: if not_tested {
                        None
                    } else {
                        probe_vantage.clone()
                    },
                    evidence_kind: event.evidence_kind,
                    target_count: event.target_count,
                    target_success_count: event.target_success_count,
                    speed_prior_score: if event.stage == ObservationStage::HttpHandshake
                        && event.outcome == ObservationOutcome::Pass
                    {
                        speed_ranking.map(|scores| scores.score(&event.config))
                    } else {
                        None
                    },
                    speed_prior_available: if event.stage == ObservationStage::HttpHandshake
                        && event.outcome == ObservationOutcome::Pass
                    {
                        speed_ranking.map(|scores| scores.trained())
                    } else {
                        None
                    },
                },
            );
            match record {
                Ok(record) => records.push(record),
                Err(error) => {
                    let stage = format!("{:?}", event.stage);
                    let entry = rejected_by_stage.entry(stage).or_insert((0, error.clone()));
                    entry.0 += 1;
                }
            }
        }

        if !records.is_empty() {
            observation_batches.push(records);
        }
    }

    let prepared_batches = observation_batches.len();
    let prepared_records = observation_batches.iter().map(Vec::len).sum::<usize>();
    let append_result =
        append_observation_batches(observation_batches, |records| store.append(records, observed_at));
    let (appended, append_failure) = match append_result {
        Ok(count) => (count, None),
        Err(error) => (0, Some(error)),
    };

    let rejected = rejected_by_stage
        .values()
        .map(|(count, _)| count)
        .sum::<usize>();
    if rejected > 0 {
        let by_stage = rejected_by_stage
            .iter()
            .map(|(stage, (count, reason))| format!("{stage}:{count} ({reason})"))
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "[WARN] [Observation V2] Rejected {rejected} pipeline records | by stage: {by_stage}"
        );
    }
    if truncated > 0 {
        println!(
            "[WARN] [Observation V2] Observation event cap reached | retained: {} | omitted: {truncated}",
            bounded_events.len()
        );
    }
    if let Some(error) = append_failure {
        println!(
            "[ERROR] [Observation V2] Store append failed | records prepared: {prepared_records} across {prepared_batches} batches | reason: {error}"
        );
    } else if appended > 0 {
        println!(
            "[INFO] [Observation V2] Pipeline observations appended: {appended} across {prepared_batches} batches"
        );
    }
}
#[cfg(test)]
mod observation_batching_tests {
    use super::append_observation_batches;
    use std::cell::Cell;

    #[test]
    fn observation_batches_are_persisted_with_one_append() {
        let append_calls = Cell::new(0);
        let appended = append_observation_batches(
            vec![vec![1, 2], Vec::new(), vec![3]],
            |records| {
                append_calls.set(append_calls.get() + 1);
                assert_eq!(records, vec![1, 2, 3]);
                Ok(records.len())
            },
        )
        .unwrap();

        assert_eq!(appended, 3);
        assert_eq!(append_calls.get(), 1);
    }

    #[test]
    fn empty_observation_batches_do_not_write_the_store() {
        let append_calls = Cell::new(0);
        let appended = append_observation_batches(
            vec![Vec::<u8>::new(), Vec::new()],
            |_| {
                append_calls.set(append_calls.get() + 1);
                Ok(0)
            },
        )
        .unwrap();

        assert_eq!(appended, 0);
        assert_eq!(append_calls.get(), 0);
    }
}

fn write_source_health_observations(source_health: &[(String, CollectionOutcome, Option<String>)]) {
    let mut events = Vec::with_capacity(source_health.len().saturating_mul(2));
    for (source, outcome, _) in source_health {
        let source_set = HashSet::from([source.clone()]);
        let (discovery_outcome, discovery_health, discovery_failure) = match outcome {
            CollectionOutcome::Success(_) => {
                (ObservationOutcome::Pass, TargetHealth::NotEvaluated, None)
            }
            CollectionOutcome::Failed
            | CollectionOutcome::Oversized(_)
            | CollectionOutcome::NotFound(_)
            | CollectionOutcome::PermanentlyFailed(_) => (
                ObservationOutcome::Unknown,
                TargetHealth::Unknown,
                Some(FailureCategory::MeasurementError),
            ),
        };
        events.push(RuntimeObservationEvent::new(
            SOURCE_DISCOVERY_CONFIG,
            Some(&source_set),
            ObservationStage::SourceDiscovery,
            discovery_outcome,
            discovery_health,
            discovery_failure,
            Some(EvidenceKind::DirectProbe),
        ));

        let (parse_outcome, parse_health, parse_failure) = match outcome {
            CollectionOutcome::Success(count) if *count > 0 => {
                (ObservationOutcome::Pass, TargetHealth::NotEvaluated, None)
            }
            CollectionOutcome::Success(_) => (
                ObservationOutcome::Unknown,
                TargetHealth::Unknown,
                Some(FailureCategory::MeasurementIncomplete),
            ),
            CollectionOutcome::Failed
            | CollectionOutcome::Oversized(_)
            | CollectionOutcome::NotFound(_)
            | CollectionOutcome::PermanentlyFailed(_) => (
                ObservationOutcome::NotTested,
                TargetHealth::NotEvaluated,
                None,
            ),
        };
        events.push(RuntimeObservationEvent::new(
            SOURCE_DISCOVERY_CONFIG,
            Some(&source_set),
            ObservationStage::Parse,
            parse_outcome,
            parse_health,
            parse_failure,
            Some(EvidenceKind::DirectProbe),
        ));
    }
    write_runtime_observations(events);
}

fn compatibility_failure_category(reason: &str) -> FailureCategory {
    if reason.starts_with("unsupported-") || reason.starts_with("incompatible-") {
        FailureCategory::UnsupportedProtocol
    } else if reason.starts_with("invalid-") || reason.starts_with("missing-") {
        FailureCategory::MalformedConfig
    } else {
        FailureCategory::ConsumerIncompatible
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
enum TransportProbeKey {
    Tcp {
        host: String,
        port: u16,
    },
    Quic {
        protocol: String,
        host: String,
        port_spec: String,
        sni: String,
        alpn: Vec<String>,
        obfs: Option<String>,
    },
    WireGuard {
        config: String,
    },
}

#[derive(Debug)]
enum SourceBodyError {
    TooLarge(usize),
    Read,
}

fn record_source_fetch_failure(
    failures: &Arc<Mutex<HashMap<&'static str, usize>>>,
    reason: &'static str,
) {
    if let Ok(mut counts) = failures.lock() {
        *counts.entry(reason).or_default() += 1;
    }
}

fn source_host_label(url: &Url) -> String {
    url.host_str().unwrap_or("unknown").to_ascii_lowercase()
}

fn parse_source_redirect(current_url: &Url, location: &str) -> Result<Url, &'static str> {
    let target_url = current_url
        .join(location)
        .map_err(|_| "redirect location is not a valid URL")?;

    if target_url.scheme() != "https" {
        return Err("redirect destination must use HTTPS");
    }

    if target_url.host().is_none() {
        return Err("redirect destination must have a host");
    }

    if !target_url.username().is_empty() || target_url.password().is_some() {
        return Err("redirect destination must not contain credentials");
    }

    let current_port = current_url.port_or_known_default();
    let target_port = target_url.port_or_known_default();

    let http_to_https_default_ports =
        current_url.scheme() == "http" && current_port == Some(80) && target_port == Some(443);

    if current_port != target_port && !http_to_https_default_ports {
        return Err("redirect destination must keep the same port");
    }

    Ok(target_url)
}

async fn safe_source_client(current_url: &Url) -> Result<Client, &'static str> {
    if !matches!(current_url.scheme(), "http" | "https") {
        return Err("source URL must use HTTP or HTTPS");
    }

    let host = current_url
        .host_str()
        .ok_or("source URL must have a host")?;

    let port = current_url
        .port_or_known_default()
        .ok_or("source URL must have a known port")?;

    let mut builder = Client::builder()
        .user_agent("ProxyRift/3.0")
        .timeout(Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none());

    if let Ok(ip) = host.parse::<IpAddr>() {
        if !is_public_ip(&ip) {
            return Err("source URL must resolve to a public address");
        }
    } else {
        let ip = resolve_public_tcp_host(host, port)
            .await
            .ok_or("source URL must resolve to a public address")?;

        builder = builder.resolve(host, SocketAddr::new(ip, port));
    }

    builder
        .build()
        .map_err(|_| "failed to build source HTTP client")
}

async fn safe_source_redirect(current_url: &Url, location: &str) -> Result<Url, &'static str> {
    let target_url = parse_source_redirect(current_url, location)?;
    let host = target_url
        .host_str()
        .ok_or("redirect destination must have a host")?;

    if let Ok(ip) = host.parse::<IpAddr>() {
        if !is_public_ip(&ip) {
            return Err("redirect destination must resolve to a public address");
        }
        return Ok(target_url);
    }

    let port = target_url
        .port_or_known_default()
        .ok_or("redirect destination must have a known port")?;

    if resolve_public_tcp_host(host, port).await.is_none() {
        return Err("redirect destination must resolve to a public address");
    }

    Ok(target_url)
}

fn is_emoji_codepoint(codepoint: u32) -> bool {
    matches!(
        codepoint,
        0x00A9
            | 0x00AE
            | 0x203C
            | 0x2049
            | 0x2122
            | 0x2139
            | 0x2194..=0x2199
            | 0x21A9..=0x21AA
            | 0x231A..=0x231B
            | 0x2328
            | 0x23CF
            | 0x23E9..=0x23F3
            | 0x23F8..=0x23FA
            | 0x24C2
            | 0x25AA..=0x25AB
            | 0x25B6
            | 0x25C0
            | 0x25FB..=0x25FE
            | 0x2600..=0x27BF
            | 0x2934..=0x2935
            | 0x2B05..=0x2B07
            | 0x2B1B..=0x2B1C
            | 0x2B50
            | 0x2B55
            | 0x3030
            | 0x303D
            | 0x3297
            | 0x3299
            | 0x1F000..=0x1FAFF
            | 0x200D
            | 0x20E3
            | 0xFE0F
            | 0xE0020..=0xE007F
    )
}

fn percent_encode_emoji_characters(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for character in value.chars() {
        if is_emoji_codepoint(character as u32) {
            let mut bytes = [0u8; 4];
            for byte in character.encode_utf8(&mut bytes).as_bytes() {
                output.push_str(&format!("%{:02X}", byte));
            }
        } else {
            output.push(character);
        }
    }
    output
}

fn light_candidate_configs(ranked_working_configs: &[(String, u64)]) -> Vec<String> {
    ranked_working_configs
        .iter()
        .map(|(config, _)| config.clone())
        .collect()
}

async fn write_atomic(
    path: &Path,
    contents: String,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("output");

    let temporary = path.with_file_name(format!(".{file_name}.tmp"));

    fs::write(&temporary, contents).await?;
    if let Err(error) = fs::rename(&temporary, path).await {
        let _ = fs::remove_file(&temporary).await;
        return Err(error.into());
    }

    Ok(())
}

fn observation_source_identity(sources: Option<&HashSet<String>>) -> Option<String> {
    let mut sources = sources?.iter().collect::<Vec<_>>();
    sources.sort_unstable();
    if sources.is_empty() {
        return None;
    }
    let mut hasher = Blake2b::<U32>::new();
    for source in sources {
        hasher.update((source.len() as u64).to_be_bytes());
        hasher.update(source.as_bytes());
    }
    Some(
        hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    )
}

fn observation_inventory_is_complete(
    inventory_sources: &HashSet<String>,
    source_health: &[(String, CollectionOutcome, Option<String>)],
) -> bool {
    if inventory_sources.is_empty() {
        return false;
    }

    let mut verified_inventory_sources = HashSet::new();
    let mut collected_configs = 0usize;
    for (source, outcome, fingerprint) in source_health {
        if let CollectionOutcome::Success(count) = outcome {
            if *count >= MAX_CONFIGS_PER_SOURCE {
                return false;
            }
            collected_configs = collected_configs.saturating_add(*count);
        }
        if inventory_sources.contains(source) {
            if !verified_inventory_sources.insert(source.as_str()) {
                return false;
            }
            match outcome {
                CollectionOutcome::Success(count) if *count > 0 && fingerprint.is_some() => {}
                _ => return false,
            }
        }
    }

    verified_inventory_sources.len() == inventory_sources.len()
        && collected_configs <= MAX_SOURCE_CONFIG_CANDIDATES
}

fn prune_inactive_observation_history(
    active_sources: &HashSet<String>,
    source_health: &[(String, CollectionOutcome, Option<String>)],
    current_candidate_sources: &HashMap<String, HashSet<usize>>,
    sources: &[String],
) {
    if !observation_restore_is_complete() {
        println!(
            "[INFO] [Observation V2] Inventory retention skipped | previous artifact history was not completely restored"
        );
        return;
    }
    if current_candidate_sources.is_empty() {
        println!(
            "[INFO] [Observation V2] Inventory retention skipped | current candidate inventory is empty"
        );
        return;
    }

    let mut inventory_sources = active_sources.clone();
    inventory_sources.extend(sources.iter().cloned());
    for source_indices in current_candidate_sources.values() {
        for source_index in source_indices {
            let Some(source) = sources.get(*source_index) else {
                println!(
                    "[WARN] [Observation V2] Inventory retention skipped | candidate source index is invalid"
                );
                return;
            };
            inventory_sources.insert(source.clone());
        }
    }
    if !observation_inventory_is_complete(&inventory_sources, source_health) {
        println!(
            "[INFO] [Observation V2] Inventory retention skipped | current source inventory is incomplete or capped"
        );
        return;
    }

    let base_path =
        Path::new(&env::var("PROXYRIFT_TMP_DIR").unwrap_or_else(|_| "/tmp/proxyrift".to_string()))
            .join("observations-v2.jsonl");
    let store = match ObservationStore::from_env(&base_path) {
        Ok(Some(store)) => store,
        Ok(None) => return,
        Err(error) => {
            println!(
                "[WARN] [Observation V2] Inventory retention skipped | HMAC store initialization failed: {error}"
            );
            return;
        }
    };
    let now = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(value) => value.as_secs(),
        Err(error) => {
            println!(
                "[WARN] [Observation V2] Inventory retention skipped | system clock unavailable: {error}"
            );
            return;
        }
    };

    let mut active_candidate_sources = HashMap::<String, HashSet<String>>::new();
    for (config, source_indices) in current_candidate_sources {
        let source_set = source_indices
            .iter()
            .filter_map(|index| sources.get(*index).cloned())
            .collect::<HashSet<_>>();
        let Some(identity) = observation_source_identity(Some(&source_set)) else {
            println!(
                "[WARN] [Observation V2] Inventory retention skipped | candidate source identity is unavailable"
            );
            return;
        };
        let source_fingerprint = match store.key().source_fingerprint(&identity) {
            Ok(fingerprint) => fingerprint,
            Err(error) => {
                println!(
                    "[WARN] [Observation V2] Inventory retention skipped | candidate source fingerprint failed: {error}"
                );
                return;
            }
        };
        active_candidate_sources
            .entry(store.key().candidate_fingerprint(config))
            .or_default()
            .insert(source_fingerprint);
    }

    let source_fingerprints = inventory_sources
        .iter()
        .map(|source| {
            let source_set = HashSet::from([source.clone()]);
            let identity = observation_source_identity(Some(&source_set))
                .ok_or_else(|| "active source identity is unavailable".to_string())?;
            store.key().source_fingerprint(&identity)
        })
        .collect::<Result<HashSet<_>, _>>();
    let source_fingerprints = match source_fingerprints {
        Ok(fingerprints) => fingerprints,
        Err(error) => {
            println!(
                "[WARN] [Observation V2] Inventory retention skipped | source fingerprint failed: {error}"
            );
            return;
        }
    };

    match store.prune_inventory(&active_candidate_sources, &source_fingerprints, now) {
        Ok((inactive_removed, expired_removed, evicted)) => {
            if inactive_removed > 0 || expired_removed > 0 || evicted > 0 {
                println!(
                    "[INFO] [Observation V2] Inventory-aware retention | inactive records removed: {inactive_removed} | expired records removed: {expired_removed} | capacity evictions: {evicted}"
                );
            }
        }
        Err(error) => println!(
            "[WARN] [Observation V2] Inventory retention skipped | existing store was not changed: {error}"
        ),
    }
}

fn observation_restore_status_is_complete(contents: Option<&str>) -> bool {
    contents
        .and_then(|contents| serde_json::from_str::<Value>(contents).ok())
        .and_then(|value| value.get("complete").and_then(Value::as_bool))
        .unwrap_or(false)
}

fn observation_restore_is_complete() -> bool {
    let temp_dir = env::var("PROXYRIFT_TMP_DIR").unwrap_or_else(|_| "/tmp/proxyrift".to_string());
    let path = Path::new(&temp_dir).join("observations-v2-restore-status.json");
    observation_restore_status_is_complete(std::fs::read_to_string(path).ok().as_deref())
}

fn transport_probe_profile(config: &str) -> Option<ProbeProfile> {
    match transport_probe_key(config)? {
        TransportProbeKey::Tcp { .. } => Some(ProbeProfile::TransportTcpConnect),
        TransportProbeKey::Quic { .. } => Some(ProbeProfile::TransportQuicHandshake),
        TransportProbeKey::WireGuard { .. } => Some(ProbeProfile::TransportWireGuardHandshake),
    }
}

const TRANSPORT_TARGET_HEALTH_POOLS: &[&[&str]] = &[
    &[PRIMARY_TARGET, GOOGLE_GENERATE_204_TARGET],
    &[STRICT_THROUGHPUT_TARGET, WOBCOM_SPEEDTEST_100MB_TARGET],
    &[
        TRUEFILESIZE_SPEEDTEST_100MB_TARGET,
        CACHEFLY_SPEEDTEST_100MB_TARGET,
    ],
    &[PRIMARY_TARGET, CACHEFLY_SPEEDTEST_100MB_TARGET],
];

#[derive(Clone, Copy)]
struct TransportObservationContext<'a> {
    target_health: &'a TargetHealthEvidence,
    probe_vantage: Option<&'a ProbeVantage>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TransportObservationClassification {
    outcome: ObservationOutcome,
    target_health: TargetHealth,
    attempts: u32,
    successes: u32,
    failure_category: Option<FailureCategory>,
    include_target_health: bool,
}

fn transport_observation_metric_count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

fn transport_target_health_pool(run_id: &str) -> &'static [&'static str] {
    let index = (transport_observation_rank(run_id, "target-health") as usize)
        % TRANSPORT_TARGET_HEALTH_POOLS.len();
    TRANSPORT_TARGET_HEALTH_POOLS[index]
}

fn classify_transport_observation(
    probe_result: TransportProbeResult,
    target_health: &TargetHealthEvidence,
) -> TransportObservationClassification {
    let include_target_health = target_health.target_count > 0;
    match probe_result {
        TransportProbeResult::Pass(_) => {
            let healthy = target_health.health == TargetHealth::Healthy;
            TransportObservationClassification {
                outcome: ObservationOutcome::Pass,
                target_health: if healthy {
                    TargetHealth::Healthy
                } else {
                    TargetHealth::NotEvaluated
                },
                attempts: 1,
                successes: 1,
                failure_category: None,
                include_target_health: healthy && include_target_health,
            }
        }
        TransportProbeResult::Fail(FailureCategory::ConnectionRefused) => {
            TransportObservationClassification {
                outcome: ObservationOutcome::Fail,
                target_health: TargetHealth::NotEvaluated,
                attempts: 1,
                successes: 0,
                failure_category: Some(FailureCategory::ConnectionRefused),
                include_target_health: false,
            }
        }
        TransportProbeResult::Fail(category) => match target_health.health {
            TargetHealth::Healthy => TransportObservationClassification {
                outcome: ObservationOutcome::Fail,
                target_health: TargetHealth::Healthy,
                attempts: 1,
                successes: 0,
                failure_category: Some(category),
                include_target_health,
            },
            TargetHealth::Unavailable => TransportObservationClassification {
                outcome: ObservationOutcome::TargetUnavailable,
                target_health: TargetHealth::Unavailable,
                attempts: 0,
                successes: 0,
                failure_category: Some(target_unavailability_failure_category(target_health)),
                include_target_health,
            },
            TargetHealth::Unknown | TargetHealth::NotEvaluated => {
                TransportObservationClassification {
                    outcome: ObservationOutcome::Unknown,
                    target_health: target_health.health,
                    attempts: 1,
                    successes: 0,
                    failure_category: Some(category),
                    include_target_health,
                }
            }
        },
        TransportProbeResult::Unknown(category) => {
            if target_health.health == TargetHealth::Unavailable {
                TransportObservationClassification {
                    outcome: ObservationOutcome::TargetUnavailable,
                    target_health: TargetHealth::Unavailable,
                    attempts: 0,
                    successes: 0,
                    failure_category: Some(target_unavailability_failure_category(target_health)),
                    include_target_health,
                }
            } else {
                TransportObservationClassification {
                    outcome: ObservationOutcome::Unknown,
                    target_health: target_health.health,
                    attempts: 1,
                    successes: 0,
                    failure_category: Some(category),
                    include_target_health,
                }
            }
        }
        TransportProbeResult::NotTested => TransportObservationClassification {
            outcome: ObservationOutcome::NotTested,
            target_health: TargetHealth::NotEvaluated,
            attempts: 0,
            successes: 0,
            failure_category: None,
            include_target_health: false,
        },
    }
}

fn create_transport_observation_record(
    store: &ObservationStore,
    config: &str,
    source_identity: Option<&str>,
    run_id: &str,
    observed_at: u64,
    probe_result: TransportProbeResult,
    context: TransportObservationContext<'_>,
) -> Result<ObservationRecord, String> {
    let classification = classify_transport_observation(probe_result, context.target_health);
    let target_identity = if classification.include_target_health {
        context.target_health.target_identity.map(|identity| {
            identity
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        })
    } else {
        None
    };
    let target_count = classification
        .include_target_health
        .then(|| transport_observation_metric_count(context.target_health.target_count));
    let target_success_count = classification
        .include_target_health
        .then(|| transport_observation_metric_count(context.target_health.target_success_count));
    let evidence_kind = if classification.outcome == ObservationOutcome::NotTested {
        None
    } else {
        Some(EvidenceKind::DirectProbe)
    };
    store.create_record_with_metadata(
        ObservationInput {
            config,
            source_identity,
            target_identity: target_identity.as_deref(),
            pipeline_version: Some("2"),
            validator_version: Some(VALIDATOR_VERSION),
            model_version: None,
            target_version: None,
            probe_profile: transport_probe_profile(config),
            run_id: Some(run_id),
            observed_at,
            attempt_index: 0,
            stage: ObservationStage::TransportReachability,
            outcome: classification.outcome,
            target_profile: TargetProfile::None,
            target_health: classification.target_health,
            backend: None,
            failure_category: classification.failure_category,
            attempts: classification.attempts,
            successes: classification.successes,
            median_latency_ms: match probe_result {
                TransportProbeResult::Pass(latency) => Some(latency as f64),
                TransportProbeResult::Fail(_)
                | TransportProbeResult::NotTested
                | TransportProbeResult::Unknown(_) => None,
            },
            jitter_ms: None,
            throughput_kbps: None,
            bytes_transferred: None,
            duration_ms: None,
        },
        ObservationMetadata {
            probe_vantage: context.probe_vantage.cloned(),
            evidence_kind,
            target_count,
            target_success_count,
            ..ObservationMetadata::default()
        },
    )
}

fn transport_observation_rank(run_id: &str, value: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in run_id.bytes().chain([0]).chain(value.bytes()) {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn transport_observation_sample_indices(
    configs: &[String],
    transport_results: &[TransportProbeResult],
    source_map: &HashMap<String, HashSet<String>>,
    run_id: &str,
    limit: usize,
) -> Vec<usize> {
    if configs.len() != transport_results.len() || limit == 0 {
        return Vec::new();
    }

    let mut representatives = HashMap::<TransportProbeKey, (u64, usize)>::new();
    let mut unkeyed_representatives = HashMap::<String, (u64, usize)>::new();
    for (index, (config, _)) in configs.iter().zip(transport_results).enumerate() {
        let rank = transport_observation_rank(run_id, config);
        if let Some(key) = transport_probe_key(config) {
            if representatives
                .get(&key)
                .is_none_or(|(current_rank, _)| rank < *current_rank)
            {
                representatives.insert(key, (rank, index));
            }
        } else {
            unkeyed_representatives
                .entry(config.clone())
                .or_insert((rank, index));
        }
    }

    let mut selected_representatives = representatives.into_values().collect::<Vec<_>>();
    selected_representatives.extend(unkeyed_representatives.into_values());

    let mut buckets = BTreeMap::<(String, String), Vec<(u64, usize)>>::new();
    for (rank, index) in selected_representatives {
        let config = &configs[index];
        let mut protocol = config_scheme(config);
        if protocol == "hy2" {
            protocol = "hysteria2".to_string();
        }
        let source = observation_source_identity(source_map.get(config))
            .unwrap_or_else(|| "unsourced".to_string());
        buckets
            .entry((protocol, source))
            .or_default()
            .push((rank, index));
    }

    for candidates in buckets.values_mut() {
        candidates.sort_unstable();
    }

    let mut bucket_order = buckets.keys().cloned().collect::<Vec<_>>();
    bucket_order.sort_unstable_by_key(|(protocol, source)| {
        (
            transport_observation_rank(run_id, &format!("{protocol}:{source}")),
            protocol.clone(),
            source.clone(),
        )
    });

    let mut selected = Vec::with_capacity(limit.min(buckets.values().map(Vec::len).sum::<usize>()));
    let mut depth = 0usize;
    loop {
        let mut found_at_depth = false;
        for key in &bucket_order {
            if let Some((_, index)) = buckets
                .get(key)
                .and_then(|candidates| candidates.get(depth))
            {
                selected.push(*index);
                if selected.len() == limit {
                    return selected;
                }
                found_at_depth = true;
            }
        }
        if !found_at_depth {
            break;
        }
        depth += 1;
    }

    selected
}

fn append_transport_observations(
    store: &ObservationStore,
    configs: &[String],
    transport_results: &[TransportProbeResult],
    source_map: &HashMap<String, HashSet<String>>,
    run_id: &str,
    observed_at: u64,
    context: TransportObservationContext<'_>,
) {
    if configs.len() != transport_results.len() {
        println!(
            "[ERROR] [Observation V2] Transport observations skipped | configs: {} | results: {}",
            configs.len(),
            transport_results.len()
        );
        return;
    }

    let selected = transport_observation_sample_indices(
        configs,
        transport_results,
        source_map,
        run_id,
        MAX_MAIN_OBSERVATION_CANDIDATES,
    );
    println!(
        "[INFO] [Observation V2] Transport observations sampled across source/protocol groups | selected: {} | population: {}",
        selected.len(),
        configs.len()
    );

    let mut records = Vec::new();
    let mut rejected = 0usize;
    let mut first_error = None;
    for index in selected {
        let config = &configs[index];
        let probe_result = &transport_results[index];
        let source_identity = observation_source_identity(source_map.get(config));
        match create_transport_observation_record(
            store,
            config,
            source_identity.as_deref(),
            run_id,
            observed_at,
            *probe_result,
            context,
        ) {
            Ok(record) => records.push(record),
            Err(error) => {
                rejected += 1;
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
    }

    if rejected > 0 {
        println!(
            "[WARN] [Observation V2] Rejected {rejected} transport records during normalization | first reason: {}",
            first_error.unwrap_or_else(|| "unknown normalization error".to_string())
        );
    }
    if records.is_empty() {
        return;
    }
    match store.append(records, observed_at) {
        Ok(count) => println!("[INFO] [Observation V2] Transport observations appended: {count}"),
        Err(_) => println!("[ERROR] [Observation V2] Transport observation append failed"),
    }
}

async fn write_transport_observations(
    configs: &[String],
    transport_results: &[TransportProbeResult],
    source_map: &HashMap<String, HashSet<String>>,
) {
    if configs.len() != transport_results.len() {
        println!(
            "[ERROR] [Observation V2] Transport observations skipped | configs: {} | results: {}",
            configs.len(),
            transport_results.len()
        );
        return;
    }
    let base_path =
        Path::new(&env::var("PROXYRIFT_TMP_DIR").unwrap_or_else(|_| "/tmp/proxyrift".to_string()))
            .join("observations-v2.jsonl");
    let store = match ObservationStore::from_env(&base_path) {
        Ok(Some(store)) => store,
        Ok(None) => return,
        Err(error) => {
            println!(
                "[ERROR] [Observation V2] Transport capture disabled | HMAC store initialization failed: {error}"
            );
            return;
        }
    };
    let observed_at = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(value) => value.as_secs(),
        Err(error) => {
            println!(
                "[ERROR] [Observation V2] Transport capture disabled | system clock unavailable: {error}"
            );
            return;
        }
    };
    let run_id = env::var("GITHUB_RUN_ID")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(|value| {
            let attempt = env::var("GITHUB_RUN_ATTEMPT").unwrap_or_else(|_| "1".to_string());
            format!("{value}_{attempt}")
        })
        .unwrap_or_else(|| format!("local_{observed_at}_{}", std::process::id()));
    let probe_vantage: Option<ProbeVantage> = None;
    let target_health_capture_enabled =
        env::var("PROXYRIFT_OBSERVATION_TARGET_HEALTH").as_deref() == Ok("enabled");
    let target_health = if target_health_capture_enabled {
        let target_pool = transport_target_health_pool(&run_id);
        inspect_target_health(target_pool).await
    } else {
        TargetHealthEvidence {
            health: TargetHealth::NotEvaluated,
            target_count: 0,
            target_success_count: 0,
            unavailable_count: 0,
            unknown_count: 0,
            rate_limited_count: 0,
            target_identity: None,
        }
    };
    if target_health_capture_enabled && target_health.health != TargetHealth::Healthy {
        println!(
            "[WARN] [Observation V2] Transport negative labels restricted | independent targets: {} | successful: {} | health: {:?}",
            target_health.target_count, target_health.target_success_count, target_health.health
        );
    }

    append_transport_observations(
        &store,
        configs,
        transport_results,
        source_map,
        &run_id,
        observed_at,
        TransportObservationContext {
            target_health: &target_health,
            probe_vantage: probe_vantage.as_ref(),
        },
    );
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    println!("[INFO] ProxyRift starting...");

    let root = project_root()?;
    let sources_path = root.join("sources.txt");
    let output_dir = root.join("subscriptions");
    let stale_probes_path = output_dir.join(".stale-source-probes.txt");
    fs::create_dir_all(&output_dir).await?;

    let active_sources = load_sources(&sources_path).await?;
    let active_set = active_sources.iter().cloned().collect::<HashSet<_>>();
    let stale_probe_sources = load_sources_if_exists(&stale_probes_path)
        .await?
        .into_iter()
        .filter(|url| !active_set.contains(url))
        .collect::<Vec<_>>();
    let probe_only_sources = stale_probe_sources.iter().cloned().collect::<HashSet<_>>();
    let known_probe_fingerprints = load_source_content_fingerprints(&stale_probe_sources).await?;
    let mut sources = active_sources.clone();
    sources.extend(stale_probe_sources.iter().cloned());
    println!(
        "[INFO] Loaded {} active sources | {} stale-content probes (probe results are ignored unless the feed changed)",
        active_sources.len(),
        stale_probe_sources.len()
    );

    macro_rules! source_detail {
        ($($arg:tt)*) => {
            proxyrift::emit_log_if!(!proxyrift::compact_logs_enabled(); $($arg)*);
        };
    }

    let mut source_configs = HashMap::<String, (String, HashSet<usize>)>::new();
    let mut source_config_priorities = BinaryHeap::<([u8; 32], String)>::new();
    let mut stale_probe_config_candidates = HashMap::<String, (String, HashSet<usize>)>::new();
    let mut stale_probe_config_priorities = BinaryHeap::<([u8; 32], String)>::new();
    let source_http_warnings = Arc::new(Mutex::new(Vec::<(usize, u16, String)>::new()));
    let source_size_warnings =
        Arc::new(Mutex::new(
            Vec::<(usize, String, Option<u64>, Option<usize>)>::new(),
        ));
    let source_fetch_failures = Arc::new(Mutex::new(HashMap::<&'static str, usize>::new()));

    let mut source_results = stream::iter(sources.iter().cloned().enumerate())
        .map(|(source_index, url)| {
            let source_http_warnings = Arc::clone(&source_http_warnings);
            let source_size_warnings = Arc::clone(&source_size_warnings);
            let source_fetch_failures = Arc::clone(&source_fetch_failures);

            async move {
                let source_number = source_index + 1;
                let mut current_url = match Url::parse(&url) {
                    Ok(url) if matches!(url.scheme(), "http" | "https") => url,

                    _ => {
                        source_detail!(
                            "[WARN] Source #{source_number} has an invalid or unsupported URL."
                        );
                        record_source_fetch_failure(
                            &source_fetch_failures,
                            "invalid or unsupported URL",
                        );
                        return (source_index, Vec::new(), CollectionOutcome::Failed, None);
                    }
                };

                let mut client = match safe_source_client(&current_url).await {
                    Ok(client) => client,

                    Err(reason) => {
                        source_detail!(
                            "[WARN] Source #{source_number} rejected by safety policy: {reason}."
                        );
                        record_source_fetch_failure(
                            &source_fetch_failures,
                            "source safety or client setup",
                        );
                        return (source_index, Vec::new(), CollectionOutcome::Failed, None);
                    }
                };

                let mut redirect_count = 0usize;
                let mut attempt = 0usize;
                loop {
                    match client.get(current_url.clone()).send().await {
                        Ok(response) => {
                            let status = response.status();

                            if status.is_redirection() {
                                if redirect_count == MAX_SOURCE_REDIRECTS {
                                    source_detail!(
                                        "[WARN] Source #{source_number} exceeded the {}-redirect limit.",
                                        MAX_SOURCE_REDIRECTS
                                    );
                                    record_source_fetch_failure(
                                        &source_fetch_failures,
                                        "redirect limit exceeded",
                                    );
                                    return (source_index, Vec::new(), CollectionOutcome::Failed, None);
                                }

                                let Some(location) = response.headers().get(LOCATION) else {
                                    source_detail!(
                                        "[WARN] Source #{source_number} returned HTTP status {status} without a Location header."
                                    );
                                    record_source_fetch_failure(
                                        &source_fetch_failures,
                                        "redirect response missing Location",
                                    );
                                    return (source_index, Vec::new(), CollectionOutcome::Failed, None);
                                };

                                let location = match location.to_str() {
                                    Ok(location) => location,

                                    Err(_) => {
                                        source_detail!(
                                            "[WARN] Source #{source_number} returned an invalid redirect Location header."
                                        );
                                        record_source_fetch_failure(
                                            &source_fetch_failures,
                                            "invalid redirect Location header",
                                        );
                                        return (source_index, Vec::new(), CollectionOutcome::Failed, None);
                                    }
                                };

                                match safe_source_redirect(&current_url, location).await {
                                    Ok(next_url) => {
                                        current_url = next_url;

                                        client = match safe_source_client(&current_url).await {
                                            Ok(client) => client,

                                            Err(reason) => {
                                                source_detail!(
                                                    "[WARN] Source #{source_number} redirect rejected by safety policy: {reason}."
                                                );
                                                record_source_fetch_failure(
                                                    &source_fetch_failures,
                                                    "redirect safety or client setup",
                                                );
                                                return (source_index, Vec::new(), CollectionOutcome::Failed, None);
                                            }
                                        };

                                        redirect_count += 1;
                                        attempt = 0;
                                        continue;
                                    }

                                    Err(reason) => {
                                        source_detail!(
                                            "[WARN] Source #{source_number} redirect rejected by safety policy: {reason}."
                                        );
                                        record_source_fetch_failure(
                                            &source_fetch_failures,
                                            "redirect safety validation",
                                        );
                                        return (source_index, Vec::new(), CollectionOutcome::Failed, None);
                                    }
                                }
                            }

                            if !status.is_success() {
                                let retryable = status.as_u16() == 408
                                    || status.as_u16() == 425
                                    || status.as_u16() == 429
                                    || status.is_server_error();

                                if retryable && attempt < SOURCE_RETRIES {
                                    let delay = Duration::from_millis(
                                        SOURCE_RETRY_BASE_MS
                                            .saturating_mul(1u64 << attempt.min(4)),
                                    );
                                    tokio::time::sleep(delay).await;
                                    attempt += 1;
                                    continue;
                                }

                                if let Ok(mut warnings) = source_http_warnings.lock() {
                                    warnings.push((
                                        source_number,
                                        status.as_u16(),
                                        source_host_label(&current_url),
                                    ));
                                }
                                let outcome = if matches!(status.as_u16(), 404 | 410) {
                                    CollectionOutcome::NotFound(status.as_u16())
                                } else {
                                    CollectionOutcome::Failed
                                };
                                return (source_index, Vec::new(), outcome, None);
                            }

                            let declared_content_length = response.content_length();
                            if let Some(size_bytes) =
                                declared_content_length.filter(|length| source_size_exceeds_limit(*length))
                            {
                                if let Ok(mut warnings) = source_size_warnings.lock() {
                                    warnings.push((
                                        source_number,
                                        source_host_label(&current_url),
                                        Some(size_bytes),
                                        None,
                                    ));
                                }
                                record_source_fetch_failure(
                                    &source_fetch_failures,
                                    "source response exceeds size limit",
                                );
                                return (
                                    source_index,
                                    Vec::new(),
                                    CollectionOutcome::Oversized(size_bytes),
                                    None,
                                );
                            }

                            match read_source_body(response).await {
                                Ok(bytes) => {
                                    let text = String::from_utf8_lossy(&bytes);
                                    let configs = extract_configs(&text);
                                    let config_count = configs.len();

                                    let fingerprint = source_content_fingerprint(&text);
                                    return (
                                        source_index,
                                        configs,
                                        CollectionOutcome::Success(config_count),
                                        Some(fingerprint),
                                    );
                                }

                                Err(SourceBodyError::TooLarge(observed_bytes)) => {
                                    if let Ok(mut warnings) = source_size_warnings.lock() {
                                        warnings.push((
                                            source_number,
                                            source_host_label(&current_url),
                                            declared_content_length,
                                            Some(observed_bytes),
                                        ));
                                    }
                                    record_source_fetch_failure(
                                        &source_fetch_failures,
                                        "source response exceeds size limit",
                                    );
                                    return (
                                        source_index,
                                        Vec::new(),
                                        CollectionOutcome::Oversized(observed_bytes as u64),
                                        None,
                                    );
                                }

                                Err(SourceBodyError::Read) => {
                                    source_detail!("[INFO] Failed to read source #{source_number}.");
                                    record_source_fetch_failure(
                                        &source_fetch_failures,
                                        "source response body read failed",
                                    );
                                    return (source_index, Vec::new(), CollectionOutcome::Failed, None);
                                }
                            }
                        }

                        Err(error) => {
                            if attempt < SOURCE_RETRIES {
                                let delay = Duration::from_millis(
                                    SOURCE_RETRY_BASE_MS
                                        .saturating_mul(1u64 << attempt.min(4)),
                                );
                                tokio::time::sleep(delay).await;
                                attempt += 1;
                                continue;
                            }

                            source_detail!(
                                "[WARN] Failed to download source #{source_number}: {error}"
                            );
                            record_source_fetch_failure(
                                &source_fetch_failures,
                                "source network or transport error",
                            );
                            return (source_index, Vec::new(), CollectionOutcome::Failed, None);
                        }
                    }
                }

            }
        })
        .buffer_unordered(DOWNLOAD_CONCURRENCY.min(sources.len()).max(1));

    let mut source_health =
        Vec::<(String, CollectionOutcome, Option<String>)>::with_capacity(sources.len());

    while let Some((source_index, configs, outcome, fingerprint)) = source_results.next().await {
        let source_url = sources[source_index].clone();

        if probe_only_sources.contains(&source_url) {
            let previous_fingerprint = known_probe_fingerprints
                .get(&source_url)
                .map(String::as_str);
            add_changed_stale_probe_configs(
                configs,
                source_index,
                previous_fingerprint,
                fingerprint.as_deref(),
                &mut stale_probe_config_candidates,
                &mut stale_probe_config_priorities,
            );
            source_health.push((source_url, outcome, fingerprint));
            continue;
        }

        source_health.push((source_url, outcome, fingerprint));
        for config in configs {
            add_source_config(
                &mut source_configs,
                &mut source_config_priorities,
                config,
                source_index,
                MAX_SOURCE_CONFIG_CANDIDATES,
            );
        }
    }

    let changed_content_sources =
        proxyrift::source_discovery::record_collection_results(&source_health).await?;
    write_source_health_observations(&source_health);
    let stale_probes_reactivated = stale_probe_sources
        .iter()
        .filter(|source_url| changed_content_sources.contains(*source_url))
        .count();
    let stale_probes_unchanged = stale_probe_sources
        .len()
        .saturating_sub(stale_probes_reactivated);

    let mut stale_candidates = stale_probe_config_candidates
        .into_iter()
        .collect::<Vec<_>>();
    stale_candidates.sort_unstable_by(|left, right| left.0.cmp(&right.0));
    for (_, (config, source_indices)) in stale_candidates {
        let mut source_indices = source_indices.into_iter().collect::<Vec<_>>();
        source_indices.sort_unstable();
        for source_index in source_indices {
            if sources
                .get(source_index)
                .is_some_and(|source_url| changed_content_sources.contains(source_url))
            {
                add_source_config(
                    &mut source_configs,
                    &mut source_config_priorities,
                    config.clone(),
                    source_index,
                    MAX_SOURCE_CONFIG_CANDIDATES,
                );
            }
        }
    }

    if !stale_probe_sources.is_empty() {
        println!(
            "[INFO] [Sources] Stale-content probe results | Checked: {} | Still unchanged: {} | Content changed, re-enabled for collection: {}",
            stale_probe_sources.len(),
            stale_probes_unchanged,
            stale_probes_reactivated
        );
    }

    let mut size_warnings = source_size_warnings
        .lock()
        .map(|warnings| warnings.clone())
        .unwrap_or_default();
    size_warnings.sort_unstable_by_key(|(source_number, _, _, _)| *source_number);
    for (source_number, host, declared, observed) in size_warnings {
        let mut size_details = Vec::new();
        if let Some(declared) = declared {
            size_details.push(format!("declared: {declared} bytes"));
        }
        if let Some(observed) = observed {
            size_details.push(format!("observed at least: {observed} bytes"));
        }
        let size_details = if size_details.is_empty() {
            "size unavailable".to_string()
        } else {
            size_details.join(" | ")
        };
        println!(
            "[WARN] [Sources] Oversized feed | Source #{source_number} ({host}) | {size_details} | Limit: {} bytes",
            MAX_SOURCE_BYTES
        );
    }

    let mut warnings = source_http_warnings
        .lock()
        .map(|warnings| warnings.clone())
        .unwrap_or_default();
    let mut fetch_failure_groups = source_fetch_failures
        .lock()
        .map(|failures| {
            failures
                .iter()
                .map(|(reason, count)| (*reason, *count))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    fetch_failure_groups.sort_unstable_by_key(|(reason, _)| *reason);
    for (reason, count) in fetch_failure_groups {
        println!("[WARN] [Sources] Fetch failures | {reason}: {count}");
    }

    if !warnings.is_empty() {
        warnings.sort_unstable();

        let mut grouped = HashMap::<u16, Vec<(usize, String)>>::new();
        for (source_number, status_code, host) in warnings {
            grouped
                .entry(status_code)
                .or_default()
                .push((source_number, host));
        }

        let mut groups = grouped.into_iter().collect::<Vec<_>>();
        groups.sort_unstable_by_key(|(status_code, _)| *status_code);

        for (status_code, mut source_entries) in groups {
            source_entries.sort_unstable_by_key(|(source_number, _)| *source_number);
            let reason = reqwest::StatusCode::from_u16(status_code)
                .ok()
                .and_then(|status| status.canonical_reason())
                .unwrap_or("UNKNOWN")
                .to_ascii_uppercase();
            let source_count = source_entries.len();
            let sources = source_entries
                .iter()
                .take(8)
                .map(|(number, host)| format!("#{number} ({host})"))
                .collect::<Vec<_>>()
                .join(", ");
            let suffix = if source_count > 8 { ", ..." } else { "" };

            let severity = source_http_status_severity(status_code);
            if matches!(status_code, 404 | 410) {
                println!(
                    "[{severity}] [Sources] HTTP {status_code} {reason} | Observed: {source_count} | Consecutive confirmation required before quarantine | Samples: {sources}{suffix}"
                );
            } else {
                println!(
                    "[{severity}] [Sources] HTTP {status_code} {reason} | Failed: {source_count} | Samples: {sources}{suffix}"
                );
            }
        }
    }

    let mut deduped = HashMap::<String, (String, HashSet<usize>)>::new();
    for (_, (config, source_indices)) in source_configs {
        let config = percent_encode_emoji_characters(&config);
        let key = dedup_key(&config);
        let entry = deduped
            .entry(key)
            .or_insert_with(|| (config.clone(), HashSet::new()));
        entry.1.extend(source_indices);
    }

    let mut config_sources = deduped.into_values().collect::<HashMap<_, _>>();
    prune_inactive_observation_history(&active_set, &source_health, &config_sources, &sources);
    let mut configs = config_sources.keys().cloned().collect::<Vec<_>>();
    configs.sort_unstable();

    let mut compatibility_rejections = HashMap::<String, &'static str>::new();
    let mut pipeline_events = Vec::with_capacity(
        configs
            .len()
            .min(MAX_MAIN_OBSERVATION_CANDIDATES)
            .saturating_mul(6),
    );
    for config in configs.iter().take(MAX_MAIN_OBSERVATION_CANDIDATES) {
        let source_set = config_sources
            .get(config)
            .map(|source_indices| {
                source_indices
                    .iter()
                    .filter_map(|index| sources.get(*index).cloned())
                    .collect::<HashSet<_>>()
            })
            .unwrap_or_default();
        pipeline_events.push(RuntimeObservationEvent::new(
            config,
            Some(&source_set),
            ObservationStage::SourceDiscovery,
            ObservationOutcome::Pass,
            TargetHealth::NotEvaluated,
            None,
            Some(EvidenceKind::DirectProbe),
        ));
        pipeline_events.push(RuntimeObservationEvent::new(
            config,
            Some(&source_set),
            ObservationStage::Parse,
            ObservationOutcome::Pass,
            TargetHealth::NotEvaluated,
            None,
            Some(EvidenceKind::DirectProbe),
        ));

        let reason = cheap_compatibility_rejection_reason(config);
        if let Some(reason) = reason {
            compatibility_rejections.insert(config.clone(), reason);
        }
        let (outcome, failure_category) = match reason {
            Some(reason) => (
                ObservationOutcome::Fail,
                Some(compatibility_failure_category(reason)),
            ),
            None => (ObservationOutcome::Pass, None),
        };
        let mut event = RuntimeObservationEvent::new(
            config,
            Some(&source_set),
            ObservationStage::ProtocolCompatibility,
            outcome,
            TargetHealth::NotEvaluated,
            failure_category,
            None,
        );
        event.backend = Some(observation_backend_for_config(config));
        pipeline_events.push(event);
        if reason.is_some() {
            for stage in [
                ObservationStage::TransportReachability,
                ObservationStage::CandidateEligibility,
                ObservationStage::HttpHandshake,
            ] {
                pipeline_events.push(RuntimeObservationEvent::new(
                    config,
                    Some(&source_set),
                    stage,
                    ObservationOutcome::NotTested,
                    TargetHealth::NotEvaluated,
                    None,
                    None,
                ));
            }
        }
    }
    write_runtime_observations(pipeline_events);

    let before_cheap_compatibility = configs.len();
    let mut cheap_rejection_records = Vec::<Value>::new();
    configs.retain(|config| {
        let Some(reason) = compatibility_rejections.get(config).copied() else {
            return true;
        };
        let source_count = config_sources.get(config).map(HashSet::len).unwrap_or(0);
        cheap_rejection_records.push(compatibility_rejection_artifact_record(
            config,
            reason,
            source_count,
        ));
        config_sources.remove(config);
        false
    });
    write_compatibility_rejection_artifact(&cheap_rejection_records);
    let cheaply_rejected = before_cheap_compatibility.saturating_sub(configs.len());
    if cheaply_rejected > 0 {
        println!(
            "[INFO] [Compatibility] Rejected {} collected configs by cheap compatibility screening",
            cheaply_rejected
        );
    }

    let deferred_candidates = configs
        .iter()
        .filter(|config| needs_deferred_transport_validation(config))
        .filter(|config| is_locally_supported_config(config))
        .cloned()
        .collect::<Vec<_>>();

    let collected_before_global_cap = configs.len();
    configs = cap_configs_globally(configs, MAX_COLLECTED_CONFIGS, &config_sources);

    let retained_configs = configs.iter().cloned().collect::<HashSet<_>>();
    config_sources.retain(|config, _| retained_configs.contains(config));
    let mut deferred_transport_candidates = deferred_candidates
        .into_iter()
        .filter(|config| retained_configs.contains(config))
        .collect::<Vec<_>>();

    if collected_before_global_cap > MAX_COLLECTED_CONFIGS {
        println!(
            "[INFO] [Collection] Global cap: 30k | {} configs",
            collected_before_global_cap
        );
    }

    configs.sort_unstable();
    let unnamed_configs = configs;
    let named_configs = assign_config_names(unnamed_configs.clone());
    let mut named_config_sources = HashMap::<String, HashSet<String>>::new();

    for (config, named) in unnamed_configs.into_iter().zip(named_configs.into_iter()) {
        let source_indices = config_sources.remove(&config).unwrap_or_default();
        let sources_for_config = source_indices
            .into_iter()
            .filter_map(|source_index| sources.get(source_index).cloned())
            .collect::<HashSet<_>>();
        named_config_sources.insert(named, sources_for_config);
    }

    let all_candidate_sources = named_config_sources.clone();
    configs = named_config_sources.keys().cloned().collect::<Vec<_>>();

    if configs.is_empty() {
        return Err("no proxy configurations were collected".into());
    }

    configs.sort_unstable();

    let mut scheme_counts: HashMap<String, usize> = HashMap::new();

    for config in &configs {
        let scheme = config_scheme(config);
        let scheme = if scheme == "hy2" {
            "hysteria2".to_string()
        } else {
            scheme
        };

        *scheme_counts.entry(scheme).or_insert(0usize) += 1;
    }

    let mut scheme_counts = scheme_counts.into_iter().collect::<Vec<_>>();
    scheme_counts.sort();

    let summary = scheme_counts
        .iter()
        .map(|(scheme, count)| format!("{} {count}", scheme.to_ascii_uppercase()))
        .collect::<Vec<_>>()
        .join(" | ");
    println!("[INFO] [Protocols] {summary}");

    let all_path = output_dir.join("all.txt");

    let (tcp_config_count, unique_tcp_endpoints) = {
        let groups = tcp_endpoint_groups(&configs);
        (groups.values().map(Vec::len).sum::<usize>(), groups.len())
    };
    let non_tcp_transport_count = configs
        .iter()
        .filter(|config| {
            is_kcp_transport_config(config)
                || is_quic_transport_config(config)
                || matches!(
                    config_scheme(config).as_str(),
                    "hysteria" | "hysteria2" | "hy2" | "tuic" | "wg"
                )
        })
        .count();

    println!(
        "[INFO] [Transport] Plan | {} Configs | TCP {} Configs → {} unique | Non-TCP {}",
        configs.len(),
        tcp_config_count,
        unique_tcp_endpoints,
        non_tcp_transport_count
    );

    let transport_results = test_transport_configs(&configs).await;
    write_transport_observations(&configs, &transport_results, &named_config_sources).await;
    let reachable_probes = transport_results
        .iter()
        .filter(|result| matches!(result, TransportProbeResult::Pass(_)))
        .count();

    println!(
        "[INFO] [Transport] Complete | {} Configs | {} Reachable",
        configs.len(),
        reachable_probes
    );

    let transport_reachable_configs = transport_results
        .iter()
        .copied()
        .zip(configs.iter())
        .filter_map(|(result, config)| match result {
            TransportProbeResult::Pass(latency) => Some((config.clone(), latency)),
            TransportProbeResult::Fail(_)
            | TransportProbeResult::NotTested
            | TransportProbeResult::Unknown(_) => None,
        })
        .collect::<Vec<_>>();

    let mut transport_tested_by_source = sources
        .iter()
        .cloned()
        .map(|source| (source, 0usize))
        .collect::<HashMap<_, _>>();
    let mut reachable_by_source = transport_tested_by_source.clone();

    for config in &configs {
        if let Some(sources_for_config) = named_config_sources.get(config) {
            for source in sources_for_config {
                *transport_tested_by_source
                    .entry(source.clone())
                    .or_default() += 1;
            }
        }
    }

    for (config, _) in &transport_reachable_configs {
        if let Some(sources_for_config) = named_config_sources.get(config) {
            for source in sources_for_config {
                *reachable_by_source.entry(source.clone()).or_default() += 1;
            }
        }
    }

    proxyrift::source_discovery::record_transport_results(
        &transport_tested_by_source,
        &reachable_by_source,
    )
    .await?;

    if transport_reachable_configs.is_empty() && deferred_transport_candidates.is_empty() {
        write_runtime_observations(not_tested_runtime_events(
            &configs,
            &named_config_sources,
            ObservationStage::CandidateEligibility,
        ));
        write_runtime_observations(not_tested_runtime_events(
            &configs,
            &named_config_sources,
            ObservationStage::HttpHandshake,
        ));
        let mut observation_candidate_configs =
            compatibility_rejections.keys().cloned().collect::<Vec<_>>();
        observation_candidate_configs.extend(configs.iter().cloned());
        let mut downstream_not_tested_events = Vec::new();
        append_light_downstream_not_tested_events(
            &mut downstream_not_tested_events,
            &observation_candidate_configs,
            &HashMap::new(),
            &HashSet::new(),
            &named_config_sources,
        );
        write_runtime_observations(downstream_not_tested_events);
        println!(
            "[WARN] No usable configs remained after transport-aware reachability and compatibility screening."
        );

        diagnose_configs(&configs).await;
        return Err("no usable configs remained after transport-aware screening".into());
    }

    let mut http_handshake_candidates = transport_reachable_configs
        .iter()
        .map(|(config, _)| config.clone())
        .chain(deferred_transport_candidates.iter().cloned())
        .collect::<Vec<_>>();
    let mut seen_http_candidates = HashSet::with_capacity(http_handshake_candidates.len());
    http_handshake_candidates.retain(|config| seen_http_candidates.insert(dedup_key(config)));
    let http_candidate_keys = http_handshake_candidates
        .iter()
        .map(|config| dedup_key(config))
        .collect::<HashSet<_>>();

    let mut eligibility_events =
        Vec::with_capacity(configs.len().min(MAX_MAIN_OBSERVATION_CANDIDATES));
    for config in configs.iter().take(MAX_MAIN_OBSERVATION_CANDIDATES) {
        let eligible = http_candidate_is_eligible(config, &http_candidate_keys);
        let event = RuntimeObservationEvent::new(
            config,
            named_config_sources.get(config),
            ObservationStage::CandidateEligibility,
            if eligible {
                ObservationOutcome::Pass
            } else {
                ObservationOutcome::NotTested
            },
            TargetHealth::NotEvaluated,
            None,
            None,
        );
        eligibility_events.push(event);
    }
    write_runtime_observations(eligibility_events);

    let unique_http_probe_count = http_handshake_candidates
        .iter()
        .map(|config| dedup_key(config))
        .collect::<HashSet<_>>()
        .len();
    println!(
        "[INFO] [HTTP handshake] Plan | {} candidate variants | {} unique probe identities | Target: {} | Timeout: {}s | Max latency: {}ms",
        http_handshake_candidates.len(),
        unique_http_probe_count,
        HTTP_HANDSHAKE_TARGET,
        HTTP_HANDSHAKE_TIMEOUT_SECS,
        HTTP_HANDSHAKE_MAX_LATENCY_MS
    );

    let http_health_targets = [HTTP_HANDSHAKE_TARGET, HTTP_HANDSHAKE_FALLBACK_TARGET];
    let (http_target_health, http_probe_results) = tokio::join!(
        inspect_target_health(&http_health_targets),
        test_http_handshakes(&http_handshake_candidates),
    );
    let http_probe_results = match http_probe_results {
        Ok((results, passed)) => {
            let mut events = Vec::with_capacity(
                http_handshake_candidates
                    .len()
                    .min(MAX_MAIN_OBSERVATION_RECORDS),
            );
            for config in http_handshake_candidates
                .iter()
                .take(MAX_MAIN_OBSERVATION_CANDIDATES)
            {
                let metrics = results.get(config).filter(|metrics| {
                    metrics.successes > 0 && !metrics.successful_targets.is_empty()
                });
                let valid_latency_metrics = metrics
                    .filter(|metrics| metrics.median_ms.is_finite() && metrics.median_ms >= 0.0);
                let passed = valid_latency_metrics
                    .is_some_and(|metrics| metrics.median_ms <= HTTP_HANDSHAKE_MAX_LATENCY_MS);
                let hard_latency_failure = valid_latency_metrics
                    .is_some_and(|metrics| metrics.median_ms > HTTP_HANDSHAKE_MAX_LATENCY_MS);
                let classification = classify_http_handshake_observation(
                    true,
                    passed,
                    hard_latency_failure,
                    &http_target_health,
                );
                let mut event = RuntimeObservationEvent::new(
                    config,
                    named_config_sources.get(config),
                    ObservationStage::HttpHandshake,
                    classification.outcome,
                    classification.target_health,
                    classification.failure_category,
                    Some(EvidenceKind::DirectProbe),
                );
                event.backend = Some(observation_backend_for_config(config));
                event.probe_profile = Some(ProbeProfile::HttpHandshake204);
                attach_target_health_metadata(&mut event, &http_target_health);
                if let Some(metrics) = metrics {
                    let used_fallback = metrics
                        .successful_targets
                        .iter()
                        .any(|target| target.as_str() == HTTP_HANDSHAKE_FALLBACK_TARGET);
                    event.target_profile = if used_fallback {
                        TargetProfile::HttpHandshakeFallback
                    } else {
                        TargetProfile::HttpHandshakePrimary
                    };
                    event.probe_profile = Some(if used_fallback {
                        ProbeProfile::HttpFallback204
                    } else {
                        ProbeProfile::HttpHandshake204
                    });
                    event.attempts = u32::try_from(metrics.attempts).unwrap_or(u32::MAX);
                    event.successes = if classification.outcome == ObservationOutcome::Pass {
                        u32::try_from(metrics.successes).unwrap_or(u32::MAX)
                    } else {
                        0
                    };
                    event.median_latency_ms = (metrics.median_ms.is_finite()
                        && metrics.median_ms >= 0.0)
                        .then_some(metrics.median_ms);
                    event.jitter_ms = (metrics.jitter_ms.is_finite() && metrics.jitter_ms >= 0.0)
                        .then_some(metrics.jitter_ms);
                }
                events.push(event);
            }
            append_http_handshake_not_tested_events(
                &mut events,
                &configs,
                &http_candidate_keys,
                &named_config_sources,
            );
            (results, passed, events)
        }
        Err(_) => {
            let mut events = http_handshake_candidates
                .iter()
                .take(MAX_MAIN_OBSERVATION_CANDIDATES)
                .map(|config| {
                    let classification = classify_http_handshake_observation(
                        true,
                        false,
                        false,
                        &http_target_health,
                    );
                    let mut event = RuntimeObservationEvent::new(
                        config,
                        named_config_sources.get(config),
                        ObservationStage::HttpHandshake,
                        classification.outcome,
                        classification.target_health,
                        classification.failure_category,
                        Some(EvidenceKind::DirectProbe),
                    );
                    event.backend = Some(observation_backend_for_config(config));
                    event.probe_profile = Some(ProbeProfile::HttpHandshake204);
                    attach_target_health_metadata(&mut event, &http_target_health);
                    event
                })
                .collect::<Vec<_>>();
            append_http_handshake_not_tested_events(
                &mut events,
                &configs,
                &http_candidate_keys,
                &named_config_sources,
            );
            let mut observation_candidate_configs =
                compatibility_rejections.keys().cloned().collect::<Vec<_>>();
            observation_candidate_configs.extend(configs.iter().cloned());
            append_light_downstream_not_tested_events(
                &mut events,
                &observation_candidate_configs,
                &HashMap::new(),
                &HashSet::new(),
                &named_config_sources,
            );
            write_runtime_observations(events);
            return Err("HTTP-handshake validation could not complete".into());
        }
    };
    let (http_probe_results, singbox_http_passed_keys, http_observation_events) =
        http_probe_results;
    let mut http_latency_by_key = HashMap::<String, u64>::with_capacity(http_probe_results.len());
    for (config, metrics) in &http_probe_results {
        if metrics.median_ms.is_finite() && metrics.median_ms <= HTTP_HANDSHAKE_MAX_LATENCY_MS {
            http_latency_by_key
                .insert(dedup_key(config), metrics.median_ms.max(0.0).round() as u64);
        }
    }

    let mut ranked_working_configs = http_handshake_candidates
        .iter()
        .filter_map(|config| {
            http_latency_by_key
                .get(&dedup_key(config))
                .map(|latency| (config.clone(), *latency))
        })
        .collect::<Vec<_>>();

    if ranked_working_configs.is_empty() {
        write_runtime_observations(http_observation_events);
        println!(
            "[WARN] No configs passed the HTTP handshake reachability check; preserving existing published subscriptions."
        );
        return Err("no configs remained after HTTP handshake validation".into());
    }

    println!(
        "[INFO] [HTTP handshake] Complete | {} unique probe identities | {} candidate configs passed | Target: {} | Timeout: {}s",
        unique_http_probe_count,
        ranked_working_configs.len(),
        HTTP_HANDSHAKE_TARGET,
        HTTP_HANDSHAKE_TIMEOUT_SECS
    );

    let speed_ranking_candidates = ranked_working_configs
        .iter()
        .map(|(config, _)| config.clone())
        .collect::<Vec<_>>();
    let speed_ranking = match SpeedRankingScores::train_and_score(&speed_ranking_candidates) {
        Ok(scores) => {
            println!(
                "[INFO] [Speed ranking] Post-handshake candidate model | Trained: {} | Candidates: {}",
                scores.trained(),
                speed_ranking_candidates.len()
            );
            scores
        }
        Err(error) => {
            println!("[WARN] [Speed ranking] Candidate ranking unavailable: {error}");
            SpeedRankingScores::default()
        }
    };

    write_runtime_observations_with_speed_ranking(http_observation_events, Some(&speed_ranking));

    ranked_working_configs.sort_unstable_by(|(config_a, latency_a), (config_b, latency_b)| {
        speed_ranking
            .score(config_b)
            .total_cmp(&speed_ranking.score(config_a))
            .then_with(|| latency_a.cmp(latency_b))
            .then_with(|| config_a.cmp(config_b))
    });

    let http_passed_keys = ranked_working_configs
        .iter()
        .map(|(config, _)| dedup_key(config))
        .collect::<HashSet<_>>();
    deferred_transport_candidates.retain(|config| http_passed_keys.contains(&dedup_key(config)));

    let light_candidates = light_candidate_configs(&ranked_working_configs);

    let selected_light_candidates = light_candidates.iter().cloned().collect::<HashSet<_>>();
    deferred_transport_candidates.retain(|config| selected_light_candidates.contains(config));

    let mut light_source_map = serde_json::Map::new();
    for config in &light_candidates {
        let sources_for_config = named_config_sources
            .get(config)
            .or_else(|| all_candidate_sources.get(config))
            .cloned()
            .unwrap_or_default();
        let mut sources_for_config = sources_for_config.into_iter().collect::<Vec<_>>();
        sources_for_config.sort_unstable();
        light_source_map.insert(
            config.clone(),
            Value::Array(
                sources_for_config
                    .into_iter()
                    .map(Value::String)
                    .collect::<Vec<_>>(),
            ),
        );
    }

    let source_map_path = output_dir.join(".source-config-map.json");
    let source_map = serde_json::to_string_pretty(&Value::Object(light_source_map))?;
    write_atomic(&source_map_path, format!("{source_map}\n")).await?;

    let light_candidates_path = output_dir.join(".light-candidates.txt");

    let light_candidates_subscription = if light_candidates.is_empty() {
        String::new()
    } else {
        format!("{}\n", light_candidates.join("\n"))
    };

    write_atomic(&light_candidates_path, light_candidates_subscription).await?;

    let mut light_candidate_http_metrics = serde_json::Map::new();
    for config in &light_candidates {
        let identity = dedup_key(config);
        if singbox_http_passed_keys.contains(&identity)
            && let Some(latency) = http_latency_by_key.get(&identity)
        {
            light_candidate_http_metrics.insert(config.clone(), Value::from(*latency));
        }
    }
    let light_candidate_http_metrics_path = output_dir.join(".light-candidates-http.json");
    let light_candidate_http_metrics_json =
        serde_json::to_string_pretty(&Value::Object(light_candidate_http_metrics))?;
    write_atomic(
        &light_candidate_http_metrics_path,
        format!("{light_candidate_http_metrics_json}\n"),
    )
    .await?;

    let deferred_candidates_path = output_dir.join(".deferred-transport-candidates.txt");
    let deferred_subscription = if deferred_transport_candidates.is_empty() {
        String::new()
    } else {
        format!("{}\n", deferred_transport_candidates.join("\n"))
    };
    write_atomic(&deferred_candidates_path, deferred_subscription).await?;

    let light_pool_working_configs = light_candidates
        .iter()
        .filter_map(|config| {
            http_latency_by_key
                .get(&dedup_key(config))
                .map(|latency| (config.clone(), *latency))
        })
        .collect::<Vec<_>>();
    let working_configs = select_all_candidates(&light_pool_working_configs, &[]);

    let all_subscription = if working_configs.is_empty() {
        String::new()
    } else {
        format!("{}\n", working_configs.join("\n"))
    };

    write_atomic(&all_path, all_subscription).await?;

    let all_unique_endpoints = working_configs
        .iter()
        .filter_map(|config| endpoint(config))
        .collect::<HashSet<_>>()
        .len();
    let all_diversity_keys = working_configs
        .iter()
        .filter_map(|config| endpoint_diversity_keys(config))
        .collect::<Vec<_>>();
    let all_unique_hosts = all_diversity_keys
        .iter()
        .map(|(host, _)| host.clone())
        .collect::<HashSet<_>>()
        .len();
    let all_unique_ip_networks = all_diversity_keys
        .iter()
        .filter_map(|(_, network)| network.clone())
        .collect::<HashSet<_>>()
        .len();

    println!(
        "[INFO] [Collection] Complete | Light candidates: {} | All configs: {}/{} | Unique endpoints: {} | Hosts: {} | IP networks: {}",
        light_candidates.len(),
        working_configs.len(),
        MAX_ALL_CONFIGS,
        all_unique_endpoints,
        all_unique_hosts,
        all_unique_ip_networks
    );

    Ok(())
}

fn append_limited_chunk(body: &mut Vec<u8>, chunk: &[u8]) -> bool {
    if chunk.len() > MAX_SOURCE_BYTES.saturating_sub(body.len()) {
        return false;
    }

    body.extend_from_slice(chunk);
    true
}

async fn read_source_body(mut response: reqwest::Response) -> Result<Vec<u8>, SourceBodyError> {
    let mut body = Vec::new();

    while let Some(chunk) = response.chunk().await.map_err(|_| SourceBodyError::Read)? {
        if !append_limited_chunk(&mut body, &chunk) {
            return Err(SourceBodyError::TooLarge(
                body.len().saturating_add(chunk.len()),
            ));
        }
    }

    Ok(body)
}

fn project_root() -> Result<PathBuf, Box<dyn std::error::Error + Send + Sync>> {
    let cwd = env::current_dir()?;

    if cwd.join("sources.txt").is_file() {
        return Ok(cwd);
    }

    let exe = env::current_exe()?;

    for ancestor in exe.ancestors() {
        if ancestor.join("sources.txt").is_file() {
            return Ok(ancestor.to_path_buf());
        }
    }

    for ancestor in exe.ancestors() {
        if ancestor.join("Cargo.toml").is_file() {
            return Ok(ancestor.to_path_buf());
        }
    }

    Err("failed to determine project root".into())
}

fn cap_configs_globally(
    configs: Vec<String>,
    cap: usize,
    source_map: &HashMap<String, HashSet<usize>>,
) -> Vec<String> {
    if configs.len() <= cap {
        return configs;
    }

    let target = cap.min(configs.len());
    let mut ranked = configs;
    ranked.sort_unstable_by(|a, b| {
        source_map
            .get(b)
            .map(HashSet::len)
            .unwrap_or(0)
            .cmp(&source_map.get(a).map(HashSet::len).unwrap_or(0))
            .then_with(|| config_scheme(a).cmp(&config_scheme(b)))
            .then_with(|| a.cmp(b))
    });

    let mut selected = Vec::with_capacity(target);
    let mut selected_set = HashSet::with_capacity(target);
    let mut selected_endpoints = HashSet::<(String, u16)>::new();

    let add = |config: &String,
               selected: &mut Vec<String>,
               selected_set: &mut HashSet<String>,
               selected_endpoints: &mut HashSet<(String, u16)>| {
        if selected.len() >= target || !selected_set.insert(config.clone()) {
            return;
        }
        if let Some(ep) = endpoint(config) {
            selected_endpoints.insert(ep);
        }
        selected.push(config.clone());
    };

    let mut schemes = ranked
        .iter()
        .map(|config| config_scheme(config))
        .collect::<Vec<_>>();
    schemes.sort_unstable();
    schemes.dedup();

    for scheme in schemes {
        let Some(config) = ranked
            .iter()
            .find(|config| config_scheme(config) == scheme && !selected_set.contains(*config))
        else {
            continue;
        };
        add(
            config,
            &mut selected,
            &mut selected_set,
            &mut selected_endpoints,
        );
        if selected.len() >= target {
            break;
        }
    }

    if selected.len() < target {
        for config in &ranked {
            if selected.len() >= target {
                break;
            }
            if selected_set.contains(config) {
                continue;
            }

            let new_endpoint = endpoint(config)
                .map(|ep| !selected_endpoints.contains(&ep))
                .unwrap_or(true);

            if new_endpoint {
                add(
                    config,
                    &mut selected,
                    &mut selected_set,
                    &mut selected_endpoints,
                );
            }
        }
    }

    for config in &ranked {
        if selected.len() >= target {
            break;
        }
        add(
            config,
            &mut selected,
            &mut selected_set,
            &mut selected_endpoints,
        );
    }

    selected.sort_unstable();
    selected
}

async fn load_sources(
    path: &Path,
) -> Result<Vec<String>, Box<dyn std::error::Error + Send + Sync>> {
    let content = fs::read_to_string(path).await?;

    let mut seen = HashSet::new();

    Ok(content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter(|line| seen.insert(*line))
        .map(ToOwned::to_owned)
        .collect())
}
async fn load_sources_if_exists(
    path: &Path,
) -> Result<Vec<String>, Box<dyn std::error::Error + Send + Sync>> {
    match fs::read_to_string(path).await {
        Ok(content) => {
            let mut seen = HashSet::new();
            Ok(content
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
                .filter(|line| seen.insert(*line))
                .map(ToOwned::to_owned)
                .collect())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error.into()),
    }
}

fn source_content_fingerprint(content: &str) -> String {
    Blake2b::<U32>::digest(content.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn config_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();

    PATTERN.get_or_init(|| {
        Regex::new(
            r#"(?i)(?:vmess|vless|trojan|ss|socks(?:4a?|5h?)?|hysteria|hysteria2|hy2|tuic|wg|http)://[^\s<>"']+"#,
        )
        .expect("config regex must compile")
    })
}

fn split_concatenated_configs(config: &str) -> Vec<&str> {
    if normalize_config(config).is_some() {
        return vec![config];
    }

    const SCHEMES: &[&str] = &[
        "vmess://",
        "vless://",
        "trojan://",
        "ss://",
        "socks://",
        "socks4://",
        "socks4a://",
        "socks5://",
        "socks5h://",
        "hysteria://",
        "hysteria2://",
        "hy2://",
        "tuic://",
        "wg://",
        "http://",
    ];

    let mut matches = Vec::new();

    for index in 1..config.len() {
        if !config.is_char_boundary(index) {
            continue;
        }

        for scheme in SCHEMES {
            if config[index..].len() >= scheme.len()
                && config.is_char_boundary(index + scheme.len())
                && config[index..index + scheme.len()].eq_ignore_ascii_case(scheme)
            {
                matches.push((index, scheme.len()));
            }
        }
    }

    matches.sort_unstable_by_key(|(index, length)| (*index, std::cmp::Reverse(*length)));

    let mut starts = vec![0];
    let mut previous_end = SCHEMES
        .iter()
        .find(|scheme| {
            config
                .get(..scheme.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(scheme))
        })
        .map(|scheme| scheme.len())
        .unwrap_or_default();

    for (index, length) in matches {
        if index >= previous_end {
            starts.push(index);
            previous_end = index + length;
        }
    }

    starts
        .windows(2)
        .map(|pair| &config[pair[0]..pair[1]])
        .chain(starts.last().map(|&start| &config[start..]))
        .collect()
}
fn collect_config_candidates(text: &str, pattern: &Regex, found: &mut HashSet<String>) {
    for capture in pattern.find_iter(text) {
        for candidate in split_concatenated_configs(capture.as_str()) {
            if let Some(config) = normalize_config(candidate) {
                found.insert(config);
                if found.len() >= MAX_CONFIGS_PER_SOURCE {
                    return;
                }
            }
        }
    }
}

fn extract_configs(text: &str) -> Vec<String> {
    let text = decode_html_entities(text);
    let pattern = config_pattern();
    let mut found = HashSet::new();

    collect_config_candidates(&text, pattern, &mut found);

    if found.len() < MAX_CONFIGS_PER_SOURCE {
        for decoded in decode_base64_variants(&text) {
            collect_config_candidates(&decoded, pattern, &mut found);
            if found.len() >= MAX_CONFIGS_PER_SOURCE {
                break;
            }
        }
    }

    let mut configs = found.into_iter().collect::<Vec<_>>();
    configs.sort_unstable();
    configs
}

fn add_source_config(
    source_configs: &mut HashMap<String, (String, HashSet<usize>)>,
    priorities: &mut BinaryHeap<([u8; 32], String)>,
    config: String,
    source_index: usize,
    limit: usize,
) {
    if limit == 0 {
        return;
    }

    let normalized = percent_encode_emoji_characters(&config);
    let identity = dedup_key(&normalized);

    if let Some((existing_config, source_indices)) = source_configs.get_mut(&identity) {
        source_indices.insert(source_index);
        if config.as_str() < existing_config.as_str() {
            *existing_config = config;
        }
        return;
    }

    let digest = Blake2b::<U32>::digest(identity.as_bytes());
    let mut priority = [0u8; 32];
    priority.copy_from_slice(&digest[..]);

    if source_configs.len() >= limit {
        let replace_worst = priorities
            .peek()
            .is_some_and(|(worst_priority, worst_identity)| {
                priority < *worst_priority
                    || (priority == *worst_priority && identity < *worst_identity)
            });
        if !replace_worst {
            return;
        }
        let Some((_, evicted_identity)) = priorities.pop() else {
            return;
        };
        source_configs.remove(&evicted_identity);
    }

    priorities.push((priority, identity.clone()));
    source_configs.insert(identity, (config, HashSet::from([source_index])));
}

fn add_changed_stale_probe_configs(
    configs: Vec<String>,
    source_index: usize,
    previous_fingerprint: Option<&str>,
    current_fingerprint: Option<&str>,
    candidates: &mut HashMap<String, (String, HashSet<usize>)>,
    priorities: &mut BinaryHeap<([u8; 32], String)>,
) -> bool {
    if !content_fingerprint_changed(previous_fingerprint, current_fingerprint) {
        return false;
    }

    for config in configs {
        add_source_config(
            candidates,
            priorities,
            config,
            source_index,
            MAX_STALE_PROBE_CONFIGS,
        );
    }

    true
}

fn lowercase_scheme(config: &str) -> String {
    match config.split_once("://") {
        Some((scheme, rest)) => format!("{}://{}", scheme.to_ascii_lowercase(), rest),
        None => config.to_string(),
    }
}

fn has_explicit_port(config: &str) -> bool {
    let Some(rest) = config.split_once("://").map(|(_, rest)| rest) else {
        return false;
    };

    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");

    let host_port = authority
        .rsplit_once('@')
        .map(|(_, host)| host)
        .unwrap_or(authority);

    let port = if let Some(stripped) = host_port.strip_prefix('[') {
        stripped
            .split_once(']')
            .and_then(|(_, remainder)| remainder.strip_prefix(':'))
    } else {
        host_port.rsplit_once(':').map(|(_, port)| port)
    };

    matches!(port, Some(port) if !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()))
}

fn normalize_config(config: &str) -> Option<String> {
    let config = lowercase_scheme(&trim_config(config));
    if config
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return None;
    }

    if has_invalid_percent_escapes(&config) || has_bracketed_ipv4_host(&config) {
        return None;
    }

    let scheme = config_scheme(&config);

    if !matches!(
        scheme.as_str(),
        "vless"
            | "vmess"
            | "trojan"
            | "ss"
            | "hysteria"
            | "hysteria2"
            | "hy2"
            | "tuic"
            | "wg"
            | "socks"
            | "socks4"
            | "socks4a"
            | "socks5"
            | "socks5h"
            | "http"
    ) {
        return None;
    }

    if scheme == "vmess" {
        return normalize_vmess(&config);
    }

    if matches!(scheme.as_str(), "hysteria2" | "hy2") {
        return normalize_hysteria2(&config);
    }

    let Ok(url) = Url::parse(&config) else {
        return None;
    };

    let needs_port = scheme != "ss" || !url.username().is_empty();

    if needs_port && !has_explicit_port(&config) {
        return None;
    }

    if scheme == "vless" {
        return normalize_vless(&config, &url);
    }

    if let Some(host) = url.host_str() {
        let bare = host.trim_start_matches('[').trim_end_matches(']');

        if bare.contains(':') && bare.parse::<Ipv6Addr>().is_err() {
            return None;
        }
    }

    if scheme == "ss" {
        return normalize_shadowsocks(&config, &url);
    }

    if url.query_pairs().any(|(key, value)| {
        (key.eq_ignore_ascii_case("fp") || key.eq_ignore_ascii_case("fingerprint"))
            && value.eq_ignore_ascii_case("unsafe")
    }) {
        return None;
    }

    Some(config)
}

fn dedup_key(config: &str) -> String {
    if config_scheme(config) == "vmess" {
        let encoded = config
            .split_once("://")
            .map(|(_, rest)| rest.split('#').next().unwrap_or(rest).trim());

        if let Some(decoded) = encoded.and_then(decode_vmess_payload)
            && let Ok(Value::Object(mut object)) = serde_json::from_str::<Value>(&decoded)
        {
            object.remove("ps");
            return format!("vmess://{}", Value::Object(object));
        }
    }

    config.split('#').next().unwrap_or(config).to_string()
}

const COMPATIBILITY_DIAGNOSTIC_VALUE_LIMIT: usize = 120;

fn compatibility_diagnostic_value(key: &str, value: &str) -> Value {
    let key = key.to_ascii_lowercase();
    if matches!(
        key.as_str(),
        "seed"
            | "uuid"
            | "id"
            | "password"
            | "auth"
            | "obfs-password"
            | "pbk"
            | "publickey"
            | "public_key"
            | "sid"
            | "key"
    ) {
        return serde_json::json!({ "present": !value.trim().is_empty() });
    }

    if key == "plugin" {
        return proxyrift::validator::compatibility_shadowsocks_plugin_diagnostics(value);
    }

    let value = value.trim();
    serde_json::json!({
        "value": value.chars().take(COMPATIBILITY_DIAGNOSTIC_VALUE_LIMIT).collect::<String>(),
        "truncated": value.chars().count() > COMPATIBILITY_DIAGNOSTIC_VALUE_LIMIT,
    })
}

fn compatibility_diagnostic_fields(config: &str) -> Value {
    const VALUE_FIELDS: &[&str] = &[
        "flow",
        "type",
        "network",
        "security",
        "headertype",
        "header_type",
        "quicsecurity",
        "quicheader",
        "encryption",
        "protocol",
        "upmbps",
        "downmbps",
        "obfs",
        "obfs-protocol",
        "plugin",
        "net",
        "tls",
        "scy",
        "mode",
    ];
    const PRESENCE_FIELDS: &[&str] = &[
        "seed",
        "uuid",
        "id",
        "password",
        "auth",
        "obfs-password",
        "pbk",
        "publickey",
        "public_key",
        "sid",
        "key",
    ];

    let mut fields = BTreeMap::<String, Vec<Value>>::new();
    let mut add_field = |key: &str, value: &str| {
        let key = key.to_ascii_lowercase();
        if VALUE_FIELDS.contains(&key.as_str()) || PRESENCE_FIELDS.contains(&key.as_str()) {
            fields
                .entry(key.clone())
                .or_default()
                .push(compatibility_diagnostic_value(&key, value));
        }
    };

    if config_scheme(config) == "vmess" {
        if let Some(decoded) = config.split_once("://").and_then(|(_, payload)| {
            decode_vmess_payload(payload.split('#').next().unwrap_or(payload))
        }) && let Ok(Value::Object(object)) = serde_json::from_str::<Value>(&decoded)
        {
            for (key, value) in object {
                let value = match value {
                    Value::String(value) => value,
                    Value::Null => String::new(),
                    other => other.to_string(),
                };
                add_field(&key, &value);
            }
        }
    } else if let Ok(url) = Url::parse(config) {
        for (key, value) in url.query_pairs() {
            add_field(&key, &value);
        }
    }

    Value::Object(
        fields
            .into_iter()
            .map(|(key, values)| {
                let value = if values.len() == 1 {
                    values.into_iter().next().unwrap_or(Value::Null)
                } else {
                    Value::Array(values)
                };
                (key, value)
            })
            .collect(),
    )
}

fn compatibility_rejection_artifact_record(
    config: &str,
    reason: &str,
    source_count: usize,
) -> Value {
    let context = cheap_compatibility_rejection_context(config, reason);
    serde_json::json!({
        "reason": reason,
        "scheme": context.scheme,
        "transport": context.transport,
        "security": context.security,
        "detail": context.detail,
        "source_count": source_count,
        "fields": compatibility_diagnostic_fields(config),
    })
}

fn write_compatibility_rejection_artifact(records: &[Value]) {
    let directory = env::var("PROXYRIFT_TMP_DIR").unwrap_or_else(|_| "/tmp/proxyrift".to_string());
    if let Err(error) = std::fs::create_dir_all(&directory) {
        eprintln!("[WARN] Could not create compatibility diagnostics directory: {error}");
        return;
    }

    let jsonl = records
        .iter()
        .filter_map(|record| serde_json::to_string(record).ok())
        .collect::<Vec<_>>()
        .join("\n");
    let jsonl = if jsonl.is_empty() {
        String::new()
    } else {
        format!("{jsonl}\n")
    };
    let path = std::path::Path::new(&directory).join("compatibility-rejections.jsonl");
    if let Err(error) = std::fs::write(path, jsonl) {
        eprintln!("[WARN] Could not write compatibility diagnostics: {error}");
    }
}

fn has_invalid_percent_escapes(value: &str) -> bool {
    let bytes = value.as_bytes();

    for index in 0..bytes.len() {
        if bytes[index] != b'%' {
            continue;
        }

        if index + 2 >= bytes.len()
            || !bytes[index + 1].is_ascii_hexdigit()
            || !bytes[index + 2].is_ascii_hexdigit()
        {
            return true;
        }
    }

    false
}

fn has_bracketed_ipv4_host(config: &str) -> bool {
    let Some(authority) = config
        .split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
    else {
        return false;
    };

    let host_port = authority
        .rsplit_once('@')
        .map(|(_, host)| host)
        .unwrap_or(authority);

    let decoded = percent_decode_str(host_port).decode_utf8_lossy();

    let host = if let Some(stripped) = decoded.strip_prefix('[') {
        stripped.split_once(']').map(|(host, _)| host)
    } else {
        None
    };

    let Some(host) = host else {
        return false;
    };

    host.parse::<Ipv4Addr>().is_ok()
}

fn normalize_shadowsocks(config: &str, url: &Url) -> Option<String> {
    const METHODS: &[&str] = &[
        "2022-blake3-aes-128-gcm",
        "2022-blake3-aes-256-gcm",
        "2022-blake3-chacha20-poly1305",
        "aes-128-gcm",
        "aes-192-gcm",
        "aes-256-gcm",
        "aes-128-ctr",
        "aes-192-ctr",
        "aes-256-ctr",
        "aes-128-cfb",
        "aes-192-cfb",
        "aes-256-cfb",
        "rc4-md5",
        "chacha20-ietf",
        "xchacha20",
        "chacha20-ietf-poly1305",
        "xchacha20-ietf-poly1305",
        "none",
    ];

    fn supported(method: &str, methods: &[&str]) -> bool {
        methods
            .iter()
            .any(|candidate| method.eq_ignore_ascii_case(candidate))
    }

    if !url.username().is_empty() {
        let userinfo = percent_decode_str(url.username()).decode_utf8().ok()?;

        let method = if url.password().is_some() {
            userinfo.to_string()
        } else if let Some((method, _)) = userinfo.split_once(':') {
            method.to_string()
        } else {
            let decoded = decode_base64_string(&userinfo)?;
            decoded.split_once(':')?.0.to_string()
        };

        return supported(&method, METHODS).then(|| config.to_string());
    }

    let payload = config.split_once("://")?.1.split('#').next()?;

    if let Some((credentials, _remote)) = payload.rsplit_once('@') {
        let decoded = decode_base64_string(credentials)?;
        let method = decoded.split_once(':')?.0;

        return supported(method, METHODS).then(|| config.to_string());
    }

    let decoded = decode_base64_string(payload)?;
    let (credentials, _remote) = decoded.rsplit_once('@')?;
    let method = credentials.split_once(':')?.0;

    supported(method, METHODS).then(|| config.to_string())
}

fn valid_vless_encryption(value: &str) -> bool {
    let blocks = value.split('.').collect::<Vec<_>>();

    if blocks.len() < 4 || blocks[0] != "mlkem768x25519plus" {
        return false;
    }

    if !matches!(blocks[1], "native" | "xorpub" | "random") || !matches!(blocks[2], "1rtt" | "0rtt")
    {
        return false;
    }

    let mut has_key = false;

    if !blocks[3..].iter().all(|block| {
        if block.len() < 20 {
            return true;
        }

        let valid = matches!(
            URL_SAFE_NO_PAD.decode(block),
            Ok(bytes) if bytes.len() == 32 || bytes.len() == 1184
        );

        has_key |= valid;
        valid
    }) {
        return false;
    }

    has_key
}

fn normalize_vless(config: &str, url: &Url) -> Option<String> {
    let uuid = percent_decode_str(url.username()).decode_utf8().ok()?;

    if !is_uuid(uuid.as_ref()) {
        return None;
    }

    if url.query_pairs().any(|(key, value)| {
        (key.eq_ignore_ascii_case("fp") || key.eq_ignore_ascii_case("fingerprint"))
            && value.eq_ignore_ascii_case("unsafe")
    }) {
        return None;
    }

    if url.query_pairs().any(|(key, value)| {
        key.eq_ignore_ascii_case("security")
            && !value.trim().is_empty()
            && !matches!(
                value.to_ascii_lowercase().as_str(),
                "none" | "tls" | "reality"
            )
    }) {
        return None;
    }

    if url.query_pairs().any(|(key, value)| {
        key.eq_ignore_ascii_case("encryption")
            && !value.trim().is_empty()
            && !value.eq_ignore_ascii_case("none")
            && !valid_vless_encryption(value.as_ref())
    }) {
        return None;
    }

    if url.query_pairs().any(|(key, value)| {
        (key.eq_ignore_ascii_case("packetencoding") || key.eq_ignore_ascii_case("packet-encoding"))
            && !value.trim().is_empty()
            && !matches!(
                value.to_ascii_lowercase().as_str(),
                "xudp" | "packetaddr" | "none"
            )
    }) {
        return None;
    }

    if url
        .query_pairs()
        .any(|(key, _)| key.eq_ignore_ascii_case("fm"))
    {
        return None;
    }

    if is_invalid_vless_reality_public_key(url) {
        return None;
    }

    Some(config.to_string())
}

fn is_invalid_vless_reality_public_key(url: &Url) -> bool {
    let is_reality = url.query_pairs().any(|(key, value)| {
        key.eq_ignore_ascii_case("security") && value.eq_ignore_ascii_case("reality")
    });

    if !is_reality {
        return false;
    }

    let Some(public_key) = url
        .query_pairs()
        .find_map(|(key, value)| key.eq_ignore_ascii_case("pbk").then(|| value.into_owned()))
    else {
        return true;
    };

    let public_key = public_key.trim();

    if public_key.len() != 43
        || !public_key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return true;
    }

    !matches!(URL_SAFE_NO_PAD.decode(public_key), Ok(bytes) if bytes.len() == 32)
}

fn normalize_hysteria2(config: &str) -> Option<String> {
    let (_, port_spec, _) = hysteria2_parts(config)?;

    if !port_spec.is_empty() {
        hysteria2_probe_ports(config)?;
    }

    for key in ["fp", "fingerprint"] {
        if hysteria2_query_values(config, key)
            .into_iter()
            .any(|value| value.eq_ignore_ascii_case("unsafe"))
        {
            return None;
        }
    }

    Some(config.to_string())
}

fn hysteria2_parts(config: &str) -> Option<(String, String, String)> {
    let rest = config.split_once("://")?.1;

    let authority = rest.split(['/', '?', '#']).next()?;

    let (auth_raw, host_port) = authority.rsplit_once('@')?;

    if auth_raw.is_empty() || host_port.is_empty() {
        return None;
    }

    let password = percent_decode_str(auth_raw).decode_utf8().ok()?;

    if password.is_empty() {
        return None;
    }

    let (host, port_spec) = if let Some(stripped) = host_port.strip_prefix('[') {
        let (host, remainder) = stripped.split_once(']')?;

        if host.is_empty()
            || host.chars().any(|c| c.is_whitespace() || c.is_control())
            || host.parse::<Ipv6Addr>().is_err()
        {
            return None;
        }

        if !remainder.is_empty() && !remainder.starts_with(':') {
            return None;
        }

        (
            host.to_string(),
            remainder.strip_prefix(':').unwrap_or("").to_string(),
        )
    } else if let Some((host, port_spec)) = host_port.rsplit_once(':') {
        if host.is_empty()
            || host.contains(':')
            || host.contains('[')
            || host.contains(']')
            || host
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '/' | '\\'))
        {
            return None;
        }

        (host.to_string(), port_spec.to_string())
    } else {
        if host_port
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '[' | ']' | '/' | '\\'))
        {
            return None;
        }

        (host_port.to_string(), String::new())
    };

    if host.is_empty() {
        return None;
    }

    Some((host, port_spec, auth_raw.to_string()))
}

fn normalize_vmess(config: &str) -> Option<String> {
    let payload = config.split_once("://")?.1;
    let encoded = payload.split('#').next()?.trim();

    if encoded.is_empty() {
        return None;
    }

    let decoded = decode_vmess_payload(encoded)?;
    let value: Value = serde_json::from_str(&decoded).ok()?;
    let object = value.as_object()?;

    let version_ok = match object.get("v") {
        Some(Value::String(version)) => version == "2",
        Some(Value::Number(version)) => version.as_u64() == Some(2),
        _ => false,
    };

    if !version_ok {
        return None;
    }

    let add = object.get("add")?.as_str()?.trim();

    if add.is_empty()
        || add
            .chars()
            .any(|c| c.is_control() || c == ' ' || c == '/' || c == '\\')
    {
        return None;
    }

    let port = match object.get("port") {
        Some(Value::String(port)) => port.trim().parse::<u16>().ok()?,
        Some(Value::Number(port)) => port.as_u64().and_then(|port| u16::try_from(port).ok())?,
        _ => return None,
    };

    if port == 0 {
        return None;
    }

    let id = object.get("id")?.as_str()?.trim();

    if !is_valid_vmess_id(id) {
        return None;
    }

    if ["fp", "fingerprint"].iter().any(|key| {
        object
            .get(*key)
            .and_then(Value::as_str)
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("unsafe"))
    }) {
        return None;
    }

    if let Some(path) = object.get("path").and_then(Value::as_str)
        && has_invalid_percent_escapes(path)
    {
        return None;
    }

    let canonical = STANDARD.encode(decoded.as_bytes());

    Some(format!("vmess://{canonical}"))
}

fn is_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();

    if bytes.len() != 36 {
        return false;
    }

    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 8 | 13 | 18 | 23) {
            if *byte != b'-' {
                return false;
            }
        } else if !byte.is_ascii_hexdigit() {
            return false;
        }
    }

    true
}

fn is_valid_vmess_id(value: &str) -> bool {
    is_uuid(value)
        || (!value.is_empty() && value.len() <= 30 && !value.chars().any(|c| c.is_control()))
}

fn decode_base64_string(encoded: &str) -> Option<String> {
    let mut padded = encoded.to_string();

    while !padded.len().is_multiple_of(4) {
        padded.push('=');
    }

    let candidates: &[&str] = if padded == encoded {
        &[encoded]
    } else {
        &[encoded, padded.as_str()]
    };

    for candidate in candidates {
        for bytes in [
            STANDARD.decode(candidate),
            URL_SAFE.decode(candidate),
            URL_SAFE_NO_PAD.decode(candidate),
        ]
        .into_iter()
        .flatten()
        {
            if let Ok(text) = String::from_utf8(bytes) {
                return Some(text);
            }
        }
    }

    None
}

fn decode_vmess_payload(encoded: &str) -> Option<String> {
    decode_base64_string(encoded)
}

fn decode_html_entities(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn trim_config(config: &str) -> String {
    let config = config.trim();

    if let Ok(url) = Url::parse(config) {
        let scheme = url.scheme().to_ascii_lowercase();
        if matches!(scheme.as_str(), "hysteria2" | "hy2") {
            let mut sanitized = url;
            sanitized.set_fragment(None);
            return sanitized.to_string();
        }

        return config.to_string();
    }

    if let Some((base, _)) = config.split_once('#') {
        let candidate = base.trim();
        if !candidate.is_empty() {
            let parsed = Url::parse(candidate);
            if let Ok(url) = parsed {
                let scheme = url.scheme().to_ascii_lowercase();
                if matches!(scheme.as_str(), "hysteria2" | "hy2") {
                    let mut sanitized = url;
                    sanitized.set_fragment(None);
                    return sanitized.to_string();
                }
            }
        }
    }

    config.to_string()
}

fn percent_encode_fragment(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";

    let mut encoded = String::with_capacity(value.len());

    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char)
            }

            _ => {
                encoded.push('%');
                encoded.push(HEX[(byte >> 4) as usize] as char);
                encoded.push(HEX[(byte & 0x0F) as usize] as char);
            }
        }
    }

    encoded
}

fn set_config_fragment(config: &str, name: &str) -> String {
    let base = config.split('#').next().unwrap_or(config);

    format!("{}#{}", base, percent_encode_fragment(name))
}

fn assign_config_names(configs: Vec<String>) -> Vec<String> {
    let mut named = Vec::with_capacity(configs.len());

    for (index, config) in configs.into_iter().enumerate() {
        let name = format!("ProxyRift {:03}", index + 1);
        if config_scheme(&config) == "vmess"
            && let Some(named_config) = name_vmess_config(&config, &name)
        {
            named.push(named_config);
            continue;
        }
        named.push(set_config_fragment(&config, &name));
    }

    named
}

fn name_vmess_config(config: &str, name: &str) -> Option<String> {
    let encoded = config.split_once("://")?.1.split('#').next()?.trim();
    let decoded = decode_vmess_payload(encoded)?;

    let mut object: serde_json::Map<String, Value> = serde_json::from_str(&decoded).ok()?;

    object.insert("ps".to_string(), Value::String(name.to_string()));

    let payload = serde_json::to_vec(&Value::Object(object)).ok()?;

    Some(format!("vmess://{}", STANDARD.encode(payload)))
}

fn looks_like_base64(value: &str) -> bool {
    value.len() >= 16
        && value.len() <= MAX_BASE64_BYTES
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=' | b'-' | b'_')
        })
}

fn decode_base64_variants(text: &str) -> Vec<String> {
    let mut inputs = Vec::new();

    if !text.contains("://") && text.len() <= MAX_BASE64_BYTES.saturating_mul(2) {
        let compact = text.split_whitespace().collect::<String>();

        if compact.len() <= MAX_BASE64_BYTES && looks_like_base64(&compact) {
            inputs.push(compact);
        }
    }

    inputs.extend(
        text.lines()
            .map(str::trim)
            .filter(|line| looks_like_base64(line))
            .map(ToOwned::to_owned),
    );

    inputs.sort_unstable();
    inputs.dedup();

    let mut results = Vec::new();

    for input in inputs {
        let mut padded = input.clone();

        while !padded.len().is_multiple_of(4) {
            padded.push('=');
        }

        let candidates: &[&str] = if padded == input {
            &[input.as_str()]
        } else {
            &[input.as_str(), padded.as_str()]
        };

        for candidate in candidates {
            for bytes in [
                STANDARD.decode(candidate),
                URL_SAFE.decode(candidate),
                URL_SAFE_NO_PAD.decode(candidate),
            ]
            .into_iter()
            .flatten()
            {
                if bytes
                    .iter()
                    .filter(|byte| **byte < 0x20 && !matches!(**byte, b'\n' | b'\r' | b'\t'))
                    .count()
                    > 8
                {
                    continue;
                }

                let decoded = String::from_utf8_lossy(&bytes);

                if decoded.contains("://") {
                    results.push(decoded.into_owned());
                }
            }
        }
    }

    results.sort_unstable();
    results.dedup();
    results
}

fn source_http_status_severity(status_code: u16) -> &'static str {
    if matches!(status_code, 404 | 410) {
        "INFO"
    } else {
        "WARN"
    }
}

#[cfg(test)]
mod tests {
    use super::{
        FailureCategory, MAX_SOURCE_BYTES, ObservationOutcome, ObservationStage, ObservationStore,
        ProbeProfile, TargetHealth, TransportProbeResult, append_limited_chunk,
        assign_config_names, compatibility_rejection_artifact_record, decode_base64_variants,
        extract_configs, light_candidate_configs, normalize_config, parse_source_redirect,
        safe_source_client, safe_source_redirect, select_all_candidates, source_host_label,
        split_concatenated_configs, tcp_endpoint_groups, transport_probe_key, trim_config,
        wireguard_key,
    };
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use std::collections::HashSet;
    use url::Url;

    #[test]
    fn missing_source_statuses_are_informational_until_confirmation() {
        assert_eq!(super::source_http_status_severity(404), "INFO");
        assert_eq!(super::source_http_status_severity(410), "INFO");
        assert_eq!(super::source_http_status_severity(429), "WARN");
        assert_eq!(super::source_http_status_severity(500), "WARN");
    }

    #[test]
    fn source_host_label_excludes_credentials_path_and_query() {
        let url =
            Url::parse("https://user:secret@example.com:8443/private/feed?token=secret#fragment")
                .expect("source URL should parse");

        assert_eq!(source_host_label(&url), "example.com");
    }

    #[test]
    fn transport_observation_source_identity_is_order_independent() {
        let first = HashSet::from([
            "https://source-a.invalid/feed".to_string(),
            "https://source-b.invalid/feed".to_string(),
        ]);
        let reordered = HashSet::from([
            "https://source-b.invalid/feed".to_string(),
            "https://source-a.invalid/feed".to_string(),
        ]);
        let changed = HashSet::from([
            "https://source-a.invalid/feed".to_string(),
            "https://source-c.invalid/feed".to_string(),
        ]);
        assert_eq!(
            super::observation_source_identity(Some(&first)),
            super::observation_source_identity(Some(&reordered))
        );
        assert_ne!(
            super::observation_source_identity(Some(&first)),
            super::observation_source_identity(Some(&changed))
        );
        assert_eq!(super::observation_source_identity(None), None);
        assert_eq!(
            super::observation_source_identity(Some(&HashSet::new())),
            None
        );
    }

    #[test]
    fn transport_observation_profiles_match_native_probe_methods() {
        assert_eq!(
            super::transport_probe_profile("socks5://example.invalid:1080"),
            Some(ProbeProfile::TransportTcpConnect)
        );
        assert_eq!(
            super::transport_probe_profile(
                "hysteria2://secret@example.invalid:443?sni=example.invalid&alpn=h3"
            ),
            Some(ProbeProfile::TransportQuicHandshake)
        );
        assert_eq!(
            super::transport_probe_profile("wg://192.0.2.1:51820?privatekey=a&publickey=b"),
            Some(ProbeProfile::TransportWireGuardHandshake)
        );
        assert_eq!(
            super::transport_probe_profile(
                "vless://00000000-0000-0000-0000-000000000001@example.invalid:443?security=tls&type=kcp"
            ),
            None
        );
        assert_eq!(
            super::transport_probe_profile(
                "vless://00000000-0000-0000-0000-000000000001@example.invalid:443?security=none&type=quic"
            ),
            None
        );
    }

    #[tokio::test]
    async fn deferred_kcp_and_quic_transports_are_not_reported_as_tcp_reachable() {
        let kcp = "vless://00000000-0000-0000-0000-000000000001@example.invalid:443?security=none&type=kcp";
        let quic = "vless://00000000-0000-0000-0000-000000000002@example.invalid:443?security=none&type=quic";

        assert!(matches!(
            super::transport_probe_result(kcp).await,
            TransportProbeResult::NotTested
        ));
        assert!(matches!(
            super::transport_probe_result(quic).await,
            TransportProbeResult::NotTested
        ));
    }

    #[test]
    fn transport_observations_keep_unknown_distinct_and_redact_proxy_identity() {
        let key = proxyrift::observation_v2::ObservationKey::from_secret(&"t".repeat(48))
            .expect("test key should be valid");
        let store = ObservationStore::with_key(
            &std::env::temp_dir().join("proxyrift-main-transport-observation.jsonl"),
            key,
        )
        .expect("store should be valid");
        let config = "socks5://private-user:private-password@proxy-secret.invalid:1080";
        let source_identity = "a".repeat(64);
        let not_evaluated_target_health = super::TargetHealthEvidence {
            health: TargetHealth::NotEvaluated,
            target_count: 0,
            target_success_count: 0,
            unavailable_count: 0,
            unknown_count: 0,
            rate_limited_count: 0,
            target_identity: None,
        };
        let not_evaluated_context = super::TransportObservationContext {
            target_health: &not_evaluated_target_health,
            probe_vantage: None,
        };
        let pass = super::create_transport_observation_record(
            &store,
            config,
            Some(&source_identity),
            "transport-observation-test_1",
            1_800_000_000,
            TransportProbeResult::Pass(42),
            not_evaluated_context,
        )
        .expect("successful transport observation should be valid");
        let unknown = super::create_transport_observation_record(
            &store,
            config,
            Some(&source_identity),
            "transport-observation-test_1",
            1_800_000_001,
            TransportProbeResult::Unknown(FailureCategory::MeasurementError),
            not_evaluated_context,
        )
        .expect("unknown transport observation should be valid");

        assert_eq!(pass.stage, ObservationStage::TransportReachability);
        assert_eq!(pass.probe_profile, Some(ProbeProfile::TransportTcpConnect));
        assert_eq!(pass.backend, None);
        assert_eq!(pass.outcome, ObservationOutcome::Pass);
        assert_eq!(pass.target_health, TargetHealth::NotEvaluated);
        assert_eq!(unknown.outcome, ObservationOutcome::Unknown);
        assert_eq!(unknown.target_health, TargetHealth::NotEvaluated);
        assert_eq!(
            unknown.failure_category,
            Some(FailureCategory::MeasurementError)
        );
        for record in [pass, unknown] {
            store.key().verify_record(&record).unwrap();
            let serialized = serde_json::to_string(&record).unwrap();
            for secret in [
                "socks5://",
                "private-user",
                "private-password",
                "proxy-secret.invalid",
                "source-a.invalid",
            ] {
                assert!(!serialized.contains(secret));
            }
            assert!(record.source_fingerprint.is_some());
        }
    }

    #[test]
    fn compatibility_rejection_artifact_redacts_secrets_and_keeps_relevant_fields() {
        let config = "vless://00000000-0000-0000-0000-000000000001@private.example:443?flow=custom-flow&type=xhttp&security=custom-security&pbk=public-key-value&seed=private-seed&plugin=private-plugin-name%3Bpassword%3Dprivate-plugin-secret";
        let record = compatibility_rejection_artifact_record(config, "unsupported-flow", 2);
        let serialized = serde_json::to_string(&record).expect("record should serialize");

        assert_eq!(record["fields"]["flow"]["value"], "custom-flow");
        assert_eq!(record["fields"]["type"]["value"], "xhttp");
        assert_eq!(record["fields"]["pbk"]["present"], true);
        assert_eq!(record["fields"]["seed"]["present"], true);
        assert_eq!(record["fields"]["plugin"]["category"], "other");
        assert_eq!(record["source_count"], 2);
        assert!(record.get("fingerprint").is_none());
        assert!(!serialized.contains("private.example"));
        assert!(!serialized.contains("00000000-0000-0000-0000-000000000001"));
        assert!(!serialized.contains("public-key-value"));
        assert!(!serialized.contains("private-seed"));
        assert!(!serialized.contains("private-plugin-name"));
        assert!(!serialized.contains("private-plugin-secret"));
    }

    #[test]
    fn compatibility_rejection_artifact_decodes_vmess_fields_without_endpoint_data() {
        let payload = serde_json::json!({
            "v": "2",
            "ps": "private label",
            "add": "private.example",
            "port": "443",
            "id": "private-uuid",
            "net": "made-up-network",
            "tls": "reality"
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));
        let record =
            compatibility_rejection_artifact_record(&config, "unsupported-vmess-transport", 1);
        let serialized = serde_json::to_string(&record).expect("record should serialize");

        assert_eq!(record["fields"]["net"]["value"], "made-up-network");
        assert_eq!(record["fields"]["tls"]["value"], "reality");
        assert_eq!(record["fields"]["id"]["present"], true);
        assert!(!serialized.contains("private.example"));
        assert!(!serialized.contains("private-uuid"));
        assert!(!serialized.contains("private label"));
    }

    #[test]
    fn compatibility_rejection_artifact_preserves_safe_plugin_failure_details() {
        let config = "ss://YWVzLTI1Ni1nY206c2VjcmV0@example.com:443/?plugin=v2ray-plugin%3Bmode%3Dinvalid%3Bprivate-option%3Dprivate-value";
        let record =
            compatibility_rejection_artifact_record(config, "unsupported-shadowsocks-plugin", 1);
        assert_eq!(record["fields"]["plugin"]["category"], "v2ray-plugin");
        assert_eq!(
            record["fields"]["plugin"]["invalid_options"],
            serde_json::json!(["mode"])
        );
        assert_eq!(
            record["fields"]["plugin"]["unsupported_options"],
            serde_json::json!(["private-option"])
        );
        let serialized = record.to_string();
        assert!(!serialized.contains("example.com"));
        assert!(!serialized.contains("private-value"));
        assert!(!serialized.contains("c2VjcmV0"));
    }

    #[test]
    fn light_candidate_pool_has_no_global_or_per_endpoint_cap() {
        let ranked = (0..20_001u64)
            .map(|index| {
                (
                    format!(
                        "vless://00000000-0000-0000-0000-000000000001@example.com:443?variant={index}"
                    ),
                    index,
                )
            })
            .collect::<Vec<_>>();

        let selected = light_candidate_configs(&ranked);

        assert_eq!(selected.len(), ranked.len());
        assert_eq!(selected.last(), ranked.last().map(|(config, _)| config));
    }

    #[test]
    fn transport_probe_keys_deduplicate_equivalent_endpoints() {
        let tcp_a =
            transport_probe_key("vless://00000000-0000-0000-0000-000000000001@example.com:443");
        let tcp_b = transport_probe_key("http://example.com:443");

        assert_eq!(tcp_a, tcp_b);

        let hy2_a =
            transport_probe_key("hysteria2://password-a@example.com:443?sni=example.com&alpn=h3");
        let hy2_b = transport_probe_key("hy2://password-b@example.com:443?sni=example.com&alpn=h3");

        assert_eq!(hy2_a, hy2_b);

        let hy2_other_sni =
            transport_probe_key("hysteria2://password-c@example.com:443?sni=other.example&alpn=h3");

        assert_ne!(hy2_a, hy2_other_sni);

        let hy2_obfs = transport_probe_key(
            "hysteria2://password-d@example.com:443?sni=example.com&alpn=h3&obfs=salamander&obfs-password=obfs-secret",
        );

        assert_ne!(hy2_a, hy2_obfs);

        let hy2_obfs_other_password = transport_probe_key(
            "hysteria2://password-d@example.com:443?sni=example.com&alpn=h3&obfs=salamander&obfs-password=other-secret",
        );

        assert_ne!(hy2_obfs, hy2_obfs_other_password);

        let kcp =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=kcp";
        assert!(super::is_kcp_transport_config(kcp));
        assert!(super::needs_deferred_transport_validation(kcp));
        assert!(transport_probe_key(kcp).is_none());

        let tcp =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=tcp";
        assert!(!super::is_kcp_transport_config(tcp));
        assert!(!super::needs_deferred_transport_validation(tcp));

        let vmess_payload = r#"{"v":"2","add":"example.com","port":"443","id":"00000000-0000-0000-0000-000000000001","net":"mkcp"}"#;
        let vmess = format!("vmess://{}", STANDARD.encode(vmess_payload));
        assert!(super::is_kcp_transport_config(&vmess));
        assert!(super::needs_deferred_transport_validation(&vmess));
        assert!(transport_probe_key(&vmess).is_none());

        let quic =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none&type=quic";
        assert!(super::is_quic_transport_config(quic));
        assert!(super::needs_deferred_transport_validation(quic));
        assert!(transport_probe_key(quic).is_none());

        let vmess_quic_payload = r#"{"v":"2","add":"example.com","port":"443","id":"00000000-0000-0000-0000-000000000001","net":"quic","type":"none"}"#;
        let vmess_quic = format!("vmess://{}", STANDARD.encode(vmess_quic_payload));
        assert!(super::is_quic_transport_config(&vmess_quic));
        assert!(super::needs_deferred_transport_validation(&vmess_quic));
        assert!(transport_probe_key(&vmess_quic).is_none());
    }

    #[test]
    fn wireguard_keys_with_unescaped_plus_survive_transport_probe_query_parsing() {
        let key = STANDARD.encode([0xfb_u8; 32]);
        assert!(key.contains('+'));

        let config = format!("wg://192.0.2.1:51820?privatekey={key}&publickey={key}");

        assert_eq!(wireguard_key(&config, &["privatekey"]), Some([0xfb_u8; 32]));
        assert_eq!(wireguard_key(&config, &["publickey"]), Some([0xfb_u8; 32]));
    }

    #[test]
    fn normalize_config_accepts_legacy_shadowsocks_methods_supported_by_singbox() {
        for method in [
            "aes-128-ctr",
            "aes-192-ctr",
            "aes-256-ctr",
            "aes-128-cfb",
            "aes-192-cfb",
            "aes-256-cfb",
            "rc4-md5",
            "chacha20-ietf",
            "xchacha20",
        ] {
            let config = format!("ss://{method}:password@example.com:8388");
            assert!(normalize_config(&config).is_some(), "{method}");
        }
    }

    #[test]
    fn tcp_endpoint_groups_excludes_mkcp_candidates() {
        let configs = vec![
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=kcp"
                .to_string(),
            "vless://00000000-0000-0000-0000-000000000002@example.com:443?security=tls&type=tcp"
                .to_string(),
        ];

        let groups = tcp_endpoint_groups(&configs);

        assert_eq!(
            groups.get(&("example.com".to_string(), 443)),
            Some(&vec![1])
        );
    }

    #[test]
    fn obfuscation_round_trip_works_for_supported_modes() {
        let payload = b"probe-packet";

        for obfuscation in [
            super::ProbeObfuscation::Salamander("secret".to_string()),
            super::ProbeObfuscation::XPlus("secret".to_string()),
        ] {
            let encoded = super::obfuscate_packet(payload, &obfuscation).unwrap();
            let mut received = encoded.clone();
            let decoded_len = super::deobfuscate_packet(&mut received, &obfuscation).unwrap();
            assert_eq!(&received[..decoded_len], payload);
            assert_ne!(encoded.as_slice(), &payload[..]);
        }
    }

    #[test]
    fn supports_common_obfuscation_modes_and_defers_unsupported_modes() {
        let salamander = "hysteria2://auth@example.com:443?obfs=salamander&obfs-password=secret";
        let xplus = "hysteria://auth@example.com:443?obfs=xplus&obfsParam=secret";
        let gecko = "hysteria2://auth@example.com:443?obfs=gecko&obfs-password=secret";

        assert!(matches!(
            super::quic_probe_obfuscation(salamander),
            Ok(Some(super::ProbeObfuscation::Salamander(_)))
        ));
        assert!(matches!(
            super::quic_probe_obfuscation(xplus),
            Ok(Some(super::ProbeObfuscation::XPlus(_)))
        ));
        assert!(super::quic_probe_obfuscation(gecko).is_err());
        assert!(!super::needs_deferred_transport_validation(salamander));
        assert!(!super::needs_deferred_transport_validation(xplus));
        assert!(super::needs_deferred_transport_validation(gecko));
    }

    #[test]
    fn tcp_endpoint_groups_share_identical_endpoints() {
        let configs = vec![
            "http://example.com:443".to_string(),
            "socks5://example.com:443".to_string(),
            "http://example.net:443".to_string(),
            "hysteria://example.com:443?upmbps=1&downmbps=1".to_string(),
        ];

        let groups = tcp_endpoint_groups(&configs);

        assert_eq!(
            groups.get(&("example.com".to_string(), 443)),
            Some(&vec![0, 1])
        );
        assert_eq!(
            groups.get(&("example.net".to_string(), 443)),
            Some(&vec![2])
        );
        assert_eq!(groups.len(), 2);
    }

    #[tokio::test]
    async fn rejects_private_initial_source_addresses() {
        let url = Url::parse("https://127.0.0.1/source").unwrap();
        assert!(safe_source_client(&url).await.is_err());
        let url = Url::parse("https://169.254.169.254/source").unwrap();
        assert!(safe_source_client(&url).await.is_err());
    }

    #[tokio::test]
    async fn accepts_public_initial_source_addresses() {
        let url = Url::parse("https://93.184.216.34/source").unwrap();
        assert!(safe_source_client(&url).await.is_ok());
    }

    #[test]
    fn accepts_cross_host_https_source_redirect() {
        let current = Url::parse("https://example.com/source").unwrap();

        assert_eq!(
            parse_source_redirect(&current, "https://cdn.example.net/source"),
            Ok(Url::parse("https://cdn.example.net/source").unwrap())
        );
    }

    #[test]
    fn accepts_http_to_https_source_redirect_on_different_host() {
        let current = Url::parse("http://example.com/source").unwrap();

        assert_eq!(
            parse_source_redirect(&current, "https://cdn.example.net/source"),
            Ok(Url::parse("https://cdn.example.net/source").unwrap())
        );
    }

    #[test]
    fn accepts_relative_https_source_redirect() {
        let current = Url::parse("https://example.com/old").unwrap();

        assert_eq!(
            parse_source_redirect(&current, "/new"),
            Ok(Url::parse("https://example.com/new").unwrap())
        );
    }

    #[test]
    fn rejects_source_redirect_to_non_https() {
        let current = Url::parse("https://example.com/source").unwrap();

        assert!(parse_source_redirect(&current, "http://cdn.example.net/source").is_err());
    }

    #[test]
    fn rejects_source_redirect_with_changed_port() {
        let current = Url::parse("https://example.com/source").unwrap();

        assert!(parse_source_redirect(&current, "https://cdn.example.net:8443/source").is_err());
    }

    #[test]
    fn rejects_source_redirect_with_credentials() {
        let current = Url::parse("https://example.com/source").unwrap();

        assert!(
            parse_source_redirect(&current, "https://user:pass@cdn.example.net/source").is_err()
        );
    }

    #[tokio::test]
    async fn rejects_private_ip_source_redirect() {
        let current = Url::parse("https://example.com/source").unwrap();

        assert_eq!(
            safe_source_redirect(&current, "https://127.0.0.1/source").await,
            Err("redirect destination must resolve to a public address")
        );
    }

    #[tokio::test]
    async fn accepts_public_ip_source_redirect() {
        let current = Url::parse("https://example.com/source").unwrap();

        assert_eq!(
            safe_source_redirect(&current, "https://1.1.1.1/source")
                .await
                .unwrap(),
            Url::parse("https://1.1.1.1/source").unwrap()
        );
    }

    #[test]
    fn bounded_source_chunk_stops_at_limit() {
        let mut body = Vec::new();

        assert!(append_limited_chunk(&mut body, &[1, 2, 3]));
        assert_eq!(body.len(), 3);

        let remaining = MAX_SOURCE_BYTES - body.len();

        assert!(append_limited_chunk(&mut body, &vec![0u8; remaining]));

        assert_eq!(body.len(), MAX_SOURCE_BYTES);

        assert!(!append_limited_chunk(&mut body, &[0]));
        assert_eq!(body.len(), MAX_SOURCE_BYTES);
    }

    #[test]
    fn decodes_large_single_line_base64_sources() {
        let payload = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls\n"
            .repeat(60_000);

        let encoded = STANDARD.encode(payload.as_bytes());

        assert!(encoded.len() > 4 * 1024 * 1024);
        assert!(encoded.len() <= super::MAX_BASE64_BYTES);
        assert_eq!(decode_base64_variants(&encoded), vec![payload]);
    }

    #[test]
    fn extracts_concatenated_urls_without_whitespace() {
        let concatenated = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=nonevless://00000000-0000-0000-0000-000000000002@example.com:443?security=none";
        let parts = split_concatenated_configs(concatenated);

        assert_eq!(
            parts,
            vec![
                "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none",
                "vless://00000000-0000-0000-0000-000000000002@example.com:443?security=none",
            ]
        );

        let configs = extract_configs(concatenated);
        assert_eq!(configs, parts);
    }

    #[test]
    fn split_concatenated_configs_handles_unicode_near_scheme_boundary() {
        let config = "ss://𝐕@example.com:443";

        assert_eq!(split_concatenated_configs(config), vec![config]);
    }

    #[test]
    fn preserves_embedded_scheme_in_query_value() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?url=vless://00000000-0000-0000-0000-000000000002@example.com:443";

        assert_eq!(split_concatenated_configs(config), vec![config]);
        assert_eq!(extract_configs(config), vec![config.to_string()]);
    }

    #[test]
    fn rejects_protocols_without_a_proxy_validator() {
        for config in [
            "https://127.0.0.1:443",
            "ssr://encoded",
            "ssh://user@127.0.0.1:22",
            "naive+https://user:pass@example.com:443",
        ] {
            assert!(normalize_config(config).is_none(), "{config}");
        }
    }

    #[test]
    fn accepts_vless_mlkem_encryption() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=reality&flow=xtls-rprx-vision&encryption=mlkem768x25519plus.native.1rtt.AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA&pbk=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

        assert!(normalize_config(config).is_some());
    }

    #[test]
    fn rejects_invalid_vless_mlkem_encryption() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=reality&flow=xtls-rprx-vision&encryption=mlkem768x25519plus.invalid.1rtt.seed";

        assert!(normalize_config(config).is_none());
    }

    #[test]
    fn accepts_shadowsocks_plain_and_base64_userinfo() {
        assert!(normalize_config("ss://aes-256-gcm:secret@example.com:8388").is_some());

        assert!(normalize_config("ss://YWVzLTI1Ni1nY206c2VjcmV0@example.com:8388").is_some());
    }

    #[test]
    fn accepts_legacy_base64_shadowsocks_urls() {
        let legacy = "ss://Y2hhY2hhMjAtaWV0Zi1wb2x5MTMwNTpwYXNzd29yZEBleGFtcGxlLmNvbTo4Mzg4";

        assert!(normalize_config(legacy).is_some());
    }

    #[test]
    fn retains_supported_proxy_schemes() {
        assert!(normalize_config("http://127.0.0.1:8080").is_some(), "http");

        assert!(
            normalize_config("socks4://127.0.0.1:1080").is_some(),
            "socks4"
        );

        assert!(
            normalize_config("socks5://127.0.0.1:1080").is_some(),
            "socks5"
        );

        assert!(
            normalize_config("socks5h://127.0.0.1:1080").is_some(),
            "socks5h"
        );

        assert!(
            normalize_config("socks4a://127.0.0.1:1080").is_some(),
            "socks4a"
        );
    }

    #[test]
    fn extracts_socks_variants_from_sources() {
        let configs = extract_configs(
            "socks4://127.0.0.1:1080 socks4a://127.0.0.1:1081 socks5://127.0.0.1:1082 socks5h://127.0.0.1:1083",
        );

        assert_eq!(
            configs,
            vec![
                "socks4://127.0.0.1:1080".to_string(),
                "socks4a://127.0.0.1:1081".to_string(),
                "socks5://127.0.0.1:1082".to_string(),
                "socks5h://127.0.0.1:1083".to_string(),
            ]
        );
    }

    #[test]
    fn extracts_tuic_urls_from_sources() {
        let first = "tuic://00000000-0000-0000-0000-000000000001:secret@example.com:443";
        let second = "tuic://00000000-0000-0000-0000-000000000002:secret@example.net:443";
        let configs = extract_configs(&format!("{first}{second}"));

        assert_eq!(configs, vec![first.to_string(), second.to_string()]);
        assert_eq!(
            split_concatenated_configs(&format!("{first}{second}")),
            vec![first, second]
        );
    }

    #[test]
    fn preserves_punctuation_in_uri_credentials_and_queries() {
        assert_eq!(
            normalize_config("trojan://secret.@example.com:443?security=tls&path=/foo,;#label."),
            Some("trojan://secret.@example.com:443?security=tls&path=/foo,;#label.".to_string())
        );
    }

    #[test]
    fn preserves_non_hysteria_fragments() {
        let config = "trojan://secret.@example.com:443?security=tls&path=/foo,;#label";
        assert_eq!(normalize_config(config), Some(config.to_string()));
    }

    #[test]
    fn strips_hysteria2_fragment_for_parsing() {
        let config = "hy2://password@example.com:443#Hysteria2%20001";

        assert_eq!(
            normalize_config(config),
            Some("hy2://password@example.com:443".to_string())
        );

        assert_eq!(trim_config(config), "hy2://password@example.com:443");
    }

    #[test]
    fn all_candidates_enforce_per_endpoint_limit() {
        let working = vec![
            ("vless://uuid1@example.com:443".to_string(), 10),
            ("vless://uuid2@example.com:443".to_string(), 20),
            ("vless://uuid3@example.com:443".to_string(), 30),
            ("vless://uuid4@example.com:443".to_string(), 40),
            ("vless://uuid5@example.com:443".to_string(), 50),
            ("vless://uuid6@example.com:443".to_string(), 60),
            ("vless://uuid7@other.example.com:443".to_string(), 70),
        ];

        let selected = select_all_candidates(&working, &[]);

        assert_eq!(
            selected,
            vec![
                "vless://uuid1@example.com:443",
                "vless://uuid2@example.com:443",
                "vless://uuid3@example.com:443",
                "vless://uuid4@example.com:443",
                "vless://uuid5@example.com:443",
                "vless://uuid7@other.example.com:443",
            ]
        );
    }

    #[test]
    fn all_candidates_enforce_per_host_limit_across_ports() {
        let working = (0..12u64)
            .map(|index| {
                (
                    format!(
                        "vless://uuid{index}@same.example.com:{}?variant={index}",
                        4_000 + index
                    ),
                    index,
                )
            })
            .chain(std::iter::once((
                "vless://other@other.example.com:443".to_string(),
                100,
            )))
            .collect::<Vec<_>>();

        let selected = select_all_candidates(&working, &[]);

        assert_eq!(selected.len(), super::MAX_ALL_PER_HOST + 1);
        assert_eq!(
            selected
                .iter()
                .filter(|config| config.contains("@same.example.com:"))
                .count(),
            super::MAX_ALL_PER_HOST
        );
        assert!(
            selected
                .iter()
                .any(|config| config.contains("@other.example.com:"))
        );
    }

    #[test]
    fn all_candidates_enforce_per_ip_network_limit() {
        let working = (1..=super::MAX_ALL_PER_IP_NETWORK + 1)
            .map(|last_octet| {
                (
                    format!("vless://uuid@198.51.100.{last_octet}:443?variant={last_octet}"),
                    last_octet as u64,
                )
            })
            .chain(std::iter::once((
                "vless://other@203.0.113.1:443".to_string(),
                100,
            )))
            .collect::<Vec<_>>();

        let selected = select_all_candidates(&working, &[]);

        assert_eq!(selected.len(), super::MAX_ALL_PER_IP_NETWORK + 1);
        assert_eq!(
            selected
                .iter()
                .filter(|config| config.contains("@198.51.100."))
                .count(),
            super::MAX_ALL_PER_IP_NETWORK
        );
        assert!(
            selected
                .iter()
                .any(|config| config.contains("@203.0.113.1:"))
        );
    }

    #[test]
    fn global_collection_cap_limits_total_candidates_without_protocol_quotas() {
        let configs = vec![
            "http://http.example.com:80".to_string(),
            "http://http2.example.com:80".to_string(),
            "hysteria://hy.example.com:443".to_string(),
            "hysteria2://hy2.example.com:443".to_string(),
            "ss://ss.example.com:443".to_string(),
            "socks5://socks.example.com:1080".to_string(),
            "trojan://trojan.example.com:443".to_string(),
            "vless://vless.example.com:443".to_string(),
            "vmess://vmess.example.com:443".to_string(),
        ];

        let selected =
            super::cap_configs_globally(configs.clone(), 5, &std::collections::HashMap::new());

        assert_eq!(selected.len(), 5);
        assert!(selected.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(selected.iter().all(|config| configs.contains(config)));
    }

    #[test]
    fn all_candidates_include_hysteria_v1_after_transport_screening() {
        let working = Vec::<(String, u64)>::new();

        let hysteria = vec!["hysteria://example.com:443?upmbps=100&downmbps=100".to_string()];

        let selected = super::select_all_candidates(&working, &hysteria);

        assert_eq!(
            selected,
            vec!["hysteria://example.com:443?upmbps=100&downmbps=100".to_string()]
        );
    }

    #[test]
    fn all_candidates_include_hysteria2_after_transport_screening() {
        let working = vec![("vless://uuid@example.com:443".to_string(), 20)];

        let hysteria2 = vec![
            "hysteria2://password@example.com:443?obfs=salamander&obfs-password=secret".to_string(),
        ];

        let selected = super::select_all_candidates(&working, &hysteria2);

        assert_eq!(
            selected,
            vec![
                "vless://uuid@example.com:443".to_string(),
                "hysteria2://password@example.com:443?obfs=salamander&obfs-password=secret"
                    .to_string(),
            ]
        );
    }

    #[test]
    fn retains_vless_with_empty_packet_encoding_value() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&packetEncoding=";

        assert_eq!(normalize_config(config), Some(config.to_string()));
    }

    #[test]
    fn retains_vless_with_empty_encryption_value() {
        let config =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&encryption=";

        assert_eq!(normalize_config(config), Some(config.to_string()));
    }

    #[test]
    fn rejects_vless_encryption_without_public_key() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&encryption=mlkem768x25519plus.native.1rtt.padding";

        assert!(super::normalize_config(config).is_none());
    }

    #[test]
    fn retains_vless_with_empty_security_value() {
        let config =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=&type=tcp";

        assert_eq!(super::normalize_config(config), Some(config.to_string()));
    }

    #[test]
    fn retains_legacy_hysteria_links() {
        let config = "hysteria://example.com:443?upmbps=100&downmbps=100&peer=edge.example.com";

        assert_eq!(super::normalize_config(config), Some(config.to_string()));
    }

    #[test]
    fn accepts_hysteria2_port_hopping() {
        let config = "hy2://password@example.com:1234,5000-5002";

        assert_eq!(normalize_config(config), Some(config.to_string()));
    }

    #[test]
    fn rejects_invalid_hysteria2_port_hopping() {
        assert!(normalize_config("hy2://password@example.com:5000-4000").is_none());

        assert!(normalize_config("hy2://password@example.com:not-a-port").is_none());

        assert!(normalize_config("hy2://password@example.com:0").is_none());
    }

    #[test]
    fn accepts_hysteria2_with_slash_before_query() {
        let config = "hy2://password@example.com:443/?sni=example.com&insecure=1";

        assert!(normalize_config(config).is_some());

        assert_eq!(
            super::hysteria2_probe_ports(config),
            Some(vec![443]),
            "the trailing slash must not leak into the port spec"
        );
    }

    #[test]
    fn hysteria2_probe_ports_supports_port_hopping() {
        assert_eq!(
            super::hysteria2_probe_ports("hy2://password@example.com"),
            Some(vec![443])
        );

        assert_eq!(
            super::hysteria2_probe_ports("hy2://password@example.com:1234,5000-5002"),
            Some(vec![1234, 5000, 5001, 5002])
        );
    }

    #[test]
    fn hysteria2_probe_ports_rejects_invalid_explicit_ports() {
        assert!(super::hysteria2_probe_ports("hy2://password@example.com:not-a-port").is_none());

        assert!(super::hysteria2_probe_ports("hy2://password@example.com:0").is_none());

        assert!(super::hysteria2_probe_ports("hy2://password@example.com:5000-4000").is_none());
    }

    #[test]
    fn hysteria2_probe_ports_bounds_large_ranges() {
        let ports = super::hysteria2_probe_ports("hy2://password@example.com:1000-65000")
            .expect("large range should produce bounded probe ports");

        assert!(ports.len() <= super::MAX_HYSTERIA2_PROBE_PORTS);

        assert!(ports.contains(&1000));
        assert!(ports.contains(&65000));
    }

    #[test]
    fn preserves_vless_path_that_contains_security_text() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=ws&path=%2Ffoo%3Fsecurity%3Dtls";

        assert!(normalize_config(config).is_some());
    }

    #[test]
    fn assigns_global_names_across_protocols() {
        let configs = vec![
            "hy2://password@example.com:443".to_string(),
            "hysteria2://password@example.net:443".to_string(),
            "socks4://127.0.0.1:1080".to_string(),
            "socks5://127.0.0.1:1081".to_string(),
            "tuic://00000000-0000-0000-0000-000000000001:secret@example.org:443".to_string(),
        ];

        let named = assign_config_names(configs);

        for (index, config) in named.iter().enumerate() {
            let expected = format!("#ProxyRift%20{:03}", index + 1);
            if config.starts_with("vmess://") {
                assert!(config.starts_with("vmess://"));
            } else {
                assert!(config.contains(&expected), "{config}");
            }
        }
    }

    #[test]
    fn accepts_tuic_links_for_compatibility_screening() {
        let config = "tuic://00000000-0000-0000-0000-000000000001:secret@example.com:443";
        assert!(normalize_config(config).is_some());
    }

    #[test]
    fn rejects_plain_web_links_without_explicit_port() {
        assert!(normalize_config("http://example.com/some/page").is_none());
        assert!(normalize_config("http://example.com").is_none());

        assert!(normalize_config("http://203.0.113.10:80").is_some());
    }

    #[test]
    fn accepts_ipv6_hosts() {
        assert!(normalize_config("trojan://secret@[2001:4860:4860::8888]:443").is_some());
        assert!(normalize_config("socks5://[2001:4860:4860::8888]:1080").is_some());
    }

    #[test]
    fn lowercases_scheme_only() {
        assert_eq!(
            normalize_config("SOCKS5://User:Pass@127.0.0.1:1080"),
            Some("socks5://User:Pass@127.0.0.1:1080".to_string())
        );
    }

    #[test]
    fn html_entities_are_not_double_decoded() {
        assert_eq!(super::decode_html_entities("&amp;quot;"), "&quot;");
        assert_eq!(super::decode_html_entities("a=1&amp;b=2"), "a=1&b=2");
    }

    #[test]
    fn dedup_key_ignores_labels() {
        assert_eq!(
            super::dedup_key("trojan://secret@example.com:443#one"),
            super::dedup_key("trojan://secret@example.com:443#two")
        );

        let a = STANDARD.encode(r#"{"v":"2","ps":"a","add":"h.com","port":"443","id":"00000000-0000-0000-0000-000000000001"}"#);
        let b = STANDARD.encode(r#"{"v":"2","ps":"b","add":"h.com","port":"443","id":"00000000-0000-0000-0000-000000000001"}"#);

        assert_eq!(
            super::dedup_key(&format!("vmess://{a}")),
            super::dedup_key(&format!("vmess://{b}"))
        );
    }

    #[test]
    fn reality_requires_a_public_key() {
        let base = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=reality";

        assert!(normalize_config(base).is_none());

        assert!(
            normalize_config(&format!(
                "{base}&pbk=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"
            ))
            .is_some()
        );
    }

    #[test]
    fn vmess_accepts_custom_string_ids() {
        let make = |id: &str| {
            let json = format!(r#"{{"v":"2","add":"h.com","port":"443","id":"{id}"}}"#);
            format!("vmess://{}", STANDARD.encode(json))
        };

        assert!(normalize_config(&make("my-custom-id")).is_some());
        assert!(normalize_config(&make(&"x".repeat(31))).is_none());
    }

    #[test]
    fn supported_obfuscation_is_probed_and_unsupported_modes_are_deferred() {
        assert!(!super::needs_deferred_transport_validation(
            "hy2://pw@example.com:443/?obfs=salamander&obfs-password=x"
        ));
        assert!(!super::needs_deferred_transport_validation(
            "hysteria://example.com:443?obfs=xplus&obfsParam=x"
        ));
        assert!(super::needs_deferred_transport_validation(
            "hy2://pw@example.com:443/?obfs=gecko&obfs-password=x"
        ));
        assert!(super::needs_deferred_transport_validation(
            "hy2://pw@example.com:443/?obfs=salamander"
        ));
        assert!(!super::needs_deferred_transport_validation(
            "hy2://pw@example.com:443/?sni=example.com"
        ));
        assert!(!super::needs_deferred_transport_validation(
            "hysteria://example.com:443?upmbps=100"
        ));
        assert!(!super::needs_deferred_transport_validation(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443"
        ));
    }

    #[test]
    fn only_public_addresses_are_probed() {
        use std::net::IpAddr;

        for private in [
            "127.0.0.1",
            "10.0.0.1",
            "172.16.5.4",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:10.0.0.1",
        ] {
            let ip: IpAddr = private.parse().unwrap();
            assert!(!super::is_public_ip(&ip), "{private}");
        }

        for public in ["1.1.1.1", "8.8.8.8", "2606:4700:4700::1111"] {
            let ip: IpAddr = public.parse().unwrap();
            assert!(super::is_public_ip(&ip), "{public}");
        }
    }
}

fn needs_deferred_transport_validation(config: &str) -> bool {
    is_kcp_transport_config(config)
        || is_quic_transport_config(config)
        || (matches!(
            config_scheme(config).as_str(),
            "hysteria" | "hysteria2" | "hy2"
        ) && quic_probe_obfuscation(config).is_err())
}

fn is_kcp_transport_config(config: &str) -> bool {
    let scheme = config_scheme(config);
    if scheme == "vmess" {
        let payload = config
            .split_once("://")
            .map(|(_, payload)| payload.split('#').next().unwrap_or("").trim())
            .unwrap_or_default();
        return decode_vmess_payload(payload)
            .and_then(|decoded| serde_json::from_str::<Value>(&decoded).ok())
            .and_then(|value| value.get("net").and_then(Value::as_str).map(str::to_owned))
            .is_some_and(|network| {
                matches!(network.trim().to_ascii_lowercase().as_str(), "kcp" | "mkcp")
            });
    }

    Url::parse(config.split('#').next().unwrap_or(config))
        .ok()
        .is_some_and(|url| {
            url.query_pairs().any(|(key, value)| {
                (key.eq_ignore_ascii_case("type") || key.eq_ignore_ascii_case("network"))
                    && matches!(value.trim().to_ascii_lowercase().as_str(), "kcp" | "mkcp")
            })
        })
}

fn is_quic_transport_config(config: &str) -> bool {
    let scheme = config_scheme(config);
    if scheme == "vmess" {
        let payload = config
            .split_once("://")
            .map(|(_, payload)| payload.split('#').next().unwrap_or("").trim())
            .unwrap_or_default();
        return decode_vmess_payload(payload)
            .and_then(|decoded| serde_json::from_str::<Value>(&decoded).ok())
            .and_then(|value| value.get("net").and_then(Value::as_str).map(str::to_owned))
            .is_some_and(|network| network.trim().eq_ignore_ascii_case("quic"));
    }

    Url::parse(config.split('#').next().unwrap_or(config))
        .ok()
        .is_some_and(|url| {
            url.query_pairs().any(|(key, value)| {
                (key.eq_ignore_ascii_case("type") || key.eq_ignore_ascii_case("network"))
                    && value.trim().eq_ignore_ascii_case("quic")
            })
        })
}

fn quic_probe_obfuscation(config: &str) -> Result<Option<ProbeObfuscation>, ()> {
    match config_scheme(config).as_str() {
        "hysteria2" | "hy2" => {
            let obfs = hysteria2_query_values(config, "obfs")
                .into_iter()
                .find(|value| !value.trim().is_empty());
            let Some(obfs) = obfs else {
                return Ok(None);
            };

            if !obfs.eq_ignore_ascii_case("salamander") {
                return Err(());
            }

            let password = ["obfs-password", "obfs_password"]
                .iter()
                .find_map(|key| {
                    hysteria2_query_values(config, key)
                        .into_iter()
                        .find(|value| !value.trim().is_empty())
                })
                .ok_or(())?;

            Ok(Some(ProbeObfuscation::Salamander(password)))
        }
        "hysteria" => {
            let obfs = query_values(config, "obfs")
                .into_iter()
                .find(|value| !value.trim().is_empty());
            let Some(obfs) = obfs else {
                return Ok(None);
            };

            if !obfs.eq_ignore_ascii_case("xplus") {
                return Err(());
            }

            let password = ["obfsparam", "obfs-param"]
                .iter()
                .find_map(|key| {
                    query_values(config, key)
                        .into_iter()
                        .find(|value| !value.trim().is_empty())
                })
                .ok_or(())?;

            Ok(Some(ProbeObfuscation::XPlus(password)))
        }
        _ => Ok(None),
    }
}

fn select_all_candidates(
    ranked_working_configs: &[(String, u64)],
    special_candidates: &[String],
) -> Vec<String> {
    let mut selected = Vec::with_capacity(MAX_ALL_CONFIGS);
    let mut seen = HashSet::new();
    let mut endpoint_counts = HashMap::<(String, u16), usize>::new();
    let mut host_counts = HashMap::<String, usize>::new();
    let mut network_counts = HashMap::<String, usize>::new();

    for config in ranked_working_configs
        .iter()
        .map(|(config, _)| config)
        .chain(special_candidates.iter())
    {
        if selected.len() >= MAX_ALL_CONFIGS {
            break;
        }

        if seen.contains(config) {
            continue;
        }

        let endpoint_key = endpoint(config);
        let diversity_keys = endpoint_diversity_keys(config);
        if endpoint_key
            .as_ref()
            .is_some_and(|ep| endpoint_counts.get(ep).copied().unwrap_or(0) >= MAX_ALL_PER_ENDPOINT)
        {
            continue;
        }

        if diversity_keys.as_ref().is_some_and(|(host, network)| {
            host_counts.get(host).copied().unwrap_or(0) >= MAX_ALL_PER_HOST
                || network.as_ref().is_some_and(|network| {
                    network_counts.get(network).copied().unwrap_or(0) >= MAX_ALL_PER_IP_NETWORK
                })
        }) {
            continue;
        }

        seen.insert(config.clone());
        if let Some(ep) = endpoint_key {
            *endpoint_counts.entry(ep).or_default() += 1;
        }
        if let Some((host, network)) = diversity_keys {
            *host_counts.entry(host).or_default() += 1;
            if let Some(network) = network {
                *network_counts.entry(network).or_default() += 1;
            }
        }
        selected.push(config.clone());
    }

    selected
}

fn endpoint_diversity_keys(config: &str) -> Option<(String, Option<String>)> {
    let (host, _) = endpoint(config)?;
    let host = host
        .trim()
        .trim_matches(['[', ']'])
        .trim_end_matches('.')
        .to_ascii_lowercase();

    let network = match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(address)) => {
            let octets = address.octets();
            Some(format!(
                "ipv4:{:03}.{:03}.{:03}.0/24",
                octets[0], octets[1], octets[2]
            ))
        }
        Ok(IpAddr::V6(address)) => Some(format!("ipv6:{:012x}/48", u128::from(address) >> 80)),
        Err(_) => None,
    };

    Some((host, network))
}

fn config_scheme(config: &str) -> String {
    config
        .split_once("://")
        .map(|(scheme, _)| scheme.to_ascii_lowercase())
        .unwrap_or_else(|| "unknown".to_string())
}

async fn resolve_host_addresses(host: &str, port: u16) -> Option<Vec<SocketAddr>> {
    let addresses = timeout(
        Duration::from_secs(TCP_TIMEOUT_SECS),
        tokio::net::lookup_host((host, port)),
    )
    .await
    .ok()?
    .ok()?
    .collect::<Vec<_>>();

    if addresses.is_empty() {
        return None;
    }

    let mut seen = HashSet::new();
    let mut unique = Vec::with_capacity(addresses.len());

    for address in addresses {
        if is_public_ip(&address.ip()) && seen.insert(address) {
            unique.push(address);
        }
    }

    if unique.is_empty() {
        return None;
    }

    Some(unique)
}

async fn resolve_host_ips(host: &str, port: u16) -> Option<Vec<IpAddr>> {
    let addresses = resolve_host_addresses(host, port).await?;

    let mut seen = HashSet::new();
    let mut ips = Vec::with_capacity(addresses.len());

    for address in addresses {
        if seen.insert(address.ip()) {
            ips.push(address.ip());
        }
    }

    Some(ips)
}

async fn tcp_latency_addresses(addresses: Vec<SocketAddr>) -> TransportProbeResult {
    if addresses.is_empty() {
        return TransportProbeResult::Unknown(FailureCategory::DnsFailure);
    }

    let started = Instant::now();
    let probes = stream::iter(addresses)
        .map(|address| async move {
            match TcpStream::connect(address).await {
                Ok(stream) => {
                    drop(stream);
                    Ok(started.elapsed().as_millis() as u64)
                }
                Err(error) => Err(error.kind()),
            }
        })
        .buffer_unordered(MAX_TCP_ADDRESS_CONCURRENCY);
    futures::pin_mut!(probes);

    let probe = async {
        let mut failures = Vec::new();
        while let Some(result) = probes.next().await {
            match result {
                Ok(latency) => return Ok(latency),
                Err(kind) => failures.push(kind),
            }
        }
        Err(failures)
    };

    match timeout(Duration::from_secs(TCP_TIMEOUT_SECS), probe).await {
        Ok(Ok(latency)) => TransportProbeResult::Pass(latency),
        Ok(Err(failures))
            if !failures.is_empty()
                && failures
                    .iter()
                    .all(|kind| *kind == std::io::ErrorKind::ConnectionRefused) =>
        {
            TransportProbeResult::Fail(FailureCategory::ConnectionRefused)
        }
        Ok(Err(failures)) if failures.contains(&std::io::ErrorKind::TimedOut) => {
            TransportProbeResult::Unknown(FailureCategory::ConnectionTimeout)
        }
        Ok(Err(_)) => TransportProbeResult::Unknown(FailureCategory::ProxyConnection),
        Err(_) => TransportProbeResult::Unknown(FailureCategory::ConnectionTimeout),
    }
}

async fn tcp_latency_endpoint(host: &str, port: u16) -> TransportProbeResult {
    let addresses = match timeout(
        Duration::from_secs(TCP_TIMEOUT_SECS),
        tokio::net::lookup_host((host, port)),
    )
    .await
    {
        Ok(Ok(addresses)) => addresses.collect::<Vec<_>>(),
        Ok(Err(_)) => return TransportProbeResult::Unknown(FailureCategory::DnsFailure),
        Err(_) => return TransportProbeResult::Unknown(FailureCategory::MeasurementError),
    };

    if addresses.is_empty() {
        return TransportProbeResult::Unknown(FailureCategory::DnsFailure);
    }

    let mut seen = HashSet::new();
    let public_addresses = addresses
        .into_iter()
        .filter(|address| is_public_ip(&address.ip()) && seen.insert(*address))
        .collect::<Vec<_>>();

    if public_addresses.is_empty() {
        return TransportProbeResult::Unknown(FailureCategory::MeasurementError);
    }

    tcp_latency_addresses(public_addresses).await
}

async fn transport_reachable(config: &str) -> bool {
    transport_latency(config).await.is_some()
}

fn tcp_endpoint_groups(configs: &[String]) -> HashMap<(String, u16), Vec<usize>> {
    let mut tcp_by_endpoint: HashMap<(String, u16), Vec<usize>> = HashMap::new();

    for (index, config) in configs.iter().enumerate() {
        if is_kcp_transport_config(config)
            || is_quic_transport_config(config)
            || matches!(
                config_scheme(config).as_str(),
                "hysteria" | "hysteria2" | "hy2" | "tuic" | "wg"
            )
        {
            continue;
        }

        if let Some(endpoint) = endpoint(config) {
            tcp_by_endpoint.entry(endpoint).or_default().push(index);
        }
    }

    tcp_by_endpoint
}

fn transport_probe_key(config: &str) -> Option<TransportProbeKey> {
    if is_kcp_transport_config(config) || is_quic_transport_config(config) {
        return None;
    }

    match config_scheme(config).as_str() {
        "hysteria2" | "hy2" => {
            let (host, _, _) = hysteria2_parts(config)?;
            let port_spec = hysteria2_port_spec(config)?;
            let obfuscation = quic_probe_obfuscation(config).ok()?;

            let sni = ["sni", "peer", "server_name"]
                .iter()
                .find_map(|key| hysteria2_query_values(config, key).into_iter().next())
                .unwrap_or_else(|| host.clone());

            let alpn = {
                let values = hysteria2_query_csv_values(config, "alpn");
                if values.is_empty() {
                    vec!["h3".to_string()]
                } else {
                    values
                }
            };

            Some(TransportProbeKey::Quic {
                protocol: "hysteria2".to_string(),
                host,
                port_spec,
                sni,
                alpn,
                obfs: obfuscation.map(|value| value.key()),
            })
        }

        "hysteria" | "tuic" => {
            let obfuscation = quic_probe_obfuscation(config).ok()?;
            let (host, port, sni, alpn) = quic_params(config)?;

            Some(TransportProbeKey::Quic {
                protocol: config_scheme(config),
                host,
                port_spec: port.to_string(),
                sni,
                alpn,
                obfs: obfuscation.map(|value| value.key()),
            })
        }

        "wg" => Some(TransportProbeKey::WireGuard {
            config: config.to_string(),
        }),

        _ => {
            let (host, port) = endpoint(config)?;
            Some(TransportProbeKey::Tcp { host, port })
        }
    }
}

async fn test_transport_configs(configs: &[String]) -> Vec<TransportProbeResult> {
    let mut probe_groups = HashMap::<TransportProbeKey, Vec<usize>>::new();

    for (index, config) in configs.iter().enumerate() {
        if let Some(key) = transport_probe_key(config) {
            probe_groups.entry(key).or_default().push(index);
        }
    }

    let mut ordered_groups = probe_groups
        .into_values()
        .filter_map(|indices| indices.first().copied().map(|first| (first, indices)))
        .collect::<Vec<_>>();
    ordered_groups.sort_unstable_by_key(|(first, _)| *first);

    let probe_results = stream::iter(ordered_groups)
        .map(|(_, indices)| {
            let representative = configs[indices[0]].clone();

            async move {
                let result = transport_probe_result(&representative).await;
                (indices, result)
            }
        })
        .buffer_unordered(TEST_CONNECTION_CONCURRENCY)
        .collect::<Vec<_>>()
        .await;

    let mut results = vec![TransportProbeResult::NotTested; configs.len()];

    for (indices, result) in probe_results {
        for index in indices {
            results[index] = result;
        }
    }

    results
}

fn validation_binary_path(name: &str) -> String {
    let variable = match name {
        "xray" => "PROXYRIFT_XRAY_BINARY",
        _ => "PROXYRIFT_SINGBOX_BINARY",
    };
    if let Ok(binary) = env::var(variable)
        && !binary.trim().is_empty()
    {
        return binary;
    }

    if let Ok(home) = env::var("HOME") {
        let local = PathBuf::from(home).join(".local/bin").join(name);
        if local.is_file() {
            return local.to_string_lossy().into_owned();
        }
    }

    name.to_string()
}

fn validation_binary_available(binary: &str) -> bool {
    let path = Path::new(binary);
    if path.components().count() > 1 {
        return path.is_file();
    }
    if path.is_file() {
        return true;
    }
    env::var_os("PATH").is_some_and(|paths| {
        env::split_paths(&paths).any(|directory| directory.join(binary).is_file())
    })
}

async fn validate_singbox_http_candidates(
    binary: &str,
    candidates: &[String],
    target: &str,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    let mut verified = HashMap::new();
    let mut pending = candidates
        .chunks(HTTP_HANDSHAKE_BATCH_SIZE)
        .map(|chunk| chunk.to_vec())
        .collect::<Vec<_>>();
    let mut setup_failures = 0usize;

    while let Some(batch) = pending.pop() {
        match proxyrift::singbox::validate_candidates_with_target_once(
            binary,
            &batch,
            target,
            HTTP_HANDSHAKE_WORKERS,
            Duration::from_secs(HTTP_HANDSHAKE_TIMEOUT_SECS),
            HTTP_HANDSHAKE_MAX_LATENCY_MS,
        )
        .await
        {
            Ok(results) => verified.extend(results),
            Err(_) if batch.len() > 1 => {
                let midpoint = batch.len() / 2;
                pending.push(batch[midpoint..].to_vec());
                pending.push(batch[..midpoint].to_vec());
            }
            Err(_) => {
                setup_failures += 1;
                proxyrift::emit_log_if!(
                    !proxyrift::compact_logs_enabled();
                    "[INFO] [HTTP handshake] Candidate rejected by probe setup | {}",
                    config_label(&batch[0])
                );
                if setup_failures > HTTP_HANDSHAKE_SETUP_FAILURE_LIMIT {
                    return Err(
                        "too many sing-box HTTP-handshake setup failures; refusing to publish an unverified pool"
                            .to_string(),
                    );
                }
            }
        }
    }

    if setup_failures > 0 {
        println!(
            "[WARN] [HTTP handshake] sing-box setup failures: {setup_failures} candidates omitted"
        );
    }
    Ok(verified)
}

async fn validate_xray_http_candidates(
    binary: &str,
    candidates: &[String],
    target: &str,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    let mut verified = HashMap::new();
    let mut pending = candidates
        .chunks(HTTP_HANDSHAKE_BATCH_SIZE)
        .map(|chunk| chunk.to_vec())
        .collect::<Vec<_>>();
    let mut setup_failures = 0usize;

    while let Some(batch) = pending.pop() {
        match proxyrift::validator::validate_candidates_with_target_once(
            binary,
            &batch,
            target,
            HTTP_HANDSHAKE_WORKERS,
            HTTP_HANDSHAKE_BATCH_SIZE,
            HTTP_HANDSHAKE_TIMEOUT_SECS as f64,
            HTTP_HANDSHAKE_MAX_LATENCY_MS,
        )
        .await
        {
            Ok(results) => verified.extend(results),
            Err(_) if batch.len() > 1 => {
                let midpoint = batch.len() / 2;
                pending.push(batch[midpoint..].to_vec());
                pending.push(batch[..midpoint].to_vec());
            }
            Err(_) => {
                setup_failures += 1;
                proxyrift::emit_log_if!(
                    !proxyrift::compact_logs_enabled();
                    "[INFO] [HTTP handshake] Candidate rejected by probe setup | {}",
                    config_label(&batch[0])
                );
                if setup_failures > HTTP_HANDSHAKE_SETUP_FAILURE_LIMIT {
                    return Err(
                        "too many Xray HTTP-handshake setup failures; refusing to publish an unverified pool"
                            .to_string(),
                    );
                }
            }
        }
    }

    if setup_failures > 0 {
        println!(
            "[WARN] [HTTP handshake] Xray setup failures: {setup_failures} candidates omitted"
        );
    }
    Ok(verified)
}

async fn test_http_handshakes(
    candidates: &[String],
) -> Result<(HashMap<String, ProxyMetrics>, HashSet<String>), String> {
    let mut seen = HashSet::with_capacity(candidates.len());
    let mut representatives = Vec::with_capacity(candidates.len());
    for config in candidates {
        if seen.insert(dedup_key(config)) {
            representatives.push(config.clone());
        }
    }

    let mut singbox_candidates = Vec::new();
    let mut xray_candidates = Vec::new();
    let mut fallback_candidates = Vec::new();
    for config in representatives {
        match backend_for_config(&config) {
            "xray" => xray_candidates.push(config),
            "fallback" => {
                singbox_candidates.push(config.clone());
                fallback_candidates.push(config);
            }
            _ => singbox_candidates.push(config),
        }
    }

    let singbox_binary = validation_binary_path("sing-box");
    let xray_binary = validation_binary_path("xray");
    if !singbox_candidates.is_empty() && !validation_binary_available(&singbox_binary) {
        return Err("sing-box is required for HTTP-handshake candidate screening".to_string());
    }
    if (!xray_candidates.is_empty() || !fallback_candidates.is_empty())
        && !validation_binary_available(&xray_binary)
    {
        return Err("Xray is required for HTTP-handshake candidate screening".to_string());
    }

    let rate_limits_before = proxyrift::validator::target_rate_limit_events(HTTP_HANDSHAKE_TARGET);
    let (singbox_results, xray_results) = tokio::join!(
        validate_singbox_http_candidates(
            &singbox_binary,
            &singbox_candidates,
            HTTP_HANDSHAKE_TARGET
        ),
        validate_xray_http_candidates(&xray_binary, &xray_candidates, HTTP_HANDSHAKE_TARGET)
    );

    let mut singbox_results = singbox_results?;
    let mut xray_results = xray_results?;
    let primary_rate_limits = proxyrift::validator::target_rate_limit_events(HTTP_HANDSHAKE_TARGET)
        .saturating_sub(rate_limits_before);
    let primary_target_limited =
        proxyrift::validator::target_is_rate_limited(HTTP_HANDSHAKE_TARGET)
            || primary_rate_limits >= 3;

    if primary_target_limited {
        let singbox_retry = singbox_candidates
            .iter()
            .filter(|config| !singbox_results.contains_key(*config))
            .cloned()
            .collect::<Vec<_>>();
        let xray_retry = xray_candidates
            .iter()
            .filter(|config| !xray_results.contains_key(*config))
            .cloned()
            .collect::<Vec<_>>();
        if !singbox_retry.is_empty() || !xray_retry.is_empty() {
            println!(
                "[INFO] [HTTP handshake fallback] Primary target cooling down | New HTTP 429s: {} | Retrying {} candidates with Google",
                primary_rate_limits,
                singbox_retry.len() + xray_retry.len()
            );
            let (singbox_fallback, xray_fallback) = tokio::join!(
                validate_singbox_http_candidates(
                    &singbox_binary,
                    &singbox_retry,
                    HTTP_HANDSHAKE_FALLBACK_TARGET
                ),
                validate_xray_http_candidates(
                    &xray_binary,
                    &xray_retry,
                    HTTP_HANDSHAKE_FALLBACK_TARGET
                )
            );
            singbox_results.extend(singbox_fallback?);
            xray_results.extend(xray_fallback?);
        }
    }

    let fallback_retry = fallback_candidates
        .into_iter()
        .filter(|config| !singbox_results.contains_key(config))
        .collect::<Vec<_>>();
    if !fallback_retry.is_empty() {
        let fallback_target = if primary_target_limited {
            HTTP_HANDSHAKE_FALLBACK_TARGET
        } else {
            HTTP_HANDSHAKE_TARGET
        };
        println!(
            "[INFO] [HTTP handshake fallback] Retrying {} candidates with Xray | Target: {}",
            fallback_retry.len(),
            fallback_target
        );
        xray_results.extend(
            validate_xray_http_candidates(&xray_binary, &fallback_retry, fallback_target).await?,
        );
    }

    let singbox_passed_keys = singbox_results
        .keys()
        .map(|config| dedup_key(config))
        .collect::<HashSet<_>>();
    let mut results = singbox_results;
    results.extend(xray_results);
    Ok((results, singbox_passed_keys))
}

#[derive(Debug)]
struct ProbeCertVerifier;

impl ServerCertVerifier for ProbeCertVerifier {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::aws_lc_rs::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn quic_client_config(alpn: &[String]) -> Option<ClientConfig> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());

    let mut tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .ok()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(ProbeCertVerifier))
        .with_no_client_auth();

    tls.alpn_protocols = alpn.iter().map(|value| value.as_bytes().to_vec()).collect();

    let crypto = QuicClientConfig::try_from(tls).ok()?;

    Some(ClientConfig::new(Arc::new(crypto)))
}

fn query_values(config: &str, key: &str) -> Vec<String> {
    Url::parse(config)
        .ok()
        .map(|url| {
            url.query_pairs()
                .filter(|(name, _)| name.eq_ignore_ascii_case(key))
                .map(|(_, value)| value.into_owned())
                .filter(|value| !value.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn query_csv_values(config: &str, key: &str) -> Vec<String> {
    query_values(config, key)
        .into_iter()
        .flat_map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
}

fn query_value(config: &str, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| query_values(config, key).into_iter().next())
}

fn quic_params(config: &str) -> Option<(String, u16, String, Vec<String>)> {
    let url = Url::parse(config).ok()?;

    let host = url.host_str()?.to_string();

    let port = url.port()?;

    let sni = query_value(config, &["sni", "peer", "server_name"]).unwrap_or_else(|| host.clone());

    let default_alpn = if config_scheme(config) == "hysteria" {
        "hysteria"
    } else {
        "h3"
    };

    let alpn = {
        let values = query_csv_values(config, "alpn");

        if values.is_empty() {
            vec![default_alpn.to_string()]
        } else {
            values
        }
    };

    Some((host, port, sni, alpn))
}

const MAX_HYSTERIA2_PROBE_PORTS: usize = 8;

fn hysteria2_port_spec(config: &str) -> Option<String> {
    let (_, port_spec, _) = hysteria2_parts(config)?;

    Some(port_spec)
}

fn hysteria2_probe_ports(config: &str) -> Option<Vec<u16>> {
    let spec = hysteria2_port_spec(config)?;

    if spec.is_empty() {
        return Some(vec![443]);
    }

    let mut candidates = Vec::new();

    for entry in spec
        .split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
    {
        if let Some((start, end)) = entry.split_once('-') {
            let start = start.parse::<u16>().ok()?;
            let end = end.parse::<u16>().ok()?;

            if start == 0 || end == 0 || start > end {
                return None;
            }

            candidates.push(start);

            if end != start {
                candidates.push(start + (end - start) / 2);
                candidates.push(end);
            }
        } else {
            let port = entry.parse::<u16>().ok().filter(|port| *port != 0)?;
            candidates.push(port);
        }
    }

    candidates.sort_unstable();
    candidates.dedup();

    if candidates.is_empty() {
        return None;
    }

    if candidates.len() <= MAX_HYSTERIA2_PROBE_PORTS {
        return Some(candidates);
    }

    let mut sampled = Vec::with_capacity(MAX_HYSTERIA2_PROBE_PORTS);

    let last = candidates.len() - 1;

    for slot in 0..MAX_HYSTERIA2_PROBE_PORTS {
        let index = slot
            .saturating_mul(last)
            .checked_div(MAX_HYSTERIA2_PROBE_PORTS - 1)
            .unwrap_or_default();

        sampled.push(candidates[index]);
    }

    sampled.sort_unstable();
    sampled.dedup();

    Some(sampled)
}

fn hysteria2_query_values(config: &str, key: &str) -> Vec<String> {
    let Some((_, query)) = config.split_once('?') else {
        return Vec::new();
    };

    let query = query.split('#').next().unwrap_or(query);

    url::form_urlencoded::parse(query.as_bytes())
        .filter(|(name, value)| name.eq_ignore_ascii_case(key) && !value.is_empty())
        .map(|(_, value)| value.into_owned())
        .collect()
}

fn hysteria2_query_csv_values(config: &str, key: &str) -> Vec<String> {
    hysteria2_query_values(config, key)
        .into_iter()
        .flat_map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
}

fn obfuscation_salt_len(obfuscation: &ProbeObfuscation) -> usize {
    match obfuscation {
        ProbeObfuscation::Salamander(_) => 8,
        ProbeObfuscation::XPlus(_) => 16,
    }
}

fn obfuscation_mask(obfuscation: &ProbeObfuscation, salt: &[u8]) -> Vec<u8> {
    let password = match obfuscation {
        ProbeObfuscation::Salamander(password) | ProbeObfuscation::XPlus(password) => password,
    };
    let mut input = Vec::with_capacity(password.len() + salt.len());
    input.extend_from_slice(password.as_bytes());
    input.extend_from_slice(salt);

    match obfuscation {
        ProbeObfuscation::Salamander(_) => Blake2b::<U32>::digest(input).to_vec(),
        ProbeObfuscation::XPlus(_) => ring::digest::digest(&ring::digest::SHA256, &input)
            .as_ref()
            .to_vec(),
    }
}

fn obfuscate_packet(payload: &[u8], obfuscation: &ProbeObfuscation) -> Option<Vec<u8>> {
    let salt_len = obfuscation_salt_len(obfuscation);
    let mut packet = vec![0u8; salt_len];
    getrandom::fill(&mut packet).ok()?;
    let mask = obfuscation_mask(obfuscation, &packet);
    packet.extend(
        payload
            .iter()
            .enumerate()
            .map(|(index, byte)| *byte ^ mask[index % mask.len()]),
    );
    Some(packet)
}

fn deobfuscate_packet(packet: &mut [u8], obfuscation: &ProbeObfuscation) -> Option<usize> {
    let salt_len = obfuscation_salt_len(obfuscation);
    if packet.len() <= salt_len {
        return None;
    }

    let salt = packet[..salt_len].to_vec();
    let mask = obfuscation_mask(obfuscation, &salt);
    let payload_len = packet.len() - salt_len;

    for (index, byte) in packet[salt_len..].iter_mut().enumerate() {
        *byte ^= mask[index % mask.len()];
    }

    packet.copy_within(salt_len.., 0);
    Some(payload_len)
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn start_obfuscation_relay(
    remote: SocketAddr,
    obfuscation: ProbeObfuscation,
) -> Option<(SocketAddr, tokio::task::JoinHandle<()>)> {
    let relay_bind = if remote.is_ipv4() {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
    } else {
        SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 0)
    };
    let upstream_bind = if remote.is_ipv4() {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)
    } else {
        SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0)
    };

    let relay = Arc::new(UdpSocket::bind(relay_bind).await.ok()?);
    let relay_address = relay.local_addr().ok()?;
    let upstream = Arc::new(UdpSocket::bind(upstream_bind).await.ok()?);
    upstream.connect(remote).await.ok()?;

    let task = tokio::spawn(async move {
        let mut client_buffer = vec![0u8; 65_535];
        let mut server_buffer = vec![0u8; 65_535];
        let mut client_address = None;

        loop {
            tokio::select! {
                received = relay.recv_from(&mut client_buffer) => {
                    let Ok((length, address)) = received else {
                        break;
                    };
                    let Some(packet) = obfuscate_packet(&client_buffer[..length], &obfuscation) else {
                        continue;
                    };
                    if upstream.send(&packet).await.is_ok() {
                        client_address = Some(address);
                    }
                }
                received = upstream.recv(&mut server_buffer) => {
                    let Ok(length) = received else {
                        break;
                    };
                    if let Some(packet_length) = deobfuscate_packet(&mut server_buffer[..length], &obfuscation)
                        && let Some(address) = client_address {
                            let _ = relay.send_to(&server_buffer[..packet_length], address).await;
                        }
                }
            }
        }
    });

    Some((relay_address, task))
}

async fn quic_probe_target(
    address: SocketAddr,
    sni: &str,
    client_config: ClientConfig,
    obfuscation: Option<ProbeObfuscation>,
) -> Option<u64> {
    let local = if address.ip().is_ipv4() {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)
    } else {
        SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0)
    };

    let endpoint = Endpoint::client(local).ok()?;
    let (connect_address, _relay_guard) = if let Some(obfuscation) = obfuscation {
        let (relay_address, task) = start_obfuscation_relay(address, obfuscation).await?;
        (relay_address, Some(AbortOnDrop(task)))
    } else {
        (address, None)
    };

    let connecting = endpoint
        .connect_with(client_config, connect_address, sni)
        .ok()?;

    let start = Instant::now();

    let connected = match timeout(Duration::from_secs(TCP_TIMEOUT_SECS), connecting).await {
        Ok(Ok(connection)) => connection,

        _ => {
            endpoint.close(0u32.into(), b"probe timeout");
            return None;
        }
    };

    let latency = start.elapsed().as_millis() as u64;

    connected.close(0u32.into(), b"probe complete");

    endpoint.close(0u32.into(), b"probe complete");

    Some(latency)
}

async fn quic_latency_for_targets(
    host: &str,
    ports: &[u16],
    sni: &str,
    alpn: &[String],
    obfuscation: Option<ProbeObfuscation>,
) -> Option<u64> {
    let first_port = *ports.first()?;

    let ips = resolve_host_ips(host, first_port).await?;

    let client_config = quic_client_config(alpn)?;

    let mut targets = Vec::new();
    let mut seen = HashSet::new();

    for port in ports {
        for ip in &ips {
            let address = SocketAddr::new(*ip, *port);

            if seen.insert(address) {
                targets.push(address);
            }
        }
    }

    if targets.is_empty() {
        return None;
    }

    let sni = sni.to_string();

    let probe = stream::iter(targets)
        .map(|address| {
            let sni = sni.clone();
            let client_config = client_config.clone();
            let obfuscation = obfuscation.clone();

            async move { quic_probe_target(address, &sni, client_config, obfuscation).await }
        })
        .buffer_unordered(MAX_QUIC_TARGET_CONCURRENCY)
        .filter_map(|result| async move { result });

    futures::pin_mut!(probe);

    timeout(Duration::from_secs(TCP_TIMEOUT_SECS), probe.next())
        .await
        .ok()
        .flatten()
}

async fn hysteria2_quic_latency(
    config: &str,
    obfuscation: Option<ProbeObfuscation>,
) -> Option<u64> {
    let (host, _) = endpoint(config)?;
    let ports = hysteria2_probe_ports(config)?;

    let sni = ["sni", "peer", "server_name"]
        .iter()
        .find_map(|key| hysteria2_query_values(config, key).into_iter().next())
        .unwrap_or_else(|| host.clone());

    let alpn = {
        let values = hysteria2_query_csv_values(config, "alpn");
        if values.is_empty() {
            vec!["h3".to_string()]
        } else {
            values
        }
    };

    quic_latency_for_targets(&host, &ports, &sni, &alpn, obfuscation).await
}

async fn quic_latency(config: &str) -> Option<u64> {
    let obfuscation = quic_probe_obfuscation(config).ok()?;

    if matches!(config_scheme(config).as_str(), "hysteria2" | "hy2") {
        return hysteria2_quic_latency(config, obfuscation).await;
    }

    let (host, port, sni, alpn) = quic_params(config)?;

    quic_latency_for_targets(&host, &[port], &sni, &alpn, obfuscation).await
}

struct OsEntropy;

impl EntropySource for OsEntropy {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), EntropyError> {
        getrandom::fill(buf).map_err(|_| EntropyError)
    }
}

fn decode_key_32(encoded: &str) -> Option<[u8; 32]> {
    let encoded = encoded.replace(' ', "+");
    let encoded = encoded.trim();

    if encoded.is_empty() {
        return None;
    }

    let mut padded = encoded.to_string();

    while !padded.len().is_multiple_of(4) {
        padded.push('=');
    }

    for candidate in [encoded, padded.as_str()] {
        for decoded in [
            STANDARD.decode(candidate),
            URL_SAFE.decode(candidate),
            URL_SAFE_NO_PAD.decode(candidate),
        ]
        .into_iter()
        .flatten()
        {
            if decoded.len() == 32 {
                return decoded.try_into().ok();
            }
        }
    }

    None
}

fn wireguard_key(config: &str, keys: &[&str]) -> Option<[u8; 32]> {
    let encoded = query_value(config, keys)?;

    decode_key_32(&encoded)
}

fn wireguard_private_key(config: &str) -> Option<[u8; 32]> {
    if let Some(key) = wireguard_key(
        config,
        &[
            "privatekey",
            "private-key",
            "private_key",
            "private_key_base64",
        ],
    ) {
        return Some(key);
    }

    let url = Url::parse(config).ok()?;

    let username = percent_decode_str(url.username()).decode_utf8().ok()?;

    if username.is_empty() {
        return None;
    }

    decode_key_32(username.as_ref())
}

async fn wireguard_latency_on_address(
    address: SocketAddr,
    private_key: [u8; 32],
    public_key: [u8; 32],
    psk: Option<[u8; 32]>,
) -> Option<u64> {
    let mut wg_config = WireGuardConfig::new(
        StaticSecret::from_bytes(private_key),
        PublicKey::from_bytes(public_key),
    );

    if let Some(psk) = psk {
        wg_config.psk = PresharedKey::from_bytes(psk);
    }

    let mut tunnel = Tunnel::new(wg_config).ok()?;

    let local = if address.ip().is_ipv4() {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)
    } else {
        SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0)
    };

    let socket = UdpSocket::bind(local).await.ok()?;

    socket.connect(address).await.ok()?;

    let start = std::time::Instant::now();

    let mut rng = OsEntropy;
    let mut send_buf = [0u8; 2048];

    let init = tunnel
        .initiate_handshake(wireguard_now(start), &mut send_buf, &mut rng)
        .ok()?
        .to_vec();

    socket.send(&init).await.ok()?;

    let deadline = start + std::time::Duration::from_secs(TCP_TIMEOUT_SECS);

    let remote = address.to_string().into_bytes();

    let mut recv_buf = [0u8; 2048];

    loop {
        let now = std::time::Instant::now();

        if now >= deadline {
            return None;
        }

        let remaining = deadline.duration_since(now);

        let received = match timeout(remaining, socket.recv(&mut recv_buf)).await {
            Ok(Ok(size)) => size,
            _ => return None,
        };

        match tunnel.decapsulate(
            wireguard_now(start),
            &remote,
            false,
            &recv_buf[..received],
            &mut send_buf,
            &mut rng,
        ) {
            Ok(Received::HandshakeComplete) => {
                return Some(start.elapsed().as_millis() as u64);
            }

            Ok(Received::CookieStored) => {
                let retry = tunnel
                    .initiate_handshake(wireguard_now(start), &mut send_buf, &mut rng)
                    .ok()?
                    .to_vec();

                socket.send(&retry).await.ok()?;
            }

            Ok(Received::Reply(reply)) => {
                socket.send(reply).await.ok()?;
            }

            Ok(Received::Keepalive) | Ok(Received::Data(_)) => {}

            Err(_) => {}
        }
    }
}

async fn wireguard_latency(config: &str) -> Option<u64> {
    let (host, port) = endpoint(config)?;

    let private_key = wireguard_private_key(config)?;

    let public_key = wireguard_key(
        config,
        &[
            "publickey",
            "public-key",
            "public_key",
            "peer-public-key",
            "peer_public_key",
            "pubkey",
        ],
    )?;

    let psk = wireguard_key(
        config,
        &["presharedkey", "preshared-key", "preshared_key", "psk"],
    );

    let addresses = resolve_host_addresses(&host, port).await?;

    let probe = stream::iter(addresses)
        .map(|address| async move {
            wireguard_latency_on_address(address, private_key, public_key, psk).await
        })
        .buffer_unordered(MAX_WIREGUARD_ADDRESS_CONCURRENCY)
        .filter_map(|result| async move { result });

    futures::pin_mut!(probe);

    timeout(Duration::from_secs(TCP_TIMEOUT_SECS), probe.next())
        .await
        .ok()
        .flatten()
}

async fn transport_probe_result(config: &str) -> TransportProbeResult {
    if is_kcp_transport_config(config) || is_quic_transport_config(config) {
        return TransportProbeResult::NotTested;
    }

    match config_scheme(config).as_str() {
        "hysteria" | "hysteria2" | "hy2" | "tuic" => match quic_latency(config).await {
            Some(latency) => TransportProbeResult::Pass(latency),
            None => TransportProbeResult::Unknown(FailureCategory::MeasurementError),
        },
        "wg" => match wireguard_latency(config).await {
            Some(latency) => TransportProbeResult::Pass(latency),
            None => TransportProbeResult::Unknown(FailureCategory::MeasurementError),
        },
        _ => match endpoint(config) {
            Some((host, port)) => tcp_latency_endpoint(&host, port).await,
            None => TransportProbeResult::NotTested,
        },
    }
}

async fn transport_latency(config: &str) -> Option<u64> {
    match transport_probe_result(config).await {
        TransportProbeResult::Pass(latency) => Some(latency),
        TransportProbeResult::Fail(_)
        | TransportProbeResult::NotTested
        | TransportProbeResult::Unknown(_) => None,
    }
}

fn wireguard_now(start: std::time::Instant) -> WireGuardNow {
    let elapsed = start.elapsed();

    let ticks = elapsed
        .as_secs()
        .saturating_mul(1_000_000_000)
        .saturating_add(u64::from(elapsed.subsec_nanos()));

    let wall = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();

    WireGuardNow::new(ticks, wall.as_secs(), wall.subsec_nanos())
}

async fn diagnose_configs(configs: &[String]) {
    let mut samples = Vec::new();
    let mut seen = HashSet::new();

    for config in configs {
        let scheme = config_scheme(config);

        if seen.insert(scheme) {
            samples.push(config.clone());
        }

        if samples.len() >= 12 {
            break;
        }
    }

    println!(
        "[DIAG] Transport testing {} protocol samples.",
        samples.len()
    );

    for (index, config) in samples.iter().enumerate() {
        println!(
            "[DIAG] Sample {} [{}]: {}",
            index + 1,
            config_scheme(config),
            config_label(config)
        );

        println!(
            "[DIAG] Transport result: {}",
            if transport_reachable(config).await {
                "PASS"
            } else {
                "FAIL"
            }
        );
    }
}

#[cfg(test)]
mod transport_observation_tests {
    use super::{
        FailureCategory, HttpHandshakeObservation, RuntimeObservationEvent, TargetHealthEvidence,
        TransportProbeResult, append_http_handshake_not_tested_events,
        append_light_downstream_not_tested_events, append_transport_observations,
        classify_http_handshake_observation, classify_transport_observation, dedup_key,
        http_candidate_is_eligible, tcp_latency_addresses, transport_observation_sample_indices,
    };
    use proxyrift::observation_v2::{
        ObservationKey, ObservationOutcome, ObservationStage, ObservationStore, ProbeProfile,
        TargetHealth,
    };
    use std::collections::{HashMap, HashSet};
    use std::net::SocketAddr;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn transport_observation_sample_is_endpoint_unique_and_balanced_across_sources_and_protocols() {
        let mut configs = Vec::new();
        let mut source_map = HashMap::new();
        let mut results = Vec::new();

        for index in 0..240 {
            let group = index % 6;
            let source = format!("source-{}", group / 2);
            let config = if group % 2 == 0 {
                format!("socks5://user:password@node-{index}.example:1080")
            } else {
                format!("vless://00000000-0000-0000-0000-{index:012x}@node-{index}.example:443")
            };
            source_map.insert(config.clone(), HashSet::from([source]));
            configs.push(config);
            results.push(TransportProbeResult::Pass(10));
        }

        let duplicate_endpoint = "socks5://another-user:another-password@node-0.example:1080";
        source_map.insert(
            duplicate_endpoint.to_string(),
            HashSet::from(["source-0".to_string()]),
        );
        configs.push(duplicate_endpoint.to_string());
        results.push(TransportProbeResult::Pass(11));

        let not_tested_config = "socks5://user:password@not-tested.example:1080".to_string();
        source_map.insert(
            not_tested_config.clone(),
            HashSet::from(["source-0".to_string()]),
        );
        configs.push(not_tested_config);
        results.push(TransportProbeResult::NotTested);

        let selected =
            transport_observation_sample_indices(&configs, &results, &source_map, "run-a", 90);
        let repeated =
            transport_observation_sample_indices(&configs, &results, &source_map, "run-a", 90);
        assert_eq!(selected.len(), 90);
        assert_eq!(selected, repeated);

        let selected_keys = selected
            .iter()
            .map(|index| super::transport_probe_key(&configs[*index]).unwrap())
            .collect::<HashSet<_>>();
        assert_eq!(selected_keys.len(), selected.len());

        let mut groups = HashMap::<(String, String), usize>::new();
        for index in &selected {
            let config = &configs[*index];
            let mut protocol = super::config_scheme(config);
            if protocol == "hy2" {
                protocol = "hysteria2".to_string();
            }
            let source = super::observation_source_identity(source_map.get(config)).unwrap();
            *groups.entry((protocol, source)).or_default() += 1;
        }
        assert_eq!(groups.len(), 6);
        assert!(groups.values().all(|count| *count == 15));

        let next_run =
            transport_observation_sample_indices(&configs, &results, &source_map, "run-b", 90);
        assert_ne!(selected, next_run);
    }

    #[test]
    fn http_rejected_candidates_have_explicit_not_tested_light_stages() {
        let config = "socks5://user:password@example.invalid:1080#label".to_string();
        let configs = vec![config.clone()];
        let mut events = Vec::new();

        append_light_downstream_not_tested_events(
            &mut events,
            &configs,
            &HashMap::new(),
            &HashSet::new(),
            &HashMap::new(),
        );

        let expected = [
            ObservationStage::LightConsumerCompatibility,
            ObservationStage::LightPrecheck,
            ObservationStage::StrictValidation,
            ObservationStage::Stability1MiB,
            ObservationStage::SustainedStream9MiB,
            ObservationStage::Reconnect,
            ObservationStage::PublicationEligibility,
        ];
        assert_eq!(events.len(), expected.len());
        for (event, stage) in events.iter().zip(expected) {
            assert_eq!(event.config, config);
            assert_eq!(event.stage, stage);
            assert_eq!(event.outcome, ObservationOutcome::NotTested);
            assert_eq!(event.target_health, TargetHealth::NotEvaluated);
            assert_eq!(event.attempts, 0);
            assert_eq!(event.successes, 0);
            assert_eq!(event.failure_category, None);
            assert_eq!(event.evidence_kind, None);
        }
    }

    #[test]
    fn deferred_transport_candidates_remain_eligible_for_http_handshake() {
        let deferred = "vless://00000000-0000-0000-0000-000000000001@example.invalid:443?type=quic";
        let rejected = "vless://00000000-0000-0000-0000-000000000002@example.invalid:443?type=quic";
        let http_candidate_keys = HashSet::from([dedup_key(deferred)]);
        assert!(http_candidate_is_eligible(deferred, &http_candidate_keys));
        assert!(!http_candidate_is_eligible(rejected, &http_candidate_keys));
    }

    #[test]
    fn candidates_not_sent_to_http_handshake_get_not_tested_records() {
        let attempted = "vless://00000000-0000-0000-0000-000000000001@example.invalid:443?type=tcp";
        let skipped = "vless://00000000-0000-0000-0000-000000000002@example.invalid:443?type=tcp";
        let configs = vec![attempted.to_string(), skipped.to_string()];
        let http_candidate_keys = HashSet::from([dedup_key(attempted)]);
        let mut events = Vec::<RuntimeObservationEvent>::new();

        append_http_handshake_not_tested_events(
            &mut events,
            &configs,
            &http_candidate_keys,
            &HashMap::new(),
        );

        assert_eq!(events.len(), 1);
        assert_eq!(events[0].config, skipped);
        assert_eq!(events[0].stage, ObservationStage::HttpHandshake);
        assert_eq!(events[0].outcome, ObservationOutcome::NotTested);
        assert_eq!(events[0].target_health, TargetHealth::NotEvaluated);
        assert_eq!(events[0].attempts, 0);
        assert_eq!(events[0].successes, 0);
        assert_eq!(events[0].failure_category, None);
        assert_eq!(events[0].evidence_kind, None);
    }

    #[test]
    fn http_handshake_outcomes_keep_candidate_and_target_failures_distinct() {
        let healthy = TargetHealthEvidence {
            health: TargetHealth::Healthy,
            target_count: 2,
            target_success_count: 2,
            unavailable_count: 0,
            unknown_count: 0,
            rate_limited_count: 0,
            target_identity: None,
        };
        let unavailable = TargetHealthEvidence {
            health: TargetHealth::Unavailable,
            target_count: 2,
            target_success_count: 0,
            unavailable_count: 2,
            unknown_count: 0,
            rate_limited_count: 1,
            target_identity: None,
        };
        let unknown = TargetHealthEvidence {
            health: TargetHealth::Unknown,
            target_count: 2,
            target_success_count: 1,
            unavailable_count: 0,
            unknown_count: 1,
            rate_limited_count: 0,
            target_identity: None,
        };

        assert_eq!(
            classify_http_handshake_observation(true, true, false, &unavailable),
            HttpHandshakeObservation {
                outcome: ObservationOutcome::Pass,
                target_health: TargetHealth::NotEvaluated,
                failure_category: None,
            }
        );
        assert_eq!(
            classify_http_handshake_observation(false, false, false, &healthy),
            HttpHandshakeObservation {
                outcome: ObservationOutcome::NotTested,
                target_health: TargetHealth::NotEvaluated,
                failure_category: None,
            }
        );
        assert_eq!(
            classify_http_handshake_observation(true, false, false, &unavailable),
            HttpHandshakeObservation {
                outcome: ObservationOutcome::TargetUnavailable,
                target_health: TargetHealth::Unavailable,
                failure_category: Some(FailureCategory::TargetUnavailable),
            }
        );
        assert_eq!(
            classify_http_handshake_observation(true, false, true, &healthy),
            HttpHandshakeObservation {
                outcome: ObservationOutcome::Fail,
                target_health: TargetHealth::Healthy,
                failure_category: Some(FailureCategory::HardValidationFailed),
            }
        );
        assert_eq!(
            classify_http_handshake_observation(true, false, false, &healthy),
            HttpHandshakeObservation {
                outcome: ObservationOutcome::Unknown,
                target_health: TargetHealth::Healthy,
                failure_category: Some(FailureCategory::MeasurementIncomplete),
            }
        );
        assert_eq!(
            classify_http_handshake_observation(true, false, false, &unknown),
            HttpHandshakeObservation {
                outcome: ObservationOutcome::Unknown,
                target_health: TargetHealth::Unknown,
                failure_category: Some(FailureCategory::MeasurementError),
            }
        );
    }

    #[test]
    fn transport_negative_labels_require_healthy_independent_targets() {
        let healthy = TargetHealthEvidence {
            health: TargetHealth::Healthy,
            target_count: 2,
            target_success_count: 2,
            unavailable_count: 0,
            unknown_count: 0,
            rate_limited_count: 0,
            target_identity: Some([7; 32]),
        };
        let unavailable = TargetHealthEvidence {
            health: TargetHealth::Unavailable,
            target_count: 2,
            target_success_count: 0,
            unavailable_count: 2,
            unknown_count: 0,
            rate_limited_count: 0,
            target_identity: Some([8; 32]),
        };
        let unknown = TargetHealthEvidence {
            health: TargetHealth::Unknown,
            target_count: 2,
            target_success_count: 1,
            unavailable_count: 0,
            unknown_count: 1,
            rate_limited_count: 0,
            target_identity: Some([9; 32]),
        };
        let not_evaluated = TargetHealthEvidence {
            health: TargetHealth::NotEvaluated,
            target_count: 0,
            target_success_count: 0,
            unavailable_count: 0,
            unknown_count: 0,
            rate_limited_count: 0,
            target_identity: None,
        };

        let confirmed = classify_transport_observation(
            TransportProbeResult::Fail(FailureCategory::ConnectionTimeout),
            &healthy,
        );
        assert_eq!(confirmed.outcome, ObservationOutcome::Fail);
        assert_eq!(confirmed.target_health, TargetHealth::Healthy);

        let outage = classify_transport_observation(
            TransportProbeResult::Fail(FailureCategory::ConnectionTimeout),
            &unavailable,
        );
        assert_eq!(outage.outcome, ObservationOutcome::TargetUnavailable);
        assert_eq!(outage.target_health, TargetHealth::Unavailable);

        let ambiguous = classify_transport_observation(
            TransportProbeResult::Fail(FailureCategory::ConnectionTimeout),
            &unknown,
        );
        assert_eq!(ambiguous.outcome, ObservationOutcome::Unknown);
        assert_eq!(ambiguous.target_health, TargetHealth::Unknown);

        let unprobed = classify_transport_observation(
            TransportProbeResult::Fail(FailureCategory::ConnectionTimeout),
            &not_evaluated,
        );
        assert_eq!(unprobed.outcome, ObservationOutcome::Unknown);
        assert_eq!(unprobed.target_health, TargetHealth::NotEvaluated);
    }

    #[test]
    fn transport_target_health_pool_is_deterministic_and_rotates_across_runs() {
        let run_ids = [
            "51318789012_1",
            "51318810869_1",
            "51331065744_1",
            "51401475995_1",
        ];
        let pools = run_ids
            .iter()
            .map(|run_id| {
                let pool = super::transport_target_health_pool(run_id);
                assert_eq!(pool.len(), 2);
                assert_ne!(pool[0], pool[1]);
                pool.join("|")
            })
            .collect::<HashSet<_>>();
        assert_eq!(
            super::transport_target_health_pool("51401475995_1"),
            super::transport_target_health_pool("51401475995_1")
        );
        assert!(pools.len() >= 3);
    }

    #[tokio::test]
    async fn transport_observations_preserve_pass_fail_unknown_and_not_tested() {
        let controlled_artifact =
            std::env::var_os("PROXYRIFT_TRANSPORT_OBSERVATION_TEST_ARTIFACT").map(PathBuf::from);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base_path = controlled_artifact
            .as_ref()
            .map(|path| path.with_extension("store"))
            .unwrap_or_else(|| {
                std::env::temp_dir().join(format!(
                    "proxyrift-transport-observation-v2-{}-{nonce}.jsonl",
                    std::process::id()
                ))
            });
        let key =
            ObservationKey::from_secret(&"transport-observation-test-key-".repeat(2)).unwrap();
        let store = ObservationStore::with_key(&base_path, key).unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let pass_address = listener.local_addr().unwrap();
        let accept_task = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            drop(stream);
        });
        let pass_result = tcp_latency_addresses(vec![pass_address]).await;
        accept_task.await.unwrap();
        assert!(matches!(pass_result, TransportProbeResult::Pass(_)));

        let refused_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let refused_address: SocketAddr = refused_listener.local_addr().unwrap();
        drop(refused_listener);
        let refused_result = tcp_latency_addresses(vec![refused_address]).await;
        assert_eq!(
            refused_result,
            TransportProbeResult::Fail(FailureCategory::ConnectionRefused)
        );

        let configs = vec![
            format!(
                "socks5://private-user:private-password@127.0.0.1:{}#private-label",
                pass_address.port()
            ),
            format!(
                "socks5://failed-user:failed-password@127.0.0.1:{}#failed-label",
                refused_address.port()
            ),
            "socks5://unknown-user:unknown-password@does-not-resolve.invalid:1080#unknown-label"
                .to_string(),
            "socks5://timeout-user:timeout-password@timeout.example:1080#timeout-label".to_string(),
            "vless://00000000-0000-0000-0000-000000000001@not-tested.invalid:443?type=kcp"
                .to_string(),
        ];
        let results = vec![
            pass_result,
            refused_result,
            TransportProbeResult::Unknown(FailureCategory::DnsFailure),
            TransportProbeResult::Fail(FailureCategory::ConnectionTimeout),
            TransportProbeResult::NotTested,
        ];
        let healthy_target = TargetHealthEvidence {
            health: TargetHealth::Healthy,
            target_count: 2,
            target_success_count: 2,
            unavailable_count: 0,
            unknown_count: 0,
            rate_limited_count: 0,
            target_identity: Some([5; 32]),
        };
        let healthy_context = super::TransportObservationContext {
            target_health: &healthy_target,
            probe_vantage: None,
        };
        append_transport_observations(
            &store,
            &configs,
            &results,
            &HashMap::new(),
            "transport-observation-test-run",
            now,
            healthy_context,
        );

        let records = store.read(now).unwrap();
        assert_eq!(records.len(), 5);
        assert!(
            records
                .iter()
                .all(|record| record.stage == ObservationStage::TransportReachability)
        );
        assert!(records.iter().all(|record| record.backend.is_none()));
        assert!(records.iter().any(|record| {
            record.outcome == ObservationOutcome::Pass
                && record.probe_profile == Some(ProbeProfile::TransportTcpConnect)
                && record.median_latency_ms.is_some()
        }));
        assert!(records.iter().any(|record| {
            record.outcome == ObservationOutcome::Fail
                && record.failure_category == Some(FailureCategory::ConnectionRefused)
                && record.attempts == 1
                && record.successes == 0
        }));
        let pass_record = records
            .iter()
            .find(|record| record.outcome == ObservationOutcome::Pass)
            .unwrap();
        assert_eq!(pass_record.target_health, TargetHealth::Healthy);
        assert_eq!(pass_record.target_count, Some(2));
        assert_eq!(pass_record.target_success_count, Some(2));
        assert!(pass_record.target_fingerprint.is_some());

        let timeout_record = records
            .iter()
            .find(|record| record.failure_category == Some(FailureCategory::ConnectionTimeout))
            .unwrap();
        assert_eq!(timeout_record.outcome, ObservationOutcome::Fail);
        assert_eq!(timeout_record.target_health, TargetHealth::Healthy);
        assert_eq!(timeout_record.target_count, Some(2));
        assert_eq!(timeout_record.successes, 0);

        let unknown_record = records
            .iter()
            .find(|record| record.failure_category == Some(FailureCategory::DnsFailure))
            .unwrap();
        assert_eq!(unknown_record.outcome, ObservationOutcome::Unknown);
        assert_eq!(unknown_record.target_health, TargetHealth::Healthy);
        assert!(unknown_record.target_fingerprint.is_some());

        let refused_record = records
            .iter()
            .find(|record| record.failure_category == Some(FailureCategory::ConnectionRefused))
            .unwrap();
        assert_eq!(refused_record.outcome, ObservationOutcome::Fail);
        assert_eq!(refused_record.target_health, TargetHealth::NotEvaluated);

        let not_tested_record = records
            .iter()
            .find(|record| record.outcome == ObservationOutcome::NotTested)
            .unwrap();
        assert_eq!(not_tested_record.target_health, TargetHealth::NotEvaluated);
        assert_eq!(not_tested_record.attempts, 0);
        assert_eq!(not_tested_record.failure_category, None);

        let serialized = serde_json::to_string(&records).unwrap();
        let stored = std::fs::read_to_string(store.path()).unwrap();
        for secret in [
            "socks5://",
            "private-user",
            "private-password",
            "private-label",
            "failed-user",
            "failed-password",
            "failed-label",
            "unknown-user",
            "unknown-password",
            "timeout-password",
            "timeout-label",
            "not-tested.invalid",
        ] {
            assert!(!serialized.contains(secret));
            assert!(!stored.contains(secret));
        }

        if let Some(path) = controlled_artifact.as_ref() {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::copy(store.path(), path).unwrap();
            let artifact = std::fs::read_to_string(path).unwrap();
            assert_eq!(artifact, stored);
            for secret in [
                "socks5://",
                "private-password",
                "failed-password",
                "unknown-password",
            ] {
                assert!(!artifact.contains(secret));
            }
        }

        let lock_path = store.path().with_file_name(format!(
            "{}.lock",
            store.path().file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_file(store.path());
        let _ = std::fs::remove_file(lock_path);
    }
}

#[cfg(test)]
mod uri_emoji_tests {
    use super::percent_encode_emoji_characters;

    #[test]
    fn percent_encodes_emoji_as_utf8_without_losing_uri_bytes() {
        let flag = format!(
            "{}{}",
            char::from_u32(0x1F1E8).unwrap(),
            char::from_u32(0x1F1F3).unwrap()
        );
        let config = format!("vless://example.com:443?path=/ws{flag}");
        let encoded = percent_encode_emoji_characters(&config);
        assert!(encoded.contains("%F0%9F%87%A8%F0%9F%87%B3"));
        assert!(
            !encoded
                .chars()
                .any(|character| super::is_emoji_codepoint(character as u32))
        );
    }
}

#[cfg(test)]
mod http_handshake_timeout_tests {
    use super::{HTTP_HANDSHAKE_MAX_LATENCY_MS, HTTP_HANDSHAKE_TIMEOUT_SECS};

    #[test]
    fn handshake_timeout_and_logged_latency_are_three_seconds() {
        assert_eq!(HTTP_HANDSHAKE_TIMEOUT_SECS, 3);
        assert_eq!(HTTP_HANDSHAKE_MAX_LATENCY_MS, 3000.0);
    }
}

#[cfg(test)]
mod bounded_collection_tests {
    use super::{
        MAX_CONFIGS_PER_SOURCE, add_source_config, extract_configs, source_content_fingerprint,
    };
    use std::collections::{BinaryHeap, HashMap, HashSet};

    fn collect_pool(configs: &[String], limit: usize) -> HashMap<String, (String, HashSet<usize>)> {
        let mut pool = HashMap::new();
        let mut priorities = BinaryHeap::new();
        for config in configs {
            add_source_config(&mut pool, &mut priorities, config.clone(), 0, limit);
        }
        pool
    }

    #[test]
    fn source_extraction_is_bounded() {
        let mut source = String::new();
        for index in 0..(MAX_CONFIGS_PER_SOURCE + 10) {
            source.push_str(&format!(
                "vless://00000000-0000-0000-0000-000000000001@node{index}.example.com:443?security=tls\n"
            ));
        }

        assert_eq!(extract_configs(&source).len(), MAX_CONFIGS_PER_SOURCE);
    }

    #[test]
    fn source_fingerprint_covers_content_beyond_extracted_candidates() {
        assert_ne!(
            source_content_fingerprint("first candidate\nadditional data A"),
            source_content_fingerprint("first candidate\nadditional data B")
        );
    }

    #[test]
    fn bounded_candidate_selection_is_stable_across_input_order() {
        let configs = (0..100)
            .map(|index| format!(
                "vless://00000000-0000-0000-0000-000000000001@node{index}.example.com:443?security=tls"
            ))
            .collect::<Vec<_>>();
        let mut reversed = configs.clone();
        reversed.reverse();

        let forward_keys = collect_pool(&configs, 20)
            .into_keys()
            .collect::<HashSet<_>>();
        let reverse_keys = collect_pool(&reversed, 20)
            .into_keys()
            .collect::<HashSet<_>>();

        assert_eq!(forward_keys, reverse_keys);
        assert_eq!(forward_keys.len(), 20);
    }

    #[test]
    fn equivalent_configs_keep_source_attribution() {
        let configs = [
            "vless://00000000-0000-0000-0000-000000000001@example.com:443#first",
            "vless://00000000-0000-0000-0000-000000000001@example.com:443#second",
        ];
        let mut pool = HashMap::new();
        let mut priorities = BinaryHeap::new();
        for (source_index, config) in configs.into_iter().enumerate() {
            add_source_config(
                &mut pool,
                &mut priorities,
                config.to_string(),
                source_index,
                1,
            );
        }

        assert_eq!(pool.len(), 1);
        assert_eq!(
            pool.values().next().unwrap().1,
            HashSet::from([0usize, 1usize])
        );
    }
}

#[cfg(test)]
mod stale_probe_budget_tests {
    use super::{MAX_STALE_PROBE_CONFIGS, add_changed_stale_probe_configs};
    use std::collections::{BinaryHeap, HashMap, HashSet};

    fn configs(prefix: &str, count: usize) -> Vec<String> {
        (0..count)
            .map(|index| {
                format!(
                    "vless://00000000-0000-0000-0000-000000000001@node{index}.{prefix}.example.com:443?security=tls"
                )
            })
            .collect()
    }

    type CandidatePool = HashMap<String, (String, HashSet<usize>)>;
    type Priorities = BinaryHeap<([u8; 32], String)>;
    type ProbeBatch<'a> = (usize, Option<&'a str>, Option<&'a str>, Vec<String>);

    fn collect(batches: Vec<ProbeBatch<'_>>) -> CandidatePool {
        let mut candidates = CandidatePool::new();
        let mut priorities = Priorities::new();
        for (source_index, previous, current, source_configs) in batches {
            add_changed_stale_probe_configs(
                source_configs,
                source_index,
                previous,
                current,
                &mut candidates,
                &mut priorities,
            );
        }
        candidates
    }

    #[test]
    fn unchanged_sources_do_not_consume_the_changed_source_budget() {
        let unchanged = configs("unchanged", MAX_STALE_PROBE_CONFIGS);
        let changed = configs("changed", MAX_STALE_PROBE_CONFIGS + 3);
        let candidates = collect(vec![
            (0, Some("same"), Some("same"), unchanged),
            (1, Some("old"), Some("new"), changed),
        ]);

        assert_eq!(candidates.len(), MAX_STALE_PROBE_CONFIGS);
        assert!(candidates.values().all(|(config, sources)| {
            config.contains(".changed.example.com") && sources == &HashSet::from([1usize])
        }));
    }

    #[test]
    fn changed_source_selection_is_independent_of_completion_order() {
        let batches = vec![
            (
                3,
                Some("same"),
                Some("same"),
                configs("unchanged", MAX_STALE_PROBE_CONFIGS),
            ),
            (
                1,
                Some("old-a"),
                Some("new-a"),
                configs("alpha", MAX_STALE_PROBE_CONFIGS / 2 + 100),
            ),
            (
                2,
                Some("old-b"),
                Some("new-b"),
                configs("beta", MAX_STALE_PROBE_CONFIGS / 2 + 100),
            ),
        ];

        let forward = collect(batches.clone());
        let reverse = collect(batches.into_iter().rev().collect());

        assert_eq!(forward, reverse);
        assert_eq!(forward.len(), MAX_STALE_PROBE_CONFIGS);
        assert!(
            forward
                .values()
                .all(|(_, sources)| sources.iter().all(|source| *source != 3))
        );
    }
}

#[cfg(test)]
mod runtime_observation_evidence_tests {
    use super::{
        EvidenceKind, ObservationOutcome, ObservationStage, RuntimeObservationEvent, TargetHealth,
    };
    use std::collections::HashSet;

    #[test]
    fn static_classification_stages_do_not_claim_probe_evidence() {
        let sources = HashSet::new();
        for stage in [
            ObservationStage::ProtocolCompatibility,
            ObservationStage::CandidateEligibility,
        ] {
            let event = RuntimeObservationEvent::new(
                "socks5://node.example:1080",
                Some(&sources),
                stage,
                ObservationOutcome::Pass,
                TargetHealth::NotEvaluated,
                None,
                Some(EvidenceKind::DerivedSelection),
            );
            assert_eq!(event.evidence_kind, None);
        }

        let transport = RuntimeObservationEvent::new(
            "socks5://node.example:1080",
            Some(&sources),
            ObservationStage::TransportReachability,
            ObservationOutcome::Pass,
            TargetHealth::NotEvaluated,
            None,
            Some(EvidenceKind::DirectProbe),
        );
        assert_eq!(transport.evidence_kind, Some(EvidenceKind::DirectProbe));
    }
}

#[cfg(test)]
mod observation_inventory_tests {
    use super::{
        CollectionOutcome, MAX_CONFIGS_PER_SOURCE, observation_inventory_is_complete,
        observation_restore_status_is_complete,
    };
    use std::collections::HashSet;

    #[test]
    fn observation_inventory_cleanup_requires_complete_uncapped_source_fetches() {
        assert!(observation_restore_status_is_complete(Some(
            "{\"complete\":true}"
        )));
        assert!(!observation_restore_status_is_complete(Some(
            "{\"complete\":false}"
        )));
        assert!(!observation_restore_status_is_complete(None));
        assert!(!observation_restore_status_is_complete(Some("not-json")));
        let inventory_sources = HashSet::from(["source-a".to_string(), "source-b".to_string()]);
        let complete = vec![
            (
                "source-a".to_string(),
                CollectionOutcome::Success(100),
                Some("fingerprint-a".to_string()),
            ),
            (
                "source-b".to_string(),
                CollectionOutcome::Success(50),
                Some("fingerprint-b".to_string()),
            ),
        ];
        assert!(observation_inventory_is_complete(
            &inventory_sources,
            &complete
        ));

        let failed = vec![
            (
                "source-a".to_string(),
                CollectionOutcome::Success(100),
                Some("fingerprint-a".to_string()),
            ),
            ("source-b".to_string(), CollectionOutcome::Failed, None),
        ];
        assert!(!observation_inventory_is_complete(
            &inventory_sources,
            &failed
        ));

        let empty = vec![
            (
                "source-a".to_string(),
                CollectionOutcome::Success(100),
                Some("fingerprint-a".to_string()),
            ),
            (
                "source-b".to_string(),
                CollectionOutcome::Success(0),
                Some("fingerprint-b".to_string()),
            ),
        ];
        assert!(!observation_inventory_is_complete(
            &inventory_sources,
            &empty
        ));

        let capped_source = vec![
            (
                "source-a".to_string(),
                CollectionOutcome::Success(MAX_CONFIGS_PER_SOURCE),
                Some("fingerprint-a".to_string()),
            ),
            (
                "source-b".to_string(),
                CollectionOutcome::Success(50),
                Some("fingerprint-b".to_string()),
            ),
        ];
        assert!(!observation_inventory_is_complete(
            &inventory_sources,
            &capped_source
        ));

        let many_sources = (0..61)
            .map(|index| format!("source-{index}"))
            .collect::<HashSet<_>>();
        let oversized_inventory = (0..61)
            .map(|index| {
                (
                    format!("source-{index}"),
                    CollectionOutcome::Success(1_000),
                    Some(format!("fingerprint-{index}")),
                )
            })
            .collect::<Vec<_>>();
        assert!(!observation_inventory_is_complete(
            &many_sources,
            &oversized_inventory
        ));
    }
}

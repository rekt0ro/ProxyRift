use crate::observation_v2::{FailureCategory, TargetHealth};
use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use blake2::{digest::consts::U32, Blake2b, Digest};
use futures::stream::{self, StreamExt};
use percent_encoding::percent_decode_str;
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::net::IpAddr;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};
use url::{Host, Url};

pub const PRIMARY_TARGET: &str = "http://cp.cloudflare.com/";
pub const GOOGLE_GENERATE_204_TARGET: &str = "https://www.google.com/generate_204";
pub const STRICT_THROUGHPUT_TARGET: &str = "https://speedtest2.serverius.net/files/100mb.bin";
pub const WOBCOM_SPEEDTEST_100MB_TARGET: &str = "https://speedtest.wobcom.de/sparsefiles/100M";
pub const TRUEFILESIZE_SPEEDTEST_100MB_TARGET: &str =
    "https://cdn.truefilesize.com/test/test-10mb.bin";
pub const CACHEFLY_SPEEDTEST_100MB_TARGET: &str = "https://cachefly.cachefly.net/100mb.test";
pub const STRICT_THROUGHPUT_TARGETS: &[&str] = &[
    STRICT_THROUGHPUT_TARGET,
    WOBCOM_SPEEDTEST_100MB_TARGET,
    TRUEFILESIZE_SPEEDTEST_100MB_TARGET,
    CACHEFLY_SPEEDTEST_100MB_TARGET,
];
pub const LIGHT_TRANSFER_STABILITY_TARGETS: &[&str] = &[
    STRICT_THROUGHPUT_TARGET,
    WOBCOM_SPEEDTEST_100MB_TARGET,
    TRUEFILESIZE_SPEEDTEST_100MB_TARGET,
    CACHEFLY_SPEEDTEST_100MB_TARGET,
];
pub const LIGHT_TRANSFER_MINIMUM_TARGETS: usize = 1;
pub const STRICT_THROUGHPUT_BYTES: usize = 10_485_760;
pub const LIGHT_TRANSFER_STABILITY_BYTES: usize = 1_048_576;
pub const SUSTAINED_STREAM_SEGMENTS: usize = 3;
pub const SUSTAINED_STREAM_SEGMENT_BYTES: usize = 1_048_576;
pub const SUSTAINED_STREAM_MAX_IDLE: Duration = Duration::from_secs(4);
pub const SUSTAINED_THROUGHPUT_TIMEOUT: Duration = Duration::from_secs(15);
pub const MAX_RESPONSE_BYTES: usize = 65536;
pub const MIN_RESPONSE_BYTES: usize = 1;
pub const STABILITY_ATTEMPTS: usize = 3;
pub const MIN_SUCCESSFUL_ATTEMPTS: usize = 2;
pub const MIN_SUCCESSFUL_TARGETS: usize = 2;
pub const STRICT_STABILITY_ATTEMPTS: usize = 6;
pub const STRICT_MIN_SUCCESSFUL_ATTEMPTS: usize = 4;
pub const STRICT_MIN_SUCCESSFUL_TARGETS: usize = 2;
pub const STRICT_INTER_ATTEMPT_DELAY: Duration = Duration::from_secs(1);
pub const STRICT_LATE_SUCCESS_STREAK: usize = 2;
pub const STRICT_RECONNECT_AFTER_ATTEMPTS: &[usize] = &[3];
pub const STRICT_SECONDARY_ATTEMPTS: usize = 2;
pub const STRICT_SECONDARY_MIN_SUCCESSFUL_ATTEMPTS: usize = 1;
pub const MAX_LATENCY_MS: f64 = 800.0;
const PUBLIC_DNS_TIMEOUT: Duration = Duration::from_secs(3);
const PUBLIC_TCP_HOST_CACHE_TTL: Duration = Duration::from_secs(60);
const MAX_PUBLIC_TCP_HOST_CACHE_ENTRIES: usize = 4096;

type PublicTcpHostCache = HashMap<(String, u16), (Instant, IpAddr)>;

static PUBLIC_TCP_HOST_CACHE: OnceLock<Mutex<PublicTcpHostCache>> = OnceLock::new();
pub const CORE_START_TIMEOUT: Duration = Duration::from_secs(5);
const TARGET_HEALTH_TIMEOUT: Duration = Duration::from_secs(3);
const MIN_INDEPENDENT_TARGETS: usize = 2;
const MAX_CORE_FAILURES_PER_VALIDATION: usize = 12;
const MAX_ADAPTIVE_BATCH_SIZE: usize = 800;
const MIN_ADAPTIVE_BATCH_SIZE: usize = 128;
pub const RATE_LIMIT_DEFAULT_WAIT: Duration = Duration::from_secs(5);
pub const RATE_LIMIT_MIN_WAIT: Duration = Duration::from_secs(1);
pub const RATE_LIMIT_MAX_WAIT: Duration = Duration::from_secs(300);
const RATE_LIMIT_JITTER_BASE_MS: u64 = 150;
const RATE_LIMIT_JITTER_STEP_MS: u64 = 100;
const TARGET_RATE_LIMIT_WINDOW: Duration = Duration::from_secs(30);
const TARGET_RATE_LIMIT_COOLDOWN: Duration = Duration::from_secs(90);
const TARGET_RATE_LIMIT_THRESHOLD: u8 = 8;
const TARGET_POOL_PROBE_CHUNK_SIZE: usize = 8;
const TARGET_POOL_MAX_PROBE_CHUNK_SIZE: usize = 32;
const TARGET_POOL_FAST_SCORE_THRESHOLD: f64 = 0.78;
const TARGET_PERFORMANCE_EXPLORATION_WEIGHT: f64 = 0.50;

fn next_target_pool_probe_chunk_size(current: usize, maximum: usize, rate_limits: u64) -> usize {
    let maximum = maximum.max(1);
    if rate_limits > 0 {
        TARGET_POOL_PROBE_CHUNK_SIZE.min(maximum)
    } else {
        current.max(1).saturating_mul(2).min(maximum)
    }
}

static RATE_LIMIT_EVENTS: AtomicU64 = AtomicU64::new(0);
static LAST_TARGET_HEALTH_SUMMARY: OnceLock<Mutex<Option<(usize, usize)>>> = OnceLock::new();

fn should_log_target_health_summary(usable: usize, total: usize) -> bool {
    let mut last = LAST_TARGET_HEALTH_SUMMARY
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if *last == Some((usable, total)) {
        false
    } else {
        *last = Some((usable, total));
        true
    }
}

#[derive(Default)]
struct TargetRateLimitState {
    total_events: u64,
    recent_events: u8,
    last_event: Option<Instant>,
    cooldown_until: Option<Instant>,
}

static TARGET_RATE_LIMIT_STATES: OnceLock<Mutex<HashMap<String, TargetRateLimitState>>> =
    OnceLock::new();

#[derive(Clone, Copy, Debug, Default)]
struct TargetPerformanceState {
    probes: u64,
    successes: u64,
    rate_limits: u64,
    successful_latency_ms_per_mib: f64,
}

static TARGET_PERFORMANCE_STATES: OnceLock<Mutex<HashMap<String, TargetPerformanceState>>> =
    OnceLock::new();

fn target_rate_limit_key(target: &str) -> Option<String> {
    Url::parse(target)
        .ok()
        .and_then(|url| url.host_str().map(str::to_ascii_lowercase))
}

pub(crate) fn record_target_rate_limit(target: &str) {
    RATE_LIMIT_EVENTS.fetch_add(1, Ordering::AcqRel);
    let Some(key) = target_rate_limit_key(target) else {
        return;
    };
    let now = Instant::now();
    let states = TARGET_RATE_LIMIT_STATES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut states = states
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let state = states.entry(key.clone()).or_default();
    state.total_events = state.total_events.saturating_add(1);
    state.recent_events = match state.last_event {
        Some(last) if now.duration_since(last) <= TARGET_RATE_LIMIT_WINDOW => {
            state.recent_events.saturating_add(1)
        }
        _ => 1,
    };
    state.last_event = Some(now);

    let cooldown_was_open = state.cooldown_until.is_some_and(|until| until > now);
    if state.recent_events >= TARGET_RATE_LIMIT_THRESHOLD {
        state.cooldown_until = Some(now + TARGET_RATE_LIMIT_COOLDOWN);
        if !cooldown_was_open {
            println!(
                "[WARN] [Targets] Rate-limit circuit opened | Host: {key} | Cooling down for {}s",
                TARGET_RATE_LIMIT_COOLDOWN.as_secs()
            );
        }
    }
}

pub fn target_is_rate_limited(target: &str) -> bool {
    let Some(key) = target_rate_limit_key(target) else {
        return false;
    };
    let Some(states) = TARGET_RATE_LIMIT_STATES.get() else {
        return false;
    };
    let mut states = states
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(state) = states.get_mut(&key) else {
        return false;
    };
    match state.cooldown_until {
        Some(until) if until > Instant::now() => true,
        Some(_) => {
            state.cooldown_until = None;
            state.recent_events = 0;
            state.last_event = None;
            false
        }
        None => false,
    }
}

pub fn target_rate_limit_events(target: &str) -> u64 {
    let Some(key) = target_rate_limit_key(target) else {
        return 0;
    };
    let Some(states) = TARGET_RATE_LIMIT_STATES.get() else {
        return 0;
    };
    let states = states
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    states
        .get(&key)
        .map(|state| state.total_events)
        .unwrap_or(0)
}

fn record_target_performance(
    target: &str,
    probes: u64,
    successes: u64,
    rate_limits: u64,
    successful_latency_ms_per_mib: f64,
) {
    if probes == 0 {
        return;
    }

    let Some(key) = target_rate_limit_key(target) else {
        return;
    };
    let states = TARGET_PERFORMANCE_STATES.get_or_init(|| Mutex::new(HashMap::new()));
    let mut states = states
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let state = states.entry(key).or_default();

    state.probes = state.probes.saturating_add(probes);
    state.successes = state.successes.saturating_add(successes.min(probes));
    state.rate_limits = state.rate_limits.saturating_add(rate_limits.min(probes));
    if successful_latency_ms_per_mib.is_finite() && successful_latency_ms_per_mib > 0.0 {
        state.successful_latency_ms_per_mib += successful_latency_ms_per_mib;
    }
}

pub fn target_performance_score(target: &str) -> f64 {
    let Some(key) = target_rate_limit_key(target) else {
        return TARGET_PERFORMANCE_EXPLORATION_WEIGHT;
    };
    let Some(states) = TARGET_PERFORMANCE_STATES.get() else {
        return TARGET_PERFORMANCE_EXPLORATION_WEIGHT;
    };
    let states = states
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(state) = states.get(&key) else {
        return TARGET_PERFORMANCE_EXPLORATION_WEIGHT;
    };
    if state.probes == 0 {
        return TARGET_PERFORMANCE_EXPLORATION_WEIGHT;
    }

    let probes = state.probes as f64;
    let confidence = probes / (probes + 8.0);
    let pass_rate = ((state.successes as f64 + 2.0) / (probes + 4.0)).clamp(0.05, 0.98);
    let average_latency_ms_per_mib = if state.successes == 0 {
        60_000.0
    } else {
        (state.successful_latency_ms_per_mib / state.successes as f64).clamp(0.0, 60_000.0)
    };
    let speed_factor = 10_000.0 / (10_000.0 + average_latency_ms_per_mib);
    let rate_limit_rate = (state.rate_limits as f64 / probes).clamp(0.0, 1.0);
    let quality = pass_rate * speed_factor * (1.0 - rate_limit_rate.min(0.90));
    let exploration = TARGET_PERFORMANCE_EXPLORATION_WEIGHT * (8.0 / (probes + 8.0));

    (confidence * quality + exploration).clamp(0.0, 1.0)
}

fn target_performance_diagnostics(target: &str) -> String {
    let score = target_performance_score(target);
    let Some(key) = target_rate_limit_key(target) else {
        return format!("probes=0 score={score:.3}");
    };
    let Some(states) = TARGET_PERFORMANCE_STATES.get() else {
        return format!("probes=0 score={score:.3}");
    };
    let states = states
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(state) = states.get(&key) else {
        return format!("probes=0 score={score:.3}");
    };
    if state.probes == 0 {
        return format!("probes=0 score={score:.3}");
    }

    let pass_rate = state.successes as f64 * 100.0 / state.probes as f64;
    let average_latency = if state.successes == 0 {
        0.0
    } else {
        state.successful_latency_ms_per_mib / state.successes as f64
    };
    format!(
        "probes={} pass={pass_rate:.0}% rate-limits={} avg={average_latency:.0}ms/MiB score={score:.3}",
        state.probes, state.rate_limits
    )
}

fn sort_targets_by_performance(targets: &mut [Url]) {
    let mut ranked = targets
        .iter()
        .cloned()
        .map(|target| {
            let rate_limited = target_is_rate_limited(target.as_str());
            (
                rate_limited,
                target_performance_score(target.as_str()),
                target,
            )
        })
        .collect::<Vec<_>>();
    ranked.sort_by(
        |(left_limited, left_score, left_target), (right_limited, right_score, right_target)| {
            left_limited
                .cmp(right_limited)
                .then_with(|| right_score.total_cmp(left_score))
                .then_with(|| left_target.host_str().cmp(&right_target.host_str()))
        },
    );
    for (slot, (_, _, target)) in targets.iter_mut().zip(ranked) {
        *slot = target;
    }
}

fn initial_target_pool_probe_chunk_size(maximum: usize, performance_score: f64) -> usize {
    let maximum = maximum.max(1);
    if performance_score >= TARGET_POOL_FAST_SCORE_THRESHOLD {
        maximum
    } else {
        TARGET_POOL_PROBE_CHUNK_SIZE.min(maximum).max(1)
    }
}

#[derive(Clone, Debug)]
pub struct ProxyMetrics {
    pub successes: usize,
    pub attempts: usize,
    pub median_ms: f64,
    pub min_ms: f64,
    pub jitter_ms: f64,
    pub throughput_kbps: f64,
    pub successful_targets: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ProbeAttemptEvidence {
    pub attempt_index: u32,
    pub target: String,
    pub reconnect: bool,
    pub passed: bool,
    pub failure_category: Option<FailureCategory>,
    pub latency_ms: Option<f64>,
    pub bytes_transferred: u64,
    pub duration_ms: f64,
}

#[derive(Clone, Debug)]
pub struct CandidateValidationEvidence {
    pub metrics: Option<ProxyMetrics>,
    pub passed: bool,
    pub failure_category: Option<FailureCategory>,
    pub attempts: usize,
    pub successes: usize,
    pub bytes_transferred: u64,
    pub duration_ms: f64,
    pub reconnect_attempted: bool,
    pub reconnect_metrics: Option<ProxyMetrics>,
    pub reconnect_failure_category: Option<FailureCategory>,
    pub reconnect_bytes_transferred: u64,
    pub reconnect_duration_ms: f64,
    pub probe_attempts: Vec<ProbeAttemptEvidence>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ValidationPolicy {
    pub(crate) max_latency_ms: f64,
    pub(crate) stability_attempts: usize,
    pub(crate) min_successful_attempts: usize,
    pub(crate) min_successful_targets: usize,
    pub(crate) minimum_body_bytes: Option<usize>,
    pub(crate) sustained_stream_segments: Option<usize>,
    pub(crate) sustained_stream_max_idle: Option<Duration>,
    pub(crate) secondary_attempts: usize,
    pub(crate) secondary_min_successful_attempts: usize,
    pub(crate) fresh_connections_each_request: bool,
    pub(crate) target_pool_mode: bool,
    pub(crate) preserve_target_order: bool,
}

impl ValidationPolicy {
    pub(crate) const fn new(
        max_latency_ms: f64,
        stability_attempts: usize,
        min_successful_attempts: usize,
        min_successful_targets: usize,
    ) -> Self {
        Self {
            max_latency_ms,
            stability_attempts,
            min_successful_attempts,
            min_successful_targets,
            minimum_body_bytes: None,
            sustained_stream_segments: None,
            sustained_stream_max_idle: None,
            secondary_attempts: STRICT_SECONDARY_ATTEMPTS,
            secondary_min_successful_attempts: STRICT_SECONDARY_MIN_SUCCESSFUL_ATTEMPTS,
            fresh_connections_each_request: false,
            target_pool_mode: false,
            preserve_target_order: false,
        }
    }

    pub(crate) const fn consumer(max_latency_ms: f64) -> Self {
        Self {
            max_latency_ms,
            stability_attempts: 4,
            min_successful_attempts: 3,
            min_successful_targets: 2,
            minimum_body_bytes: None,
            sustained_stream_segments: None,
            sustained_stream_max_idle: None,
            secondary_attempts: 1,
            secondary_min_successful_attempts: 1,
            fresh_connections_each_request: true,
            target_pool_mode: false,
            preserve_target_order: false,
        }
    }

    pub(crate) const fn with_minimum_body_bytes(mut self, minimum_body_bytes: usize) -> Self {
        self.minimum_body_bytes = Some(minimum_body_bytes);
        self
    }

    pub(crate) const fn with_target_pool(mut self) -> Self {
        self.target_pool_mode = true;
        self
    }

    pub(crate) const fn with_ordered_target_pool(mut self) -> Self {
        self.target_pool_mode = true;
        self.preserve_target_order = true;
        self
    }

    pub(crate) const fn with_sustained_stream(
        mut self,
        segments: usize,
        minimum_body_bytes: usize,
        max_idle_gap: Duration,
    ) -> Self {
        self.minimum_body_bytes = Some(minimum_body_bytes);
        self.sustained_stream_segments = Some(if segments == 0 { 1 } else { segments });
        self.sustained_stream_max_idle = Some(max_idle_gap);
        self
    }
}

type ParsedConfig = (String, Value);
type RejectedConfig = (String, String);

#[derive(Clone, Copy, Debug)]
pub(crate) struct ProbeSample {
    pub(crate) latency_ms: f64,
    pub(crate) bytes: usize,
}

pub(crate) fn latency_jitter(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return 0.0;
    }

    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let variance = values
        .iter()
        .map(|value| {
            let delta = *value - mean;
            delta * delta
        })
        .sum::<f64>()
        / values.len() as f64;

    variance.sqrt()
}

pub(crate) fn throughput_kbps(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }

    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);

    let middle = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        sorted[middle]
    } else {
        (sorted[middle - 1] + sorted[middle]) / 2.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProbeError {
    Failed(FailureCategory),
    FailedWithBytes {
        category: FailureCategory,
        bytes_transferred: usize,
    },
    RateLimited,
    TargetCoolingDown,
}

pub(crate) fn classify_probe_failure_message(message: &str) -> FailureCategory {
    let message = message.to_ascii_lowercase();
    if message.contains("dns")
        || message.contains("name or service not known")
        || message.contains("name resolution")
        || message.contains("failed to lookup")
        || message.contains("no such host")
        || message.contains("could not resolve")
        || message.contains("failed to resolve")
    {
        FailureCategory::DnsFailure
    } else if message.contains("connection refused")
        || message.contains("actively refused")
        || message.contains("refused connection")
    {
        FailureCategory::ConnectionRefused
    } else if message.contains("certificate")
        || message.contains("tls")
        || message.contains("ssl")
        || message.contains("unknown issuer")
        || message.contains("sni")
        || message.contains("server name")
    {
        FailureCategory::TlsFailure
    } else if message.contains("connect timed out")
        || message.contains("connect timeout")
        || message.contains("connection timed out")
        || message.contains("connection timeout")
    {
        FailureCategory::ConnectionTimeout
    } else if message.contains("timed out") || message.contains("timeout") {
        FailureCategory::ProxyTimeout
    } else if message.contains("connection reset")
        || message.contains("reset by peer")
        || message.contains("broken pipe")
        || message.contains("unexpected eof")
        || message.contains("connection aborted")
        || message.contains("remote closed")
    {
        FailureCategory::ProxyReset
    } else if message.contains("407")
        || message.contains("proxy authentication")
        || message.contains("proxy auth")
        || message.contains("socks authentication")
        || message.contains("socks5 authentication")
    {
        FailureCategory::AuthenticationFailure
    } else if message.contains("401")
        || message.contains("403")
        || message.contains("forbidden")
        || message.contains("blocked")
    {
        FailureCategory::UpstreamBlocked
    } else if message.contains("400")
        || message.contains("405")
        || message.contains("426")
        || message.contains("protocol mismatch")
        || message.contains("unsupported protocol")
        || message.contains("protocol handshake")
        || message.contains("unexpected protocol")
    {
        FailureCategory::ProtocolMismatch
    } else if message.contains("shorter than")
        || message.contains("stalled")
        || message.contains("incomplete")
    {
        FailureCategory::MeasurementIncomplete
    } else if message.contains("response body")
        || message.contains("malformed")
        || message.contains("invalid payload")
    {
        FailureCategory::MalformedResponse
    } else {
        FailureCategory::ProxyConnection
    }
}

pub(crate) fn classify_probe_reqwest_error(error: &reqwest::Error) -> FailureCategory {
    if error.is_connect() && error.is_timeout() {
        return FailureCategory::ConnectionTimeout;
    }
    if error.is_timeout() {
        return FailureCategory::ProxyTimeout;
    }
    let mut message = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        message.push(' ');
        message.push_str(&cause.to_string());
        source = cause.source();
    }
    if error.is_connect() || error.is_body() {
        classify_probe_failure_message(&message)
    } else if error.is_decode() {
        FailureCategory::MalformedResponse
    } else {
        FailureCategory::MeasurementError
    }
}

fn classify_http_probe_status(status: u16) -> FailureCategory {
    match status {
        407 => FailureCategory::AuthenticationFailure,
        401 | 403 => FailureCategory::UpstreamBlocked,
        400 | 405 | 426 => FailureCategory::ProtocolMismatch,
        408 | 504 => FailureCategory::ProxyTimeout,
        500..=599 => FailureCategory::UpstreamBlocked,
        _ => FailureCategory::MalformedResponse,
    }
}

fn clean(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

fn scheme_of(config: &str) -> String {
    config
        .split_once("://")
        .map(|(scheme, _)| scheme.to_ascii_lowercase())
        .filter(|scheme| !scheme.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

pub(crate) fn uses_udp_transport(config: &str) -> bool {
    matches!(
        scheme_of(clean(config)).as_str(),
        "hysteria" | "hysteria2" | "hy2" | "tuic" | "wg"
    )
}

pub fn read_lines(path: &str) -> Result<Vec<String>, String> {
    let content = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let mut seen = HashSet::new();
    Ok(content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| seen.insert((*line).to_string()))
        .map(ToOwned::to_owned)
        .collect())
}

fn write_atomic(path: &str, bytes: &[u8]) -> Result<(), String> {
    let temporary = format!("{path}.tmp");

    fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
    if let Err(error) = fs::rename(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error.to_string());
    }
    Ok(())
}

pub fn write_lines(path: &str, values: &[String]) -> Result<(), String> {
    let mut content = values.join("\n");

    if !values.is_empty() {
        content.push('\n');
    }

    write_atomic(path, content.as_bytes())
}

fn b64decode(value: &str) -> Option<Vec<u8>> {
    let value = value.trim();
    let mut padded = value.to_string();
    while !padded.len().is_multiple_of(4) {
        padded.push('=');
    }

    for candidate in [value, padded.as_str()] {
        if let Some(bytes) = [
            STANDARD.decode(candidate),
            URL_SAFE.decode(candidate),
            URL_SAFE_NO_PAD.decode(candidate),
        ]
        .into_iter()
        .find_map(Result::ok)
        {
            return Some(bytes);
        }
    }
    None
}

fn first_query(url: &Url, names: &[&str], default: Option<&str>) -> String {
    for (key, value) in url.query_pairs() {
        if names.iter().any(|name| key.eq_ignore_ascii_case(name)) && !value.is_empty() {
            return value.into_owned();
        }
    }
    default.unwrap_or_default().to_string()
}

fn hysteria_v1_protocol(url: &Url) -> String {
    for name in ["obfs-protocol", "protocol"] {
        let value = first_query(url, &[name], Some(""));
        if !value.trim().is_empty() {
            return value;
        }
    }
    "udp".to_string()
}

fn repair_websocket_early_data(value: &str) -> Option<String> {
    let mut normalized = value.trim().to_string();
    if normalized.is_empty() {
        return None;
    }

    const COMMON_QUERY_KEYS: &[&str] = &[
        "security=",
        "sni=",
        "host=",
        "type=",
        "path=",
        "fp=",
        "fingerprint=",
        "encryption=",
        "alpn=",
        "packetEncoding=",
        "headerType=",
        "flow=",
        "allowInsecure=",
        "insecure=",
        "eh=",
        "earlyDataHeaderName=",
        "early_data_header_name=",
        "maxEarlyData=",
        "max_early_data=",
        "ed=",
    ];

    for _ in 0..5 {
        normalized = normalized.trim().to_string();
        if normalized.bytes().all(|byte| byte.is_ascii_digit()) {
            return Some(normalized);
        }

        let digits_len = normalized
            .bytes()
            .take_while(|byte| byte.is_ascii_digit())
            .count();

        if digits_len > 0 {
            let digits = &normalized[..digits_len];
            let suffix = normalized[digits_len..].trim_start_matches(|ch: char| {
                matches!(ch, '&' | '?' | '#' | ',' | ';' | '/' | ' ' | '\t')
            });

            if COMMON_QUERY_KEYS.iter().any(|key| {
                suffix
                    .get(..key.len())
                    .is_some_and(|tail| tail.eq_ignore_ascii_case(key))
            }) {
                return Some(digits.to_string());
            }
        }

        let decoded = percent_decode_str(&normalized)
            .decode_utf8_lossy()
            .into_owned();
        if decoded == normalized {
            break;
        }
        normalized = decoded;
    }

    None
}

fn websocket_early_data_query_value(url: &Url) -> String {
    for (key, value) in url.query_pairs() {
        if !["ed", "maxEarlyData", "max_early_data"]
            .iter()
            .any(|name| key.eq_ignore_ascii_case(name))
        {
            continue;
        }

        if let Some(repaired) = repair_websocket_early_data(&value) {
            return repaired;
        }
    }

    String::new()
}

fn decode_component(value: &str) -> String {
    percent_encoding::percent_decode_str(value)
        .decode_utf8_lossy()
        .into_owned()
}

fn json_text(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Bool(value)) => Some(value.to_string()),
        Some(Value::Number(value)) => Some(value.to_string()),
        _ => None,
    }
}

fn vmess_tls_security(value: Option<&Value>) -> String {
    match value {
        Some(Value::Bool(true)) => "tls".to_string(),
        Some(Value::Bool(false)) | None => String::new(),
        Some(Value::Number(value)) => match value.as_i64() {
            Some(1) => "tls".to_string(),
            Some(0) => String::new(),
            _ => value.to_string(),
        },
        Some(Value::String(value)) => match value.trim().to_ascii_lowercase().as_str() {
            "tls" | "t" | "tl" | "1" | "true" | "yes" | "on" => "tls".to_string(),
            "" | "0" | "false" | "no" | "off" | "none" => String::new(),
            _ => value.clone(),
        },
        Some(value) => json_text(Some(value)).unwrap_or_default(),
    }
}

fn normalize_vless_flow(value: &str) -> Option<String> {
    let flow = value.trim().to_ascii_lowercase();
    if flow.is_empty() || flow == "none" {
        return Some(String::new());
    }
    if flow == "xtls-rprx-vision" {
        return Some(flow);
    }

    let mut candidate = flow.as_str();
    while let Some(prefix) = candidate.strip_suffix("-udp443") {
        candidate = prefix;
    }
    if candidate == "xtls-rprx-vision" {
        Some("xtls-rprx-vision-udp443".to_string())
    } else {
        None
    }
}

fn normalize_vmess_transport(value: &str) -> String {
    let normalized = normalize_transport(value);
    if matches!(
        normalized.as_str(),
        "raw" | "ws" | "http" | "grpc" | "httpupgrade" | "xhttp" | "kcp" | "quic"
    ) {
        normalized
    } else {
        "raw".to_string()
    }
}

fn normalize_security_label(value: &str) -> String {
    let normalized = value.trim().to_ascii_lowercase();
    normalized
        .split("\\u0026")
        .next()
        .unwrap_or(normalized.as_str())
        .split(['#', '@', '?', '=', '&', '¬', 'Â'])
        .next()
        .unwrap_or(value)
        .trim()
        .trim_end_matches(['.', '…'])
        .trim()
        .to_string()
}

fn repair_escaped_query_suffixes(config: &str) -> Option<String> {
    let mut url = Url::parse(clean(config)).ok()?;
    let pairs = url
        .query_pairs()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect::<Vec<_>>();
    let allowed_keys = [
        "alpn",
        "allowinsecure",
        "allow_insecure",
        "auth",
        "auth_str",
        "cwndmultiplier",
        "downlinkcapacity",
        "downmbps",
        "down_mbps",
        "earlydataheadername",
        "early_data_header_name",
        "ech",
        "ed",
        "encryption",
        "fp",
        "fingerprint",
        "flow",
        "header_type",
        "headertype",
        "host",
        "insecure",
        "keepalive",
        "maxearlydata",
        "max_early_data",
        "mode",
        "mtu",
        "network",
        "obfs",
        "obfsparam",
        "packetencoding",
        "path",
        "pbk",
        "pcs",
        "peer",
        "protocol",
        "public-key",
        "public_key",
        "publickey",
        "readbuffersize",
        "security",
        "seed",
        "servername",
        "service_name",
        "servicename",
        "short-id",
        "short_id",
        "shortid",
        "sid",
        "sni",
        "spiderx",
        "spx",
        "tti",
        "type",
        "uplinkcapacity",
        "upmbps",
        "up_mbps",
        "vcn",
        "writebuffersize",
    ];
    let mut repaired_pairs = Vec::with_capacity(pairs.len());
    let mut changed = false;

    for (key, value) in pairs {
        let key_lower = key.to_ascii_lowercase();
        let normalized_value = value.replace("\\u0026", "&");
        let Some((prefix, suffix)) = normalized_value.split_once('&') else {
            repaired_pairs.push((key, value));
            continue;
        };
        let recognized_prefix = if prefix.trim().is_empty() {
            false
        } else {
            match key_lower.as_str() {
                "type" | "network" => matches!(
                    normalize_transport(prefix).as_str(),
                    "raw" | "ws" | "http" | "grpc" | "httpupgrade" | "xhttp" | "kcp" | "quic"
                ),
                "security" => matches!(
                    normalize_security_label(prefix).as_str(),
                    "none" | "tls" | "t" | "tl" | "reality"
                ),
                _ => false,
            }
        };
        if !recognized_prefix {
            repaired_pairs.push((key, value));
            continue;
        }

        let mut suffix_pairs = Vec::new();
        let mut valid_suffix = true;
        for segment in std::iter::once(suffix).chain(normalized_value.split('&').skip(2)) {
            let Some((suffix_key, suffix_value)) = segment.split_once('=') else {
                valid_suffix = false;
                break;
            };
            let suffix_key_lower = suffix_key.to_ascii_lowercase();
            if !allowed_keys.contains(&suffix_key_lower.as_str()) {
                valid_suffix = false;
                break;
            }
            suffix_pairs.push((suffix_key.to_string(), suffix_value.to_string()));
        }
        if !valid_suffix || suffix_pairs.is_empty() {
            repaired_pairs.push((key, value));
            continue;
        }

        repaired_pairs.push((key, prefix.to_string()));
        repaired_pairs.extend(suffix_pairs);
        changed = true;
    }

    if !changed {
        return None;
    }

    url.query_pairs_mut().clear().extend_pairs(
        repaired_pairs
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str())),
    );
    Some(url.to_string())
}

fn csv(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

fn normalize_transport(value: &str) -> String {
    let normalized = value.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return "raw".to_string();
    }

    normalized
        .split([',', ';', '|'])
        .map(str::trim)
        .find_map(|candidate| {
            let candidate = candidate
                .split("\\u0026")
                .next()
                .unwrap_or(candidate)
                .split(['#', '@', '?', '&', '¬', 'Â'])
                .next()
                .unwrap_or(candidate)
                .trim()
                .trim_end_matches(['.', '…']);
            let candidate = if let Some((prefix, suffix)) = candidate.rsplit_once(':') {
                if prefix == "tcp" && suffix.parse::<u16>().is_ok_and(|port| port > 0) {
                    "tcp"
                } else {
                    candidate
                }
            } else {
                candidate
            };
            match candidate {
                "raw" | "tcp" => Some("raw".to_string()),
                "ws" | "websocket" => Some("ws".to_string()),
                "http" | "h2" => Some("http".to_string()),
                "grpc" => Some("grpc".to_string()),
                "httpupgrade" | "http-upgrade" => Some("httpupgrade".to_string()),
                "kcp" | "mkcp" => Some("kcp".to_string()),
                "quic" => Some("quic".to_string()),
                "xhttp" | "splithttp" => Some("xhttp".to_string()),
                _ => None,
            }
        })
        .unwrap_or(normalized)
}

fn public_tcp_host_cache_key(host: &str, port: u16) -> (String, u16) {
    (host.trim().trim_end_matches('.').to_ascii_lowercase(), port)
}

fn cached_public_tcp_host_in(
    cache: &mut PublicTcpHostCache,
    host: &str,
    port: u16,
    now: Instant,
) -> Option<IpAddr> {
    let key = public_tcp_host_cache_key(host, port);
    match cache.get(&key).copied() {
        Some((expires_at, address)) if expires_at > now && is_public_ip(&address) => Some(address),
        Some(_) => {
            cache.remove(&key);
            None
        }
        None => None,
    }
}

fn remember_public_tcp_host_in(
    cache: &mut PublicTcpHostCache,
    host: &str,
    port: u16,
    address: IpAddr,
    now: Instant,
) {
    if !is_public_ip(&address) {
        return;
    }

    cache.retain(|_, (expires_at, _)| *expires_at > now);
    let key = public_tcp_host_cache_key(host, port);
    if cache.len() >= MAX_PUBLIC_TCP_HOST_CACHE_ENTRIES && !cache.contains_key(&key) {
        return;
    }

    cache.insert(key, (now + PUBLIC_TCP_HOST_CACHE_TTL, address));
}

fn cached_public_tcp_host(host: &str, port: u16) -> Option<IpAddr> {
    let now = Instant::now();
    let cache = PUBLIC_TCP_HOST_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cached_public_tcp_host_in(&mut cache, host, port, now)
}

fn remember_public_tcp_host(host: &str, port: u16, address: IpAddr) {
    let now = Instant::now();
    let cache = PUBLIC_TCP_HOST_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    remember_public_tcp_host_in(&mut cache, host, port, address, now);
}

pub fn is_public_ip(ip: &std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
                || v4.is_documentation()
                || v4.octets()[0] == 0
                || (v4.octets()[0] == 100 && (v4.octets()[1] & 0xc0) == 64)
                || (v4.octets()[0] == 192 && v4.octets()[1] == 0 && v4.octets()[2] == 0)
                || (v4.octets()[0] == 192 && v4.octets()[1] == 88 && v4.octets()[2] == 99)
                || (v4.octets()[0] == 198 && (v4.octets()[1] & 0xfe) == 18)
                || v4.octets()[0] >= 240)
        }
        std::net::IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_public_ip(&std::net::IpAddr::V4(mapped));
            }

            let segments = v6.segments();

            if (segments[0] & 0xe000) != 0x2000 {
                return false;
            }

            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (segments[0] == 0x2001 && segments[1] == 0x0000)
                || (segments[0] == 0x2001 && segments[1] == 0x0002)
                || (segments[0] == 0x2001 && segments[1] == 0x0010)
                || (segments[0] == 0x2001 && (segments[1] & 0xfff0) == 0x0020)
                || (segments[0] == 0x2001 && segments[1] == 0x0db8)
                || (segments[0] == 0x3fff && (segments[1] & 0xf000) == 0)
                || segments[0] == 0x2002
                || (segments[0] & 0xfe00) == 0xfc00
                || (segments[0] & 0xffc0) == 0xfe80)
        }
    }
}

pub async fn resolve_public_tcp_host(host: &str, port: u16) -> Option<std::net::IpAddr> {
    if let Some(address) = cached_public_tcp_host(host, port) {
        return Some(address);
    }

    let addresses = timeout(PUBLIC_DNS_TIMEOUT, tokio::net::lookup_host((host, port)))
        .await
        .ok()?
        .ok()?
        .collect::<Vec<_>>();

    let mut seen = HashSet::new();
    let public = addresses
        .into_iter()
        .filter_map(|address| {
            let ip = address.ip();
            is_public_ip(&ip).then_some(ip)
        })
        .filter(|ip| seen.insert(*ip))
        .collect::<Vec<_>>();

    if public.is_empty() {
        return None;
    }

    if public.len() == 1 {
        let address = public.into_iter().next()?;
        remember_public_tcp_host(host, port, address);
        return Some(address);
    }

    let fallback = public[0];
    let probe_ips = public.clone();
    let probes = stream::iter(probe_ips)
        .map(|ip| async move {
            timeout(Duration::from_millis(750), TcpStream::connect((ip, port)))
                .await
                .ok()
                .and_then(Result::ok)
                .map(|_| ip)
        })
        .buffer_unordered(8)
        .filter_map(|result| async move { result });

    futures::pin_mut!(probes);

    if let Ok(Some(ip)) = timeout(PUBLIC_DNS_TIMEOUT, probes.next()).await {
        remember_public_tcp_host(host, port, ip);
        return Some(ip);
    }

    Some(fallback)
}

pub async fn resolve_public_host(host: &str, port: u16) -> Option<std::net::IpAddr> {
    let addresses = timeout(PUBLIC_DNS_TIMEOUT, tokio::net::lookup_host((host, port)))
        .await
        .ok()?
        .ok()?;

    let mut seen = HashSet::new();
    for address in addresses {
        if is_public_ip(&address.ip()) && seen.insert(address.ip()) {
            return Some(address.ip());
        }
    }

    None
}

fn pin_xray_endpoint(value: &mut Value, ip: &std::net::IpAddr, port: u16) -> bool {
    if value
        .get("settings")
        .and_then(|settings| settings.get("vnext"))
        .and_then(|vnext| vnext.get(0))
        .and_then(|entry| entry.get("address"))
        .and_then(Value::as_str)
        .is_some()
    {
        value["settings"]["vnext"][0]["address"] = Value::String(ip.to_string());
        return true;
    }

    if value
        .get("settings")
        .and_then(|settings| settings.get("servers"))
        .and_then(|servers| servers.get(0))
        .and_then(|entry| entry.get("address"))
        .and_then(Value::as_str)
        .is_some()
    {
        value["settings"]["servers"][0]["address"] = Value::String(ip.to_string());
        return true;
    }

    if value
        .get("settings")
        .and_then(|settings| settings.get("address"))
        .and_then(Value::as_str)
        .is_some()
    {
        value["settings"]["address"] = Value::String(ip.to_string());
        return true;
    }

    if value
        .get("settings")
        .and_then(|settings| settings.get("peers"))
        .and_then(|peers| peers.get(0))
        .and_then(|peer| peer.get("endpoint"))
        .and_then(Value::as_str)
        .is_some()
    {
        let endpoint = match ip {
            std::net::IpAddr::V6(_) => format!("[{ip}]:{port}"),
            std::net::IpAddr::V4(_) => format!("{ip}:{port}"),
        };
        value["settings"]["peers"][0]["endpoint"] = Value::String(endpoint);
        return true;
    }

    false
}

type XrayEndpointCache = HashMap<(String, u16, bool), IpAddr>;

fn xray_endpoint_cache_key(host: &str, port: u16, tcp_preferred: bool) -> (String, u16, bool) {
    (host.to_ascii_lowercase(), port, tcp_preferred)
}

async fn pin_xray_entries(
    entries: &[(String, Value)],
    cache: &mut XrayEndpointCache,
) -> Vec<(String, Value)> {
    let missing = entries
        .iter()
        .filter_map(|(config, _)| {
            let (host, port) = endpoint(config)?;
            if host.parse::<IpAddr>().is_ok() {
                return None;
            }

            let key = xray_endpoint_cache_key(&host, port, !uses_udp_transport(config));
            (!cache.contains_key(&key)).then_some(key)
        })
        .collect::<HashSet<_>>();

    let resolved = stream::iter(missing)
        .map(|(host, port, tcp_preferred)| async move {
            let ip = if tcp_preferred {
                resolve_public_tcp_host(&host, port).await
            } else {
                resolve_public_host(&host, port).await
            };
            ip.map(|ip| ((host, port, tcp_preferred), ip))
        })
        .buffer_unordered(64)
        .collect::<Vec<_>>()
        .await;

    cache.extend(resolved.into_iter().flatten());

    entries
        .iter()
        .filter_map(|(config, value)| {
            let (host, port) = endpoint(config)?;

            let ip = match host.parse::<IpAddr>() {
                Ok(ip) if is_public_ip(&ip) => Some(ip),
                Ok(_) => None,
                Err(_) => cache
                    .get(&xray_endpoint_cache_key(
                        &host,
                        port,
                        !uses_udp_transport(config),
                    ))
                    .copied(),
            }?;

            let mut value = value.clone();
            pin_xray_endpoint(&mut value, &ip, port).then_some((config.clone(), value))
        })
        .collect()
}

fn endpoint_from_url(url: &Url, default_port: Option<u16>) -> Result<(String, u16), String> {
    let host = match url.host().ok_or_else(|| "missing host".to_string())? {
        Host::Domain(domain) => domain.to_string(),
        Host::Ipv4(address) => address.to_string(),
        Host::Ipv6(address) => address.to_string(),
    };
    let port = url
        .port()
        .or(default_port)
        .ok_or_else(|| "missing port".to_string())?;
    if port == 0 {
        return Err("invalid port".to_string());
    }
    Ok((host, port))
}

fn ss_legacy_decode(payload: &str) -> Option<String> {
    let encoded = payload.split('?').next()?.trim_end_matches('/');

    String::from_utf8(b64decode(&decode_component(encoded))?).ok()
}

fn decode_ss_credentials(credentials: &str) -> Option<(String, String)> {
    let decoded_component = decode_component(credentials);

    if let Some((method, password)) = decoded_component.split_once(':') {
        return (!method.trim().is_empty() && !password.is_empty())
            .then(|| (method.to_string(), password.to_string()));
    }

    let decoded = b64decode(&decoded_component).and_then(|bytes| String::from_utf8(bytes).ok())?;
    let (method, password) = decoded.split_once(':')?;
    (!method.trim().is_empty() && !password.is_empty())
        .then(|| (method.to_string(), password.to_string()))
}

fn ss_has_nonempty_password(config: &str) -> bool {
    let config = clean(config);
    let Ok(url) = Url::parse(config) else {
        return false;
    };

    if let Some(password) = url.password() {
        return !decode_component(password).is_empty();
    }

    let payload = config
        .split_once("://")
        .map(|(_, payload)| payload)
        .unwrap_or_default();

    if let Some((credentials, _remote)) = payload.rsplit_once('@') {
        return decode_ss_credentials(credentials).is_some();
    }

    let Some(decoded) = ss_legacy_decode(payload) else {
        return false;
    };
    let Some((credentials, _remote)) = decoded.rsplit_once('@') else {
        return false;
    };

    decode_ss_credentials(credentials).is_some()
}

pub fn endpoint(config: &str) -> Option<(String, u16)> {
    let config = clean(config);
    let scheme = scheme_of(config);

    if matches!(scheme.as_str(), "hysteria2" | "hy2") {
        return hysteria2_probe_endpoint(config);
    }

    if scheme == "vmess" {
        let payload = config.split_once("://")?.1;
        let decoded = b64decode(payload)?;
        let value: Value = serde_json::from_slice(&decoded).ok()?;
        let host = value.get("add")?.as_str()?.trim().to_string();
        let port = match value.get("port")? {
            Value::String(value) => value.trim().parse().ok()?,
            Value::Number(value) => u16::try_from(value.as_u64()?).ok()?,
            _ => return None,
        };
        if host.is_empty() || port == 0 {
            return None;
        }
        return Some((host, port));
    }

    if scheme == "ss" {
        let payload = config.split_once("://")?.1;

        if !payload.contains('@') {
            let decoded = ss_legacy_decode(payload)?;
            let remote = decoded.rsplit_once('@')?.1;
            let remote_url = Url::parse(&format!("ss://{remote}")).ok()?;

            return endpoint_from_url(&remote_url, None).ok();
        }
    }

    let url = Url::parse(config).ok()?;

    let default = match url.scheme().to_ascii_lowercase().as_str() {
        "http" => Some(80),
        "https" => Some(443),
        "socks" | "socks4" | "socks4a" | "socks5" | "socks5h" => Some(1080),
        _ => None,
    };
    endpoint_from_url(&url, default).ok()
}

pub fn config_label(config: &str) -> String {
    let scheme = scheme_of(config);

    match endpoint(config) {
        Some((host, port)) if host.contains(':') => format!("{scheme}://[{host}]:{port}"),
        Some((host, port)) => format!("{scheme}://{host}:{port}"),
        None => format!("{scheme}://<invalid>"),
    }
}

fn hysteria2_parts(config: &str) -> Option<(String, String, String)> {
    let rest = config.split_once("://")?.1;
    let authority = rest.split(['?', '#', '/']).next()?;
    let (auth_raw, host_port) = authority.rsplit_once('@').unwrap_or(("", authority));

    let (host, port_spec) = if let Some(stripped) = host_port.strip_prefix('[') {
        let (host, remainder) = stripped.split_once(']')?;
        if host.is_empty() || host.chars().any(char::is_whitespace) {
            return None;
        }
        (
            host.to_string(),
            remainder.strip_prefix(':').unwrap_or("").to_string(),
        )
    } else if let Some((host, port_spec)) = host_port.rsplit_once(':') {
        if host.is_empty() || host.contains(':') || host.chars().any(char::is_whitespace) {
            return None;
        }
        (host.to_string(), port_spec.to_string())
    } else {
        if host_port.is_empty() || host_port.chars().any(char::is_whitespace) {
            return None;
        }
        (host_port.to_string(), String::new())
    };

    Some((host, port_spec, auth_raw.to_string()))
}

fn hysteria2_probe_endpoint(config: &str) -> Option<(String, u16)> {
    let (host, port_spec, _) = hysteria2_parts(config)?;
    let port = if port_spec.is_empty() {
        443
    } else {
        port_spec
            .split(',')
            .next()
            .unwrap_or("")
            .split('-')
            .next()
            .unwrap_or("")
            .parse::<u16>()
            .ok()
            .filter(|port| *port != 0)?
    };

    Some((host, port))
}

fn normalize_xhttp_extra(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (key, normalize_xhttp_extra(value)))
                .collect(),
        ),
        Value::Array(values) => {
            Value::Array(values.into_iter().map(normalize_xhttp_extra).collect())
        }
        Value::Number(number) => {
            if number.as_i64().is_some() {
                return Value::Number(number);
            }
            if let Some(value) = number.as_f64() {
                if value.is_finite()
                    && value.fract() == 0.0
                    && value >= i64::MIN as f64
                    && value <= i64::MAX as f64
                {
                    return json!(value as i64);
                }
            }
            Value::Number(number)
        }
        other => other,
    }
}

fn xhttp_extra_value(url: &Url) -> Result<Option<Value>, String> {
    let Some(query) = url.query() else {
        return Ok(None);
    };

    for pair in query.split('&') {
        let Some((raw_key, raw_value)) = pair.split_once('=') else {
            continue;
        };

        let key = percent_decode_str(raw_key).decode_utf8_lossy();
        if !key.eq_ignore_ascii_case("extra") {
            continue;
        }

        if raw_value.is_empty() {
            return Ok(None);
        }

        let mut decoded = percent_decode_str(raw_value)
            .decode_utf8_lossy()
            .into_owned();

        for _ in 0..5 {
            if let Ok(value) = serde_json::from_str::<Value>(&decoded) {
                match value {
                    Value::Object(_) => return Ok(Some(normalize_xhttp_extra(value))),
                    Value::String(inner) if inner != decoded => {
                        decoded = inner;
                        continue;
                    }
                    _ => return Ok(None),
                }
            }

            if decoded.contains('+') {
                let plus_as_space = decoded.replace('+', " ");
                if plus_as_space != decoded {
                    if let Ok(value) = serde_json::from_str::<Value>(&plus_as_space) {
                        if value.is_object() {
                            return Ok(Some(normalize_xhttp_extra(value)));
                        }
                    }
                }
            }

            if !decoded.contains('%') {
                break;
            }

            let next = percent_decode_str(&decoded)
                .decode_utf8_lossy()
                .into_owned();
            if next == decoded {
                break;
            }
            decoded = next;
        }

        return Ok(None);
    }

    Ok(None)
}

fn kcp_settings(url: &Url) -> Result<Value, String> {
    let mut settings = json!({});
    let mtu_value = first_query(url, &["mtu"], Some(""));
    let mtu = mtu_value.trim();
    if !mtu.is_empty() {
        let value = mtu
            .parse::<u16>()
            .ok()
            .filter(|value| (576..=1460).contains(value))
            .ok_or_else(|| "invalid mKCP mtu; expected 576..1460".to_string())?;
        settings["mtu"] = json!(value);
    }

    let tti_value = first_query(url, &["tti"], Some(""));
    let tti = tti_value.trim();
    if !tti.is_empty() {
        let value = tti
            .parse::<u16>()
            .ok()
            .filter(|value| (10..=100).contains(value))
            .ok_or_else(|| "invalid mKCP tti; expected 10..100".to_string())?;
        settings["tti"] = json!(value);
    }

    for (names, field) in [
        (&["uplinkCapacity", "uplink_capacity"][..], "uplinkCapacity"),
        (
            &["downlinkCapacity", "downlink_capacity"][..],
            "downlinkCapacity",
        ),
    ] {
        let raw = first_query(url, names, Some(""));
        if !raw.is_empty() {
            let value = raw
                .trim()
                .parse::<u32>()
                .map_err(|_| format!("invalid mKCP {field}"))?;
            settings[field] = json!(value);
        }
    }

    for key in [
        "congestion",
        "readBufferSize",
        "read_buffer_size",
        "writeBufferSize",
        "write_buffer_size",
    ] {
        if url
            .query_pairs()
            .any(|(name, _)| name.eq_ignore_ascii_case(key))
        {
            return Err(format!(
                "unsupported legacy mKCP parameter {key}; current Xray mKCP does not expose this field"
            ));
        }
    }

    let cwnd_value = first_query(url, &["cwndMultiplier", "cwnd_multiplier"], Some(""));
    let cwnd = cwnd_value.trim();
    if !cwnd.is_empty() {
        let value = cwnd
            .parse::<u32>()
            .ok()
            .filter(|value| *value >= 1)
            .ok_or_else(|| "invalid mKCP cwndMultiplier; expected >= 1".to_string())?;
        settings["cwndMultiplier"] = json!(value);
    }

    let max_window_value = first_query(url, &["maxSendingWindow", "max_sending_window"], Some(""));
    let max_window = max_window_value.trim();
    if !max_window.is_empty() {
        let minimum_mtu = settings["mtu"].as_u64().unwrap_or(1350);
        let value = max_window
            .parse::<u64>()
            .ok()
            .filter(|value| *value >= minimum_mtu)
            .ok_or_else(|| "invalid mKCP maxSendingWindow; must be >= mtu".to_string())?;
        settings["maxSendingWindow"] = json!(value);
    }

    Ok(settings)
}

fn stream_settings(url: &Url, host: &str) -> Result<Value, String> {
    let network = normalize_transport(&first_query(url, &["type", "network"], Some("tcp")));

    match network.as_str() {
        "raw" | "ws" | "http" | "grpc" | "httpupgrade" | "xhttp" | "kcp" | "quic" => {}
        _ => return Err(format!("unsupported transport {network}")),
    }

    let security = url
        .query_pairs()
        .find_map(|(key, value)| {
            if !key.eq_ignore_ascii_case("security") {
                return None;
            }
            let normalized = normalize_security_label(&value);
            (!normalized.is_empty()).then_some(normalized)
        })
        .unwrap_or_else(|| "none".to_string());

    let security = match security.as_str() {
        "none" => "none".to_string(),
        "tls" | "t" | "tl" => "tls".to_string(),
        "reality" => "reality".to_string(),
        _ => return Err(format!("unsupported security {security}")),
    };

    if security == "reality" && !matches!(network.as_str(), "raw" | "xhttp" | "grpc") {
        return Err(format!(
            "Reality security is incompatible with {network} transport"
        ));
    }

    let sni = first_query(
        url,
        &["sni", "servername", "server_name", "peer"],
        Some(host),
    );
    let alpn = csv(&first_query(url, &["alpn"], Some("")));
    let mut out = json!({
        "network": network,
        "security": security,
    });

    if security == "tls" {
        let mut tls = json!({ "serverName": sni });
        if !alpn.is_empty() {
            tls["alpn"] = json!(alpn);
        }
        let fp = first_query(url, &["fp", "fingerprint"], Some(""));
        if !fp.is_empty() {
            tls["fingerprint"] = json!(fp);
        }
        let ech = first_query(url, &["ech"], Some("")).replace(' ', "+");
        if !ech.is_empty() {
            tls["echConfigList"] = json!(ech);
        }
        let pcs = first_query(url, &["pcs"], Some(""));
        if !pcs.is_empty() {
            tls["pinnedPeerCertSha256"] = json!(pcs);
        }
        let vcn = first_query(url, &["vcn"], Some(""));
        if !vcn.is_empty() {
            tls["verifyPeerCertByName"] = json!(vcn);
        }
        out["tlsSettings"] = tls;
    } else if security == "reality" {
        let pbk = first_query(
            url,
            &["pbk", "publicKey", "public_key", "public-key"],
            Some(""),
        );
        if pbk.is_empty() {
            return Err("reality public key missing".to_string());
        }
        let mut reality = json!({
            "show": false,
            "serverName": sni,
            "publicKey": pbk,
        });
        let fp = first_query(url, &["fp", "fingerprint"], Some(""));
        let sid = first_query(url, &["sid", "shortId", "short_id", "short-id"], Some(""));
        let spx = first_query(url, &["spx", "spiderX"], Some(""));
        if !fp.is_empty() {
            reality["fingerprint"] = json!(fp);
        }
        if !sid.is_empty() {
            reality["shortId"] = json!(sid);
        }
        if !spx.is_empty() {
            reality["spiderX"] = json!(spx);
        }
        let ech = first_query(url, &["ech"], Some("")).replace(' ', "+");
        if !ech.is_empty() {
            reality["echConfigList"] = json!(ech);
        }
        let pcs = first_query(url, &["pcs"], Some(""));
        if !pcs.is_empty() {
            reality["pinnedPeerCertSha256"] = json!(pcs);
        }
        let vcn = first_query(url, &["vcn"], Some(""));
        if !vcn.is_empty() {
            reality["verifyPeerCertByName"] = json!(vcn);
        }
        out["realitySettings"] = reality;
    }

    let mut path = first_query(url, &["path"], Some(""));
    let host_header = first_query(url, &["host"], Some(""));
    let mut ws_early_data = String::new();
    let mut ws_early_data_header = String::new();

    if network == "ws" {
        ws_early_data = websocket_early_data_query_value(url);
        ws_early_data_header = first_query(
            url,
            &["eh", "earlyDataHeaderName", "early_data_header_name"],
            Some(""),
        );

        let lower_path = path.to_ascii_lowercase();
        let suffix_marker = ["?ed=", "?maxearlydata=", "?max_early_data="]
            .iter()
            .filter_map(|marker| lower_path.find(marker).map(|index| (index, *marker)))
            .min_by_key(|(index, _)| *index);

        if let Some((index, marker)) = suffix_marker {
            let base_path = &path[..index];
            let encoded_early_data = &path[index + marker.len()..];

            if ws_early_data.is_empty() {
                ws_early_data = repair_websocket_early_data(
                    encoded_early_data.split(['&', '?']).next().unwrap_or(""),
                )
                .unwrap_or_default();
            }

            if !ws_early_data.is_empty() && ws_early_data_header.is_empty() {
                ws_early_data_header = "Sec-WebSocket-Protocol".to_string();
            }
            path = base_path.to_string();
        }

        if !ws_early_data.is_empty() {
            match ws_early_data.trim().parse::<u64>() {
                Ok(early_data) if early_data <= u32::MAX as u64 => {
                    ws_early_data = early_data.to_string();
                }
                _ => {
                    ws_early_data.clear();
                    ws_early_data_header.clear();
                }
            }
        }
    }

    match network.as_str() {
        "raw" => {
            if first_query(url, &["headerType", "header_type"], Some(""))
                .eq_ignore_ascii_case("http")
            {
                let mut request = json!({});
                if !path.is_empty() {
                    request["path"] = json!([path]);
                }
                if !host_header.is_empty() {
                    request["headers"] = json!({ "Host": csv(&host_header) });
                }
                out["rawSettings"] = json!({
                    "header": {
                        "type": "http",
                        "request": request,
                    }
                });
            }
        }
        "http" => {
            let mut settings = json!({});
            if !path.is_empty() {
                settings["path"] = json!(path);
            }
            if !host_header.is_empty() {
                settings["host"] = json!(csv(&host_header));
            }
            out["httpSettings"] = settings;
        }
        "ws" => {
            let mut settings = json!({});
            if !path.is_empty() {
                settings["path"] = json!(path);
            }
            if !host_header.is_empty() {
                settings["headers"] = json!({ "Host": host_header });
            }
            if !ws_early_data.is_empty() {
                let early_data = ws_early_data
                    .parse::<u32>()
                    .map_err(|_| "invalid WebSocket early-data size".to_string())?;
                settings["maxEarlyData"] = json!(early_data);
            }
            if !ws_early_data.is_empty() && !ws_early_data_header.is_empty() {
                settings["earlyDataHeaderName"] = json!(ws_early_data_header);
            }
            out["wsSettings"] = settings;
        }
        "httpupgrade" => {
            let mut settings = json!({});
            if !path.is_empty() {
                settings["path"] = json!(path);
            }
            if !host_header.is_empty() {
                settings["host"] = json!(host_header);
            }
            out["httpupgradeSettings"] = settings;
        }
        "grpc" => {
            let mut settings = json!({});
            let authority = first_query(url, &["authority", "host"], Some(""));
            let service = first_query(url, &["serviceName", "service_name"], Some(""));
            if !authority.is_empty() {
                settings["authority"] = json!(authority);
            }
            if !service.is_empty() {
                settings["serviceName"] = json!(service);
            }

            let mode = first_query(url, &["mode"], Some("gun")).to_ascii_lowercase();
            match mode.as_str() {
                "gun" => {}
                "multi" => settings["multiMode"] = json!(true),
                "guna" => return Err("unsupported gRPC mode guna".to_string()),
                other => return Err(format!("unsupported gRPC mode {other}")),
            }

            out["grpcSettings"] = settings;
        }
        "xhttp" => {
            let mut settings = json!({
                "mode": first_query(url, &["mode"], Some("auto")),
            });
            if !path.is_empty() {
                settings["path"] = json!(path);
            }
            if !host_header.is_empty() {
                settings["host"] = json!(host_header);
            }
            if let Some(value) = xhttp_extra_value(url)? {
                settings["extra"] = value;
            }
            out["xhttpSettings"] = settings;
        }
        "kcp" => {
            out["kcpSettings"] = kcp_settings(url)?;
        }
        "quic" => {
            let quic_security = first_query(url, &["quicSecurity", "quic_security"], Some("none"))
                .trim()
                .to_ascii_lowercase();
            let header_type = first_query(url, &["headerType", "header_type"], Some(""));
            if !matches!(quic_security.as_str(), "" | "none")
                || (!header_type.is_empty() && !header_type.eq_ignore_ascii_case("none"))
                || !first_query(url, &["key"], Some("")).is_empty()
                || !path.is_empty()
                || !host_header.is_empty()
            {
                return Err("unsupported legacy QUIC transport parameters".to_string());
            }
            out["quicSettings"] = json!({});
        }
        _ => unreachable!(),
    }

    Ok(out)
}

fn parse_vless(config: &str) -> Result<Value, String> {
    let url = Url::parse(clean(config)).map_err(|error| error.to_string())?;
    let (host, port) = endpoint_from_url(&url, None)?;
    let uuid = decode_component(url.username());
    if uuid.is_empty() {
        return Err("VLESS UUID missing".to_string());
    }
    let flow_raw = first_query(&url, &["flow"], Some(""));
    let flow = normalize_vless_flow(&flow_raw)
        .ok_or_else(|| format!("unsupported VLESS flow: {flow_raw}"))?;
    let mut settings = json!({
        "address": host,
        "port": port,
        "id": uuid,
        "encryption": first_query(&url, &["encryption"], Some("none")),
    });
    if !flow.is_empty() {
        settings["flow"] = json!(flow);
    }
    Ok(json!({
        "protocol": "vless",
        "settings": settings,
        "streamSettings": stream_settings(&url, &host)?,
    }))
}

fn parse_vmess(config: &str) -> Result<Value, String> {
    let payload = clean(config)
        .split_once("://")
        .ok_or_else(|| "invalid VMess URL".to_string())?
        .1;
    let decoded = b64decode(payload).ok_or_else(|| "invalid VMess base64".to_string())?;
    let value: Value = serde_json::from_slice(&decoded).map_err(|error| error.to_string())?;

    let host = value
        .get("add")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "VMess endpoint missing".to_string())?;
    let port = match value.get("port") {
        Some(Value::String(value)) => value
            .trim()
            .parse::<u16>()
            .map_err(|_| "invalid VMess port".to_string())?,
        Some(Value::Number(value)) => u16::try_from(
            value
                .as_u64()
                .ok_or_else(|| "invalid VMess port".to_string())?,
        )
        .map_err(|_| "invalid VMess port".to_string())?,
        _ => return Err("VMess port missing".to_string()),
    };
    if port == 0 {
        return Err("invalid VMess port".to_string());
    }

    let uuid = value
        .get("id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "VMess UUID missing".to_string())?;

    let network = normalize_vmess_transport(
        &json_text(value.get("net")).unwrap_or_else(|| "tcp".to_string()),
    );

    let vmess_tls = vmess_tls_security(value.get("tls"));

    let mut q = vec![
        ("type".to_string(), network.clone()),
        ("security".to_string(), vmess_tls),
    ];
    if value
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(|value| value.eq_ignore_ascii_case("http"))
        && network.eq_ignore_ascii_case("raw")
    {
        q.push(("headerType".to_string(), "http".to_string()));
    }

    if network.eq_ignore_ascii_case("grpc") {
        if let Some(service) = json_text(value.get("path")).filter(|value| !value.is_empty()) {
            q.push(("serviceName".to_string(), service));
        }

        if let Some(mode) = json_text(value.get("type"))
            .map(|value| value.to_ascii_lowercase())
            .filter(|value| matches!(value.as_str(), "gun" | "multi"))
        {
            q.push(("mode".to_string(), mode));
        }
    }

    if network.eq_ignore_ascii_case("kcp") {
        for key in [
            "mtu",
            "tti",
            "uplinkCapacity",
            "downlinkCapacity",
            "congestion",
            "readBufferSize",
            "writeBufferSize",
            "cwndMultiplier",
            "maxSendingWindow",
        ] {
            if let Some(value) = json_text(value.get(key)).filter(|value| !value.trim().is_empty())
            {
                q.push((key.to_string(), value));
            }
        }
    }

    for (source, destination) in [
        ("sni", "sni"),
        ("alpn", "alpn"),
        ("fp", "fp"),
        ("ech", "ech"),
        ("pcs", "pcs"),
        ("vcn", "vcn"),
        ("host", "host"),
        ("path", "path"),
        ("allowInsecure", "insecure"),
    ] {
        if let Some(value) = json_text(value.get(source)) {
            if !value.is_empty() {
                q.push((destination.to_string(), value));
            }
        }
    }

    let query = q
        .iter()
        .map(|(key, value)| format!("{}={}", urlencoding(key), urlencoding(value)))
        .collect::<Vec<_>>()
        .join("&");
    let synthetic = Url::parse(&format!("https://example.invalid/?{query}"))
        .map_err(|error| error.to_string())?;

    let mut settings = json!({
        "address": host,
        "port": port,
        "id": uuid,
        "security": json_text(value.get("scy"))
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "auto".to_string()),
    });
    if let Some(experiments) = json_text(value.get("experiments")).filter(|value| !value.is_empty())
    {
        settings["experiments"] = json!(experiments);
    }

    let stream = stream_settings(&synthetic, host)?;

    Ok(json!({
        "protocol": "vmess",
        "settings": settings,
        "streamSettings": stream,
    }))
}

fn urlencoding(value: &str) -> String {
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

fn parse_trojan(config: &str) -> Result<Value, String> {
    let mut url = Url::parse(clean(config)).map_err(|error| error.to_string())?;
    if !url
        .query_pairs()
        .any(|(key, value)| key.eq_ignore_ascii_case("security") && !value.trim().is_empty())
    {
        url.query_pairs_mut().append_pair("security", "tls");
    }
    let (host, port) = endpoint_from_url(&url, None)?;
    let password_source = url
        .password()
        .filter(|value| !value.is_empty())
        .unwrap_or(url.username());
    let password = decode_component(password_source);
    if password.is_empty() {
        return Err("Trojan password missing".to_string());
    }
    Ok(json!({
        "protocol": "trojan",
        "settings": {
            "address": host,
            "port": port,
            "password": password,
        },
        "streamSettings": stream_settings(&url, &host)?,
    }))
}

struct SsPluginValidation {
    category: &'static str,
    supported: bool,
    option_names: Vec<String>,
    unsupported_options: Vec<String>,
    invalid_options: Vec<String>,
    duplicate_options: Vec<String>,
}

fn ss_plugin_category(name: &str) -> &'static str {
    match name.trim().to_ascii_lowercase().as_str() {
        "obfs-local" => "obfs-local",
        "v2ray-plugin" => "v2ray-plugin",
        "" => "empty",
        _ => "other",
    }
}

fn safe_ss_plugin_option_name(key: &str) -> String {
    if !key.is_empty()
        && key.len() <= 40
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        key.to_string()
    } else {
        "other".to_string()
    }
}

fn known_ss_plugin_option(plugin: &str, key: &str) -> bool {
    match plugin {
        "obfs-local" => matches!(
            key,
            "obfs" | "obfs-host" | "obfs-uri" | "fast-open" | "mptcp"
        ),
        "v2ray-plugin" => matches!(
            key,
            "mode" | "host" | "path" | "cert" | "certraw" | "tls" | "mux" | "loglevel"
        ),
        _ => false,
    }
}

fn supported_ss_plugin_option(plugin: &str, key: &str, value: Option<&str>) -> bool {
    match plugin {
        "obfs-local" => match key {
            "obfs" => value.is_some_and(|value| {
                matches!(value.trim().to_ascii_lowercase().as_str(), "http" | "tls")
            }),
            "obfs-host" | "obfs-uri" => value.is_some(),
            "fast-open" | "mptcp" => value.is_none(),
            _ => false,
        },
        "v2ray-plugin" => match key {
            "mode" => value.is_some_and(|value| {
                matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "websocket" | "quic"
                )
            }),
            "host" | "path" => value.is_some(),
            "cert" | "certraw" => value.is_some_and(|value| !value.trim().is_empty()),
            "tls" => value.is_none_or(|value| {
                matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on" | "0" | "false" | "no" | "off"
                )
            }),
            "mux" => value.is_none_or(|value| {
                matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on" | "0" | "false" | "no" | "off"
                ) || value.trim().parse::<i64>().is_ok()
            }),
            "loglevel" => value.is_some_and(|value| {
                matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "debug" | "info" | "warning" | "error" | "none"
                )
            }),
            _ => false,
        },
        _ => false,
    }
}

fn validate_ss_plugin(value: &str) -> SsPluginValidation {
    let mut parts = value.split(';');
    let name = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    let category = ss_plugin_category(&name);
    let recognized = matches!(name.as_str(), "obfs-local" | "v2ray-plugin");
    let mut seen = HashSet::new();
    let mut option_names = Vec::new();
    let mut unsupported_options = Vec::new();
    let mut invalid_options = Vec::new();
    let mut duplicate_options = Vec::new();

    if recognized {
        for option in parts {
            let option = option.trim();
            if option.is_empty() {
                continue;
            }

            let (key, value) = option
                .split_once('=')
                .map(|(key, value)| (key.trim().to_ascii_lowercase(), Some(value.trim())))
                .unwrap_or_else(|| (option.to_ascii_lowercase(), None));
            let diagnostic_name = safe_ss_plugin_option_name(&key);
            if !option_names.contains(&diagnostic_name) {
                option_names.push(diagnostic_name.clone());
            }
            if key.is_empty() {
                unsupported_options.push("other".to_string());
                continue;
            }
            if !seen.insert(key.clone()) {
                if !duplicate_options.contains(&diagnostic_name) {
                    duplicate_options.push(diagnostic_name);
                }
                continue;
            }

            if supported_ss_plugin_option(&name, &key, value) {
                continue;
            }
            if known_ss_plugin_option(&name, &key) {
                invalid_options.push(diagnostic_name);
            } else {
                unsupported_options.push(diagnostic_name);
            }
        }
    }

    let supported = recognized
        && unsupported_options.is_empty()
        && invalid_options.is_empty()
        && duplicate_options.is_empty();
    SsPluginValidation {
        category,
        supported,
        option_names,
        unsupported_options,
        invalid_options,
        duplicate_options,
    }
}

pub fn compatibility_shadowsocks_plugin_diagnostics(value: &str) -> Value {
    let validation = validate_ss_plugin(value);
    json!({
        "category": validation.category,
        "supported": validation.supported,
        "option_names": validation.option_names,
        "unsupported_options": validation.unsupported_options,
        "invalid_options": validation.invalid_options,
        "duplicate_options": validation.duplicate_options,
    })
}

fn supported_ss_plugin(key: &str, value: &str) -> bool {
    !key.eq_ignore_ascii_case("plugin") || validate_ss_plugin(value).supported
}

fn parse_ss(config: &str) -> Result<Value, String> {
    let url = Url::parse(clean(config)).map_err(|error| error.to_string())?;
    if url
        .query_pairs()
        .any(|(key, value)| !supported_ss_plugin(&key, &value))
    {
        return Err("unsupported Shadowsocks plugin".to_string());
    }

    let (host, port, method, password) = if let Some(password) = url.password() {
        let method = decode_component(url.username());
        let (host, port) = endpoint_from_url(&url, None)?;
        if method.is_empty() {
            return Err("Shadowsocks method missing".to_string());
        }
        (host, port, method, decode_component(password))
    } else {
        let payload = clean(config)
            .split_once("://")
            .ok_or_else(|| "invalid Shadowsocks payload".to_string())?
            .1;

        let (method, password, remote) =
            if let Some((credentials, remote)) = payload.rsplit_once('@') {
                let (method, password) = decode_ss_credentials(credentials)
                    .ok_or_else(|| "invalid Shadowsocks credentials".to_string())?;
                (method, password, remote.to_string())
            } else {
                let decoded = ss_legacy_decode(payload)
                    .ok_or_else(|| "invalid Shadowsocks base64".to_string())?;
                let (credentials, remote) = decoded
                    .rsplit_once('@')
                    .ok_or_else(|| "invalid Shadowsocks payload".to_string())?;
                let (method, password) = decode_ss_credentials(credentials)
                    .ok_or_else(|| "invalid Shadowsocks credentials".to_string())?;
                (method, password, remote.to_string())
            };

        let remote_url =
            Url::parse(&format!("ss://{remote}")).map_err(|error| error.to_string())?;
        let (host, port) = endpoint_from_url(&remote_url, None)?;
        (host, port, method, password)
    };

    if method.trim().is_empty() || password.is_empty() {
        return Err("Shadowsocks method or password missing".to_string());
    }

    Ok(json!({
        "protocol": "shadowsocks",
        "settings": {
            "address": host,
            "port": port,
            "method": method,
            "password": password,
        }
    }))
}

fn parse_hy2(config: &str) -> Result<Value, String> {
    let (host, port_spec, auth_raw) =
        hysteria2_parts(config).ok_or_else(|| "invalid Hysteria2 URL".to_string())?;

    let password = percent_decode_str(&auth_raw)
        .decode_utf8()
        .map_err(|error| error.to_string())?
        .into_owned();
    if password.is_empty() {
        return Err("Hysteria2 password missing".to_string());
    }

    let mut first_port = 443u16;
    let mut has_port_hopping = false;
    if !port_spec.is_empty() {
        for (index, entry) in port_spec
            .split(',')
            .map(str::trim)
            .filter(|entry| !entry.is_empty())
            .enumerate()
        {
            if let Some((start, end)) = entry.split_once('-') {
                let start = start
                    .parse::<u16>()
                    .map_err(|_| "invalid Hysteria2 port range".to_string())?;
                let end = end
                    .parse::<u16>()
                    .map_err(|_| "invalid Hysteria2 port range".to_string())?;
                if start == 0 || end == 0 || start > end {
                    return Err("invalid Hysteria2 port range".to_string());
                }
                if index == 0 {
                    first_port = start;
                }
                has_port_hopping = true;
            } else {
                let port = entry
                    .parse::<u16>()
                    .ok()
                    .filter(|port| *port != 0)
                    .ok_or_else(|| "invalid Hysteria2 port".to_string())?;
                if index == 0 {
                    first_port = port;
                }
                if entry.contains(',') {
                    has_port_hopping = true;
                }
            }
        }

        if port_spec.contains(',') {
            has_port_hopping = true;
        }
    }

    let rest = config.split_once("://").map(|(_, rest)| rest).unwrap_or("");
    let query = rest
        .split_once('?')
        .map(|(_, value)| value.split('#').next().unwrap_or(value))
        .unwrap_or("");

    let mut sni = host.clone();
    let mut alpn = Vec::new();
    let mut fingerprint = String::new();
    let mut pin_sha256 = None;
    let mut ech = None;
    let mut obfs = None;
    let mut obfs_password = None;

    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        match key.to_ascii_lowercase().as_str() {
            "sni" | "server_name" | "peer" => {
                if !value.is_empty() {
                    sni = value.into_owned();
                }
            }
            "alpn" => {
                alpn.extend(
                    value
                        .split(',')
                        .map(str::trim)
                        .filter(|value| !value.is_empty())
                        .map(ToOwned::to_owned),
                );
            }
            "fp" | "fingerprint" => fingerprint = value.into_owned(),
            "pinsha256" => {
                let value = value.into_owned();
                if !value.trim().is_empty() {
                    pin_sha256 = Some(value);
                }
            }
            "ech" => ech = Some(value.into_owned().replace(' ', "+")),
            "obfs" => obfs = Some(value.into_owned()),
            "obfs-password" => obfs_password = Some(value.into_owned()),
            _ => {}
        }
    }

    let mut tls = json!({
        "serverName": sni,
    });
    if !alpn.is_empty() {
        tls["alpn"] = json!(alpn);
    }
    if !fingerprint.is_empty() {
        tls["fingerprint"] = json!(fingerprint);
    }
    if let Some(pin_sha256) = pin_sha256.filter(|value| !value.is_empty()) {
        tls["pinnedPeerCertSha256"] = json!(pin_sha256);
    }
    if let Some(ech) = ech.filter(|value| !value.is_empty()) {
        tls["echConfigList"] = json!(ech);
    }

    let mut stream_settings = json!({
        "network": "hysteria",
        "security": "tls",
        "tlsSettings": tls,
        "hysteriaSettings": {
            "version": 2,
            "auth": password,
        }
    });

    let mut finalmask = json!({});
    if let Some(obfs_type) = obfs.filter(|value| !value.is_empty()) {
        let obfs_type = obfs_type.to_ascii_lowercase();
        if !matches!(obfs_type.as_str(), "salamander" | "gecko") {
            return Err(format!("unsupported Hysteria2 obfs type {obfs_type}"));
        }

        let obfs_password = obfs_password
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "Hysteria2 obfs password missing".to_string())?;
        finalmask["udp"] = json!([{
            "type": obfs_type,
            "settings": {
                "password": obfs_password,
            }
        }]);
    } else if obfs_password.is_some() {
        return Err("Hysteria2 obfs-password requires obfs".to_string());
    }

    if has_port_hopping {
        finalmask["quicParams"] = json!({
            "udpHop": {
                "ports": port_spec,
                "interval": 30,
            }
        });
    }

    if !finalmask
        .as_object()
        .is_some_and(|object| object.is_empty())
    {
        stream_settings["finalmask"] = finalmask;
    }

    Ok(json!({
        "protocol": "hysteria",
        "settings": {
            "version": 2,
            "address": host,
            "port": first_port,
        },
        "streamSettings": stream_settings,
    }))
}

fn decode_key(value: &str) -> Option<String> {
    let bytes = b64decode(&value.replace(' ', "+"))?;

    (bytes.len() == 32).then(|| STANDARD.encode(bytes))
}

fn parse_wg(config: &str) -> Result<Value, String> {
    let url = Url::parse(clean(config)).map_err(|error| error.to_string())?;
    let (host, port) = endpoint_from_url(&url, None)?;

    let private = if url.username().is_empty() {
        first_query(
            &url,
            &[
                "privatekey",
                "private-key",
                "private_key",
                "private_key_base64",
            ],
            Some(""),
        )
    } else {
        decode_component(url.username())
    };
    let public = first_query(
        &url,
        &[
            "publickey",
            "public-key",
            "public_key",
            "peer-public-key",
            "peer_public_key",
            "pubkey",
        ],
        Some(""),
    );

    if private.is_empty() || public.is_empty() {
        return Err("WireGuard keys missing".to_string());
    }
    let private =
        decode_key(&private).ok_or_else(|| "invalid WireGuard private key".to_string())?;
    let public = decode_key(&public).ok_or_else(|| "invalid WireGuard public key".to_string())?;

    let address = csv(&first_query(
        &url,
        &["address", "addresses", "local-address"],
        Some("10.0.0.1"),
    ));
    let allowed = csv(&first_query(
        &url,
        &["allowedIPs", "allowed-ips"],
        Some("0.0.0.0/0,::/0"),
    ));

    let peer_endpoint = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };

    let mut peer = json!({
        "endpoint": peer_endpoint,
        "publicKey": public,
        "allowedIPs": allowed,
    });

    let psk = first_query(
        &url,
        &["presharedkey", "preshared-key", "preshared_key", "psk"],
        Some(""),
    );
    if !psk.is_empty() {
        let psk = decode_key(&psk).ok_or_else(|| "invalid WireGuard preshared key".to_string())?;
        peer["preSharedKey"] = json!(psk);
    }

    if let Ok(keepalive) = first_query(&url, &["keepalive", "keep-alive"], Some("")).parse::<u64>()
    {
        peer["keepAlive"] = json!(keepalive);
    }

    Ok(json!({
        "protocol": "wireguard",
        "settings": {
            "secretKey": private,
            "address": address,
            "peers": [peer],
            "noKernelTun": true,
            "remoteDNS": ["1.1.1.1", "1.0.0.1"],
        }
    }))
}

fn parse_basic(config: &str) -> Result<Value, String> {
    let url = Url::parse(clean(config)).map_err(|error| error.to_string())?;
    let scheme = url.scheme().to_ascii_lowercase();

    let default = if matches!(scheme.as_str(), "socks" | "socks5" | "socks5h") {
        1080
    } else {
        80
    };
    let (host, port) = endpoint_from_url(&url, Some(default))?;
    let protocol = if scheme == "http" { "http" } else { "socks" };
    let mut settings = json!({
        "address": host,
        "port": port,
    });
    if !url.username().is_empty() {
        settings["user"] = json!(decode_component(url.username()));
        settings["pass"] = json!(decode_component(url.password().unwrap_or("")));
    }
    Ok(json!({
        "protocol": protocol,
        "settings": settings
    }))
}

pub fn cheap_compatibility_rejection_reason(config: &str) -> Option<&'static str> {
    let repaired = repair_escaped_query_suffixes(config);
    let config = clean(repaired.as_deref().unwrap_or(config));
    let scheme = scheme_of(config);

    match scheme.as_str() {
        "vless" | "trojan" => {
            let Ok(url) = Url::parse(config) else {
                return Some("invalid-url");
            };
            if url.host().is_none() || url.port().is_none() || url.port() == Some(0) {
                return Some("invalid-endpoint");
            }

            if scheme == "vless" && url.username().is_empty() {
                return Some("missing-credential");
            }
            if scheme == "trojan" {
                let password = url
                    .password()
                    .filter(|password| !password.is_empty())
                    .unwrap_or(url.username());
                if password.is_empty() {
                    return Some("missing-credential");
                }
            }

            if scheme == "vless"
                && normalize_vless_flow(&first_query(&url, &["flow"], Some(""))).is_none()
            {
                return Some("unsupported-flow");
            }

            let transport =
                normalize_transport(&first_query(&url, &["type", "network"], Some("tcp")));
            if !matches!(
                transport.as_str(),
                "raw" | "ws" | "http" | "grpc" | "httpupgrade" | "xhttp" | "kcp" | "quic"
            ) {
                return Some("unsupported-transport");
            }

            let security =
                normalize_security_label(&first_query(&url, &["security"], Some("none")));
            if !matches!(security.as_str(), "none" | "tls" | "t" | "tl" | "reality") {
                return Some("unsupported-security");
            }

            if transport == "kcp" {
                let header_type = first_query(&url, &["headerType", "header_type"], Some(""));
                let seed = first_query(&url, &["seed"], Some(""));
                if !header_type.is_empty() && !header_type.eq_ignore_ascii_case("none") {
                    return Some("unsupported-kcp-header");
                }
                if !seed.is_empty() {
                    return Some("unsupported-kcp-seed");
                }
                if security == "reality" {
                    return Some("incompatible-security-transport");
                }
                if kcp_settings(&url).is_err() {
                    return Some("invalid-kcp-parameters");
                }
            }

            if transport == "quic" {
                let quic_security =
                    first_query(&url, &["quicSecurity", "quic_security"], Some("none"))
                        .trim()
                        .to_ascii_lowercase();
                let header_type = first_query(&url, &["headerType", "header_type"], Some(""));
                if !matches!(quic_security.as_str(), "" | "none") {
                    return Some("unsupported-quic-encryption");
                }
                if !header_type.is_empty() && !header_type.eq_ignore_ascii_case("none") {
                    return Some("unsupported-quic-header");
                }
                if !first_query(&url, &["key", "path"], Some("")).is_empty()
                    || !first_query(&url, &["host"], Some("")).is_empty()
                {
                    return Some("unsupported-quic-parameters");
                }
                if security == "reality" {
                    return Some("incompatible-security-transport");
                }
            }

            if security == "reality" && !matches!(transport.as_str(), "raw" | "xhttp" | "grpc") {
                return Some("incompatible-security-transport");
            }

            if security == "reality"
                && matches!(transport.as_str(), "raw" | "xhttp" | "grpc")
                && first_query(
                    &url,
                    &["pbk", "publicKey", "public_key", "public-key"],
                    Some(""),
                )
                .is_empty()
            {
                return Some("missing-reality-key");
            }

            None
        }
        "hysteria" => {
            let Ok(url) = Url::parse(config) else {
                return Some("invalid-url");
            };
            if url.host().is_none() || url.port().is_none() || url.port() == Some(0) {
                return Some("invalid-endpoint");
            }

            let protocol = hysteria_v1_protocol(&url);
            if !matches!(
                protocol.trim().to_ascii_lowercase().as_str(),
                "udp" | "wechat-video" | "faketcp"
            ) {
                return Some("unsupported-hysteria-transport");
            }

            let parse_positive = |name: &str| {
                first_query(&url, &[name], Some(""))
                    .trim()
                    .parse::<u32>()
                    .ok()
                    .is_some_and(|value| value > 0)
            };
            if !parse_positive("upmbps") || !parse_positive("downmbps") {
                return Some("invalid-hysteria-bandwidth");
            }

            let obfs = first_query(&url, &["obfs"], Some(""))
                .trim()
                .to_ascii_lowercase();
            let obfs_param = first_query(&url, &["obfsparam"], Some(""));
            if !obfs.is_empty() && obfs != "xplus" {
                return Some("unsupported-hysteria-obfuscation");
            }
            if obfs == "xplus" && obfs_param.trim().is_empty() {
                return Some("missing-hysteria-obfuscation-credential");
            }
            if obfs.is_empty() && !obfs_param.trim().is_empty() {
                return Some("hysteria-obfuscation-credential-without-mode");
            }

            None
        }
        "hysteria2" | "hy2" => {
            let Some((host, _, auth_raw)) = hysteria2_parts(config) else {
                return Some("invalid-hysteria2-endpoint-or-auth");
            };
            if host.is_empty() {
                return Some("invalid-hysteria2-endpoint-or-auth");
            }
            match percent_decode_str(&auth_raw).decode_utf8() {
                Ok(password) if !password.is_empty() => None,
                _ => Some("invalid-hysteria2-endpoint-or-auth"),
            }
        }
        "ss" => {
            let Ok(url) = Url::parse(config) else {
                return Some("invalid-url");
            };
            if url
                .query_pairs()
                .any(|(key, value)| !supported_ss_plugin(&key, &value))
            {
                return Some("unsupported-shadowsocks-plugin");
            }
            if !ss_has_nonempty_password(config) {
                return Some("missing-shadowsocks-credential");
            }
            None
        }
        "vmess" => {
            let payload = config
                .split_once("://")
                .map(|(_, payload)| payload)
                .unwrap_or_default();
            let Some(decoded) = b64decode(payload) else {
                return Some("invalid-vmess-base64");
            };
            let Ok(value) = serde_json::from_slice::<Value>(&decoded) else {
                return Some("invalid-vmess-json");
            };

            let tls = vmess_tls_security(value.get("tls"));
            if !matches!(tls.as_str(), "" | "tls" | "t" | "tl") {
                return Some("unsupported-vmess-tls");
            }

            let network = normalize_vmess_transport(
                &json_text(value.get("net")).unwrap_or_else(|| "tcp".to_string()),
            );
            if !matches!(
                network.as_str(),
                "raw" | "ws" | "http" | "grpc" | "httpupgrade" | "xhttp" | "kcp" | "quic"
            ) {
                return Some("unsupported-vmess-transport");
            }

            if network == "kcp" {
                let vmess_type = json_text(value.get("type"))
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase();
                if !matches!(vmess_type.as_str(), "" | "none") {
                    return Some("unsupported-vmess-kcp-header");
                }
                if json_text(value.get("path")).is_some_and(|path| !path.trim().is_empty()) {
                    return Some("unsupported-vmess-kcp-seed");
                }
                let synthetic_query = Url::parse(&format!(
                    "https://example.invalid/?{}",
                    [
                        "mtu",
                        "tti",
                        "uplinkCapacity",
                        "downlinkCapacity",
                        "congestion",
                        "readBufferSize",
                        "writeBufferSize",
                        "cwndMultiplier",
                        "maxSendingWindow",
                    ]
                    .iter()
                    .filter_map(|key| json_text(value.get(*key)).map(|raw| format!(
                        "{}={}",
                        key,
                        urlencoding(&raw)
                    )))
                    .collect::<Vec<_>>()
                    .join("&")
                ));
                if synthetic_query
                    .ok()
                    .is_none_or(|url| kcp_settings(&url).is_err())
                {
                    return Some("invalid-vmess-kcp-parameters");
                }
            }

            if network == "quic" {
                let vmess_type = json_text(value.get("type"))
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase();
                if !matches!(vmess_type.as_str(), "" | "none") {
                    return Some("unsupported-vmess-quic-header");
                }
                if ["path", "host", "key"].iter().any(|key| {
                    value
                        .get(*key)
                        .and_then(Value::as_str)
                        .is_some_and(|item| !item.trim().is_empty())
                }) {
                    return Some("unsupported-vmess-quic-parameters");
                }
                if value
                    .get("quicSecurity")
                    .and_then(Value::as_str)
                    .is_some_and(|item| {
                        !matches!(item.trim().to_ascii_lowercase().as_str(), "" | "none")
                    })
                {
                    return Some("unsupported-quic-encryption");
                }
            }

            None
        }
        "tuic" => {
            if is_supported_tuic_config(config) {
                None
            } else {
                Some("invalid-tuic-config")
            }
        }
        "http" | "socks" | "socks4" | "socks4a" | "socks5" | "socks5h" | "wg" => None,
        _ => Some("unsupported-scheme"),
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct CheapCompatibilityRejectionContext {
    pub scheme: &'static str,
    pub transport: &'static str,
    pub security: &'static str,
    pub detail: &'static str,
}

fn compatibility_scheme_bucket(scheme: &str) -> &'static str {
    match scheme {
        "vless" => "vless",
        "vmess" => "vmess",
        "trojan" => "trojan",
        "hysteria" => "hysteria-v1",
        "hysteria2" | "hy2" => "hysteria2",
        "ss" => "shadowsocks",
        "tuic" => "tuic",
        "wg" => "wireguard",
        "socks" | "socks4" | "socks4a" | "socks5" | "socks5h" => "socks",
        "http" => "http",
        _ => "other",
    }
}

fn compatibility_transport_bucket(value: &str) -> &'static str {
    match normalize_transport(value).as_str() {
        "raw" => "raw",
        "ws" => "ws",
        "http" => "http",
        "grpc" => "grpc",
        "httpupgrade" => "httpupgrade",
        "kcp" => "kcp",
        "quic" => "quic",
        "xhttp" => "xhttp",
        "hysteria" => "hysteria",
        _ => "other",
    }
}

fn compatibility_security_bucket(value: &str) -> &'static str {
    match normalize_security_label(value).as_str() {
        "none" => "none",
        "tls" | "t" | "tl" => "tls",
        "reality" => "reality",
        "tls-required" => "tls-required",
        "native" => "native",
        _ => "other",
    }
}

fn compatibility_bandwidth_state(url: &Url, name: &str) -> &'static str {
    let value = first_query(url, &[name], Some(""));
    if value.trim().is_empty() {
        return "missing";
    }
    if value
        .trim()
        .parse::<u32>()
        .ok()
        .is_some_and(|value| value > 0)
    {
        "valid"
    } else {
        "invalid"
    }
}

fn compatibility_hysteria_bandwidth_detail(url: Option<&Url>) -> &'static str {
    let Some(url) = url else {
        return "bandwidth=unavailable";
    };
    match (
        compatibility_bandwidth_state(url, "upmbps"),
        compatibility_bandwidth_state(url, "downmbps"),
    ) {
        ("missing", "missing") => "bandwidth=both-missing",
        ("missing", "valid") => "bandwidth=up-missing",
        ("valid", "missing") => "bandwidth=down-missing",
        ("invalid", "valid") => "bandwidth=up-invalid",
        ("valid", "invalid") => "bandwidth=down-invalid",
        ("missing", "invalid") => "bandwidth=up-missing-down-invalid",
        ("invalid", "missing") => "bandwidth=up-invalid-down-missing",
        ("invalid", "invalid") => "bandwidth=both-invalid",
        _ => "bandwidth=unexpected",
    }
}

fn compatibility_shadowsocks_plugin_bucket(url: Option<&Url>) -> &'static str {
    let Some(url) = url else {
        return "plugin=unavailable";
    };
    for (key, value) in url.query_pairs() {
        if !key.eq_ignore_ascii_case("plugin") {
            continue;
        }
        return match value
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "obfs-local" => "plugin=obfs-local",
            "v2ray-plugin" => "plugin=v2ray-plugin",
            "" => "plugin=empty",
            _ => "plugin=other",
        };
    }
    "plugin=missing"
}

pub fn cheap_compatibility_rejection_context(
    config: &str,
    reason: &str,
) -> CheapCompatibilityRejectionContext {
    let cleaned = clean(config);
    let scheme = scheme_of(cleaned);
    let parsed_url = Url::parse(cleaned).ok();
    let (transport, security) = match scheme.as_str() {
        "vless" | "trojan" => match parsed_url.as_ref() {
            Some(url) => (
                compatibility_transport_bucket(&first_query(
                    url,
                    &["type", "network"],
                    Some("tcp"),
                )),
                compatibility_security_bucket(&first_query(url, &["security"], Some("none"))),
            ),
            None => ("unavailable", "unavailable"),
        },
        "vmess" => {
            let parsed_value = cleaned
                .split_once("://")
                .and_then(|(_, payload)| b64decode(payload))
                .and_then(|decoded| serde_json::from_slice::<Value>(&decoded).ok());
            match parsed_value.as_ref() {
                Some(value) => (
                    compatibility_transport_bucket(&normalize_vmess_transport(
                        &json_text(value.get("net")).unwrap_or_else(|| "tcp".to_string()),
                    )),
                    compatibility_security_bucket(&vmess_tls_security(value.get("tls"))),
                ),
                None => ("unavailable", "unavailable"),
            }
        }
        "hysteria" => {
            let transport = match parsed_url.as_ref() {
                Some(url) => match hysteria_v1_protocol(url)
                    .trim()
                    .to_ascii_lowercase()
                    .as_str()
                {
                    "udp" => "hysteria-udp",
                    "wechat-video" => "hysteria-wechat-video",
                    "faketcp" => "hysteria-faketcp",
                    _ => "hysteria-other",
                },
                None => "unavailable",
            };
            (transport, "tls-required")
        }
        "hysteria2" | "hy2" | "tuic" => ("quic", "tls-required"),
        "wg" | "ss" | "socks" | "socks4" | "socks4a" | "socks5" | "socks5h" | "http" => {
            ("native", "native")
        }
        _ => ("not-applicable", "not-applicable"),
    };

    let detail = match reason {
        "incompatible-security-transport" => "reality-transport=incompatible",
        "missing-reality-key" => "reality-key=missing",
        "unsupported-flow" => "flow=other",
        "unsupported-kcp-header" => "kcp-header=legacy",
        "unsupported-kcp-seed" => "kcp-seed=present",
        "unsupported-vmess-kcp-header" => "kcp-header=legacy",
        "unsupported-vmess-kcp-seed" => "kcp-seed=present",
        "unsupported-vmess-quic-header" => "quic-header=legacy",
        "unsupported-vmess-tls" if security == "reality" => "vmess-tls=reality",
        "unsupported-vmess-tls" => "vmess-tls=other",
        "unsupported-security" => "security=other",
        "unsupported-transport" | "unsupported-vmess-transport" => "transport=unsupported",
        "unsupported-shadowsocks-plugin" => {
            compatibility_shadowsocks_plugin_bucket(parsed_url.as_ref())
        }
        "missing-shadowsocks-credential" => "credential=missing",
        "invalid-hysteria-bandwidth" => {
            compatibility_hysteria_bandwidth_detail(parsed_url.as_ref())
        }
        "unsupported-hysteria-transport" => "hysteria-transport=other",
        "unsupported-hysteria-obfuscation" => "hysteria-obfuscation=other",
        "missing-hysteria-obfuscation-credential" => "hysteria-obfuscation-credential=missing",
        "hysteria-obfuscation-credential-without-mode" => "hysteria-obfuscation=missing-mode",
        "unsupported-quic-encryption" => "quic-encryption=other",
        "unsupported-quic-header" => "quic-header=legacy",
        "unsupported-quic-parameters" => "quic-parameters=unsupported",
        "invalid-kcp-parameters" => "kcp-parameters=invalid",
        "missing-credential" => "credential=missing",
        _ => "detail=not-classified",
    };

    CheapCompatibilityRejectionContext {
        scheme: compatibility_scheme_bucket(&scheme),
        transport,
        security,
        detail,
    }
}

pub fn is_cheaply_supported_config(config: &str) -> bool {
    cheap_compatibility_rejection_reason(config).is_none()
}

pub fn is_light_consumer_compatible(config: &str) -> bool {
    let repaired = repair_escaped_query_suffixes(config);
    let cleaned = clean(repaired.as_deref().unwrap_or(config));
    let scheme = scheme_of(cleaned);

    match scheme.as_str() {
        "vless" | "trojan" => {
            let Ok(url) = Url::parse(cleaned) else {
                return false;
            };
            if url.host().is_none() || url.port().is_none() || url.port() == Some(0) {
                return false;
            }

            if scheme == "vless" && url.username().is_empty() {
                return false;
            }

            if scheme == "trojan"
                && url
                    .password()
                    .filter(|value| !value.is_empty())
                    .unwrap_or(url.username())
                    .is_empty()
            {
                return false;
            }

            let transport =
                normalize_transport(&first_query(&url, &["type", "network"], Some("tcp")));
            if !matches!(transport.as_str(), "raw" | "ws" | "grpc" | "kcp" | "quic") {
                return false;
            }

            let security = normalize_security_label(&first_query(&url, &["security"], Some("")));
            let valid_security = if scheme == "trojan" {
                matches!(security.as_str(), "" | "tls" | "t" | "tl" | "reality")
            } else {
                matches!(
                    security.as_str(),
                    "" | "none" | "tls" | "t" | "tl" | "reality"
                )
            };
            if !valid_security {
                return false;
            }
            if scheme == "trojan" && security == "none" {
                return false;
            }

            if security == "reality" && !matches!(transport.as_str(), "raw" | "grpc") {
                return false;
            }

            if scheme == "vless"
                && normalize_vless_flow(&first_query(&url, &["flow"], Some(""))).is_none()
            {
                return false;
            }

            let encryption = first_query(&url, &["encryption"], Some(""))
                .trim()
                .to_ascii_lowercase();
            if scheme == "vless" && !matches!(encryption.as_str(), "" | "none") {
                return false;
            }

            for key in [
                "fm",
                "finalmask",
                "extra",
                "ech",
                "pcs",
                "pinnedPeerCertSha256",
                "vcn",
                "verifyPeerCertByName",
                "packetEncoding",
                "spx",
                "spiderX",
            ] {
                if url
                    .query_pairs()
                    .any(|(name, _)| name.eq_ignore_ascii_case(key))
                {
                    return false;
                }
            }

            let header_type = first_query(&url, &["headerType", "header_type"], Some(""));
            if !header_type.is_empty() && !header_type.eq_ignore_ascii_case("none") {
                return false;
            }
            if transport == "kcp"
                && (!first_query(&url, &["seed"], Some("")).is_empty()
                    || security == "reality"
                    || kcp_settings(&url).is_err())
            {
                return false;
            }
            if transport == "quic" {
                let quic_security =
                    first_query(&url, &["quicSecurity", "quic_security"], Some("none"))
                        .trim()
                        .to_ascii_lowercase();
                if !matches!(quic_security.as_str(), "" | "none")
                    || !first_query(&url, &["key", "path"], Some("")).is_empty()
                    || !first_query(&url, &["host"], Some("")).is_empty()
                    || security == "reality"
                {
                    return false;
                }
            }

            if transport == "grpc" {
                let mode = first_query(&url, &["mode"], Some("gun"))
                    .trim()
                    .to_ascii_lowercase();
                if mode != "gun" {
                    return false;
                }
            }

            if transport == "ws"
                && url.query_pairs().any(|(key, _)| {
                    [
                        "ed",
                        "maxEarlyData",
                        "max_early_data",
                        "eh",
                        "earlyDataHeaderName",
                        "early_data_header_name",
                    ]
                    .iter()
                    .any(|name| key.eq_ignore_ascii_case(name))
                })
            {
                return false;
            }

            if security == "reality" {
                let pbk = first_query(
                    &url,
                    &["pbk", "publicKey", "public_key", "public-key"],
                    Some(""),
                );
                let sni = first_query(
                    &url,
                    &["sni", "servername", "server_name", "peer"],
                    Some(url.host_str().unwrap_or("")),
                );
                if pbk.trim().is_empty() || sni.trim().is_empty() {
                    return false;
                }
            }

            true
        }
        "vmess" => {
            let Some(value) = cleaned
                .split_once("://")
                .and_then(|(_, payload)| b64decode(payload))
                .and_then(|decoded| serde_json::from_slice::<Value>(&decoded).ok())
            else {
                return false;
            };

            let host = value
                .get("add")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let port = match value.get("port") {
                Some(Value::String(value)) => value.trim().parse::<u16>().ok(),
                Some(Value::Number(value)) => {
                    value.as_u64().and_then(|value| u16::try_from(value).ok())
                }
                _ => None,
            };
            if host.is_none() || port.is_none() || port == Some(0) {
                return false;
            }

            let network = normalize_vmess_transport(
                &json_text(value.get("net")).unwrap_or_else(|| "tcp".to_string()),
            );
            if !matches!(network.as_str(), "raw" | "ws" | "grpc" | "kcp" | "quic") {
                return false;
            }

            let vmess_type = json_text(value.get("type"))
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            if network == "raw" && !matches!(vmess_type.as_str(), "" | "none") {
                return false;
            }
            if network == "grpc" && !matches!(vmess_type.as_str(), "" | "none" | "gun") {
                return false;
            }
            if network == "kcp"
                && (!matches!(vmess_type.as_str(), "" | "none")
                    || value
                        .get("path")
                        .and_then(Value::as_str)
                        .is_some_and(|path| !path.trim().is_empty()))
            {
                return false;
            }
            if network == "quic"
                && (!matches!(vmess_type.as_str(), "" | "none")
                    || ["path", "host", "key"].iter().any(|key| {
                        value
                            .get(*key)
                            .and_then(Value::as_str)
                            .is_some_and(|item| !item.trim().is_empty())
                    })
                    || value
                        .get("quicSecurity")
                        .and_then(Value::as_str)
                        .is_some_and(|item| {
                            !matches!(item.trim().to_ascii_lowercase().as_str(), "" | "none")
                        }))
            {
                return false;
            }

            if boolish_value(value.get("allowInsecure")) {
                return false;
            }

            for key in ["ech", "pcs", "vcn"] {
                if value
                    .get(key)
                    .and_then(Value::as_str)
                    .is_some_and(|item| !item.trim().is_empty())
                {
                    return false;
                }
            }

            !value
                .get("mode")
                .and_then(Value::as_str)
                .is_some_and(|mode| !mode.trim().is_empty() && !mode.eq_ignore_ascii_case("gun"))
        }
        "ss" => {
            let Ok(url) = Url::parse(cleaned) else {
                return false;
            };
            if !ss_has_nonempty_password(cleaned) {
                return false;
            }
            !url.query_pairs()
                .any(|(key, _)| key.eq_ignore_ascii_case("plugin"))
        }
        "hysteria2" | "hy2" => {
            let Some((host, port_spec, auth_raw)) = hysteria2_parts(cleaned) else {
                return false;
            };
            if host.trim().is_empty()
                || percent_decode_str(&auth_raw)
                    .decode_utf8()
                    .map(|value| value.trim().is_empty())
                    .unwrap_or(true)
            {
                return false;
            }

            if port_spec.contains(',') || port_spec.contains('-') {
                return false;
            }

            let Ok(url) = Url::parse(cleaned) else {
                return false;
            };
            !url.query_pairs().any(|(key, value)| {
                key.eq_ignore_ascii_case("pinSHA256")
                    || key.eq_ignore_ascii_case("ech")
                    || (key.eq_ignore_ascii_case("insecure")
                        && matches!(
                            value.trim().to_ascii_lowercase().as_str(),
                            "1" | "true" | "yes" | "on"
                        ))
            })
        }
        "tuic" => is_supported_tuic_config(cleaned),
        "http" | "socks" | "socks4" | "socks4a" | "socks5" | "socks5h" => Url::parse(cleaned)
            .ok()
            .is_some_and(|url| endpoint_from_url(&url, Some(1080)).is_ok()),
        _ => false,
    }
}

fn boolish_value(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_u64().unwrap_or(0) != 0,
        Some(Value::String(value)) => matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        _ => false,
    }
}

pub fn is_locally_supported_config(config: &str) -> bool {
    let repaired = repair_escaped_query_suffixes(config);
    let config = repaired.as_deref().unwrap_or(config);
    let scheme = scheme_of(clean(config));

    if scheme == "tuic" {
        return is_supported_tuic_config(config);
    }

    if scheme == "hysteria" {
        let Ok(url) = Url::parse(clean(config)) else {
            return false;
        };
        if endpoint(config).is_none() {
            return false;
        }

        let protocol = hysteria_v1_protocol(&url);
        if !protocol.trim().eq_ignore_ascii_case("udp") {
            return false;
        }

        let parse_positive = |name: &str| {
            first_query(&url, &[name], Some(""))
                .trim()
                .parse::<u32>()
                .ok()
                .is_some_and(|value| value > 0)
        };

        if !parse_positive("upmbps") || !parse_positive("downmbps") {
            return false;
        }

        let obfs = first_query(&url, &["obfs"], Some(""))
            .trim()
            .to_ascii_lowercase();
        let obfs_param = first_query(&url, &["obfsparam"], Some(""))
            .trim()
            .to_string();
        if !obfs.is_empty() && obfs != "xplus" {
            return false;
        }
        if obfs == "xplus" && obfs_param.is_empty() {
            return false;
        }
        if obfs.is_empty() && !obfs_param.is_empty() {
            return false;
        }

        return true;
    }

    let Ok(parsed) = parse_config(config) else {
        return false;
    };

    if scheme == "ss" {
        return parsed["settings"]["password"]
            .as_str()
            .is_some_and(|password| !password.is_empty());
    }

    true
}

fn is_valid_tuic_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return false;
    }

    bytes.iter().enumerate().all(|(index, byte)| {
        if matches!(index, 8 | 13 | 18 | 23) {
            *byte == b'-'
        } else {
            byte.is_ascii_hexdigit()
        }
    })
}

pub fn is_supported_tuic_config(config: &str) -> bool {
    let cleaned = clean(config);
    if scheme_of(cleaned) != "tuic" {
        return false;
    }

    let Ok(url) = Url::parse(cleaned) else {
        return false;
    };
    if url.host().is_none() || url.port().is_none() || url.port() == Some(0) {
        return false;
    }

    let uuid = decode_component(url.username());
    if !is_valid_tuic_uuid(uuid.trim()) {
        return false;
    }
    if url
        .password()
        .is_some_and(|password| decode_component(password).is_empty())
    {
        return false;
    }

    let congestion = first_query(
        &url,
        &["congestion_control", "congestionControl"],
        Some("cubic"),
    )
    .trim()
    .to_ascii_lowercase();
    if !matches!(congestion.as_str(), "cubic" | "new_reno" | "bbr") {
        return false;
    }

    let relay_mode = first_query(&url, &["udp_relay_mode", "udpRelayMode"], Some("native"))
        .trim()
        .to_ascii_lowercase();
    if !matches!(relay_mode.as_str(), "native" | "quic") {
        return false;
    }

    let has_relay_mode = url.query_pairs().any(|(key, _)| {
        key.eq_ignore_ascii_case("udp_relay_mode") || key.eq_ignore_ascii_case("udpRelayMode")
    });
    let udp_over_stream_raw = first_query(&url, &["udp_over_stream", "udpOverStream"], Some(""));
    if !udp_over_stream_raw.trim().is_empty() {
        let value = match udp_over_stream_raw.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => return false,
        };
        if value && has_relay_mode {
            return false;
        }
    }

    for key in [
        "zero_rtt_handshake",
        "zeroRttHandshake",
        "insecure",
        "allowInsecure",
    ] {
        let raw = first_query(&url, &[key], Some(""));
        if !raw.trim().is_empty()
            && !matches!(
                raw.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "yes" | "on" | "0" | "false" | "no" | "off"
            )
        {
            return false;
        }
    }

    let network = first_query(&url, &["network"], Some(""));
    if !network.trim().is_empty()
        && !matches!(network.trim().to_ascii_lowercase().as_str(), "tcp" | "udp")
    {
        return false;
    }

    let heartbeat = first_query(&url, &["heartbeat"], Some(""));
    heartbeat.trim().is_empty() || valid_duration(&heartbeat)
}

fn valid_duration(value: &str) -> bool {
    let value = value.trim();
    let split = value
        .char_indices()
        .find(|(_, ch)| !ch.is_ascii_digit())
        .map(|(index, _)| index)
        .unwrap_or(value.len());
    if split == 0 {
        return false;
    }
    let amount = match value[..split].parse::<u64>() {
        Ok(amount) if amount > 0 => amount,
        _ => return false,
    };
    let unit = &value[split..];
    matches!(unit, "" | "ms" | "s" | "m" | "h") && amount <= u32::MAX as u64
}

pub(crate) fn parse_config(config: &str) -> Result<Value, String> {
    let repaired = repair_escaped_query_suffixes(config);
    let config = repaired.as_deref().unwrap_or(config);
    let scheme = scheme_of(clean(config));

    match scheme.as_str() {
        "vless" => parse_vless(config),
        "vmess" => parse_vmess(config),
        "trojan" => parse_trojan(config),
        "ss" => parse_ss(config),
        "hysteria2" | "hy2" => parse_hy2(config),
        "wg" => parse_wg(config),
        "socks" | "socks5" | "socks5h" | "http" => parse_basic(config),
        _ => Err(format!("unsupported scheme {scheme}")),
    }
}

fn unique_parsed(candidates: &[String]) -> (Vec<ParsedConfig>, Vec<RejectedConfig>) {
    let mut originals = Vec::new();
    let mut seen_clean = HashSet::new();

    for original in candidates {
        let cleaned = clean(original).to_string();
        if seen_clean.insert(cleaned.clone()) {
            originals.push((original.clone(), cleaned));
        }
    }

    let mut parsed = Vec::new();
    let mut rejected = Vec::new();

    for (original, cleaned) in originals {
        match parse_config(&cleaned) {
            Ok(value) => parsed.push((original, value)),
            Err(error) => rejected.push((original, error)),
        }
    }

    (parsed, rejected)
}

fn xray_rejects_unencrypted_vless(value: &Value) -> bool {
    if !value
        .get("protocol")
        .and_then(Value::as_str)
        .is_some_and(|protocol| protocol.eq_ignore_ascii_case("vless"))
    {
        return false;
    }

    let security = value
        .get("streamSettings")
        .and_then(|settings| settings.get("security"))
        .and_then(Value::as_str)
        .unwrap_or("none");
    if !security.is_empty() && !security.eq_ignore_ascii_case("none") {
        return false;
    }

    let encryption = value
        .get("settings")
        .and_then(|settings| settings.get("encryption"))
        .and_then(Value::as_str)
        .unwrap_or("none");
    encryption.is_empty() || encryption.eq_ignore_ascii_case("none")
}

fn xray_compatibility_filter(
    parsed: Vec<ParsedConfig>,
) -> (Vec<ParsedConfig>, Vec<RejectedConfig>) {
    let mut supported = Vec::with_capacity(parsed.len());
    let mut rejected = Vec::new();

    for (config, value) in parsed {
        let network = value
            .get("streamSettings")
            .and_then(|settings| settings.get("network"))
            .and_then(Value::as_str);

        if network.is_some_and(|network| network.eq_ignore_ascii_case("http")) {
            rejected.push((
                config,
                "Xray HTTP transport removed; use XHTTP or a sing-box-compatible backend"
                    .to_string(),
            ));
        } else if network.is_some_and(|network| network.eq_ignore_ascii_case("quic")) {
            rejected.push((
                config,
                "V2Ray QUIC transport must use the sing-box-compatible backend".to_string(),
            ));
        } else if xray_rejects_unencrypted_vless(&value) {
            rejected.push((
                config,
                "Xray rejects public VLESS without TLS/REALITY or VLESS encryption; use sing-box when supported".to_string(),
            ));
        } else {
            supported.push((config, value));
        }
    }

    (supported, rejected)
}

fn allocated_ports(count: usize) -> Result<Vec<u16>, String> {
    let mut ports = Vec::with_capacity(count);
    let mut listeners = Vec::with_capacity(count);

    for _ in 0..count {
        let listener =
            std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|error| error.to_string())?;
        ports.push(
            listener
                .local_addr()
                .map_err(|error| error.to_string())?
                .port(),
        );
        listeners.push(listener);
    }

    drop(listeners);
    Ok(ports)
}

fn split_hysteria2_endpoint_conflicts(entries: &[(String, Value)]) -> Vec<Vec<(String, Value)>> {
    let mut non_hysteria2 = Vec::new();
    let mut groups = Vec::<(HashSet<(String, u16)>, Vec<(String, Value)>)>::new();

    for entry in entries {
        let scheme = scheme_of(clean(&entry.0));
        if !matches!(scheme.as_str(), "hysteria2" | "hy2") {
            non_hysteria2.push(entry.clone());
            continue;
        }

        let endpoint = entry
            .1
            .get("settings")
            .and_then(|settings| settings.get("address"))
            .and_then(Value::as_str)
            .zip(
                entry
                    .1
                    .get("settings")
                    .and_then(|settings| settings.get("port"))
                    .and_then(Value::as_u64),
            )
            .and_then(|(host, port)| {
                u16::try_from(port)
                    .ok()
                    .map(|port| (host.to_ascii_lowercase(), port))
            });

        let Some(endpoint) = endpoint else {
            non_hysteria2.push(entry.clone());
            continue;
        };

        if let Some((endpoints, group)) = groups
            .iter_mut()
            .find(|(endpoints, _)| !endpoints.contains(&endpoint))
        {
            endpoints.insert(endpoint);
            group.push(entry.clone());
            continue;
        }

        let mut endpoints = HashSet::new();
        endpoints.insert(endpoint);
        groups.push((endpoints, vec![entry.clone()]));
    }

    if groups.is_empty() {
        return vec![non_hysteria2];
    }

    let mut batches = Vec::with_capacity(groups.len());

    if let Some((_, first_group)) = groups.first_mut() {
        let mut batch = Vec::with_capacity(non_hysteria2.len() + first_group.len());
        batch.append(&mut non_hysteria2);
        batch.append(first_group);
        batches.push(batch);
    }

    batches.extend(groups.into_iter().skip(1).map(|(_, group)| group));
    batches
}

fn xray_config(entries: &[(String, Value)]) -> Result<(Value, Vec<u16>), String> {
    let ports = allocated_ports(entries.len())?;
    let mut inbounds = Vec::with_capacity(entries.len());
    let mut outbounds = Vec::with_capacity(entries.len());
    let mut rules = Vec::with_capacity(entries.len());

    for (index, (_, outbound)) in entries.iter().enumerate() {
        let in_tag = format!("in-{index}");
        let out_tag = format!("out-{index}");

        inbounds.push(json!({
            "tag": in_tag,
            "listen": "127.0.0.1",
            "port": ports[index],
            "protocol": "socks",
            "settings": {
                "auth": "noauth",
                "udp": false,
            }
        }));

        let mut outbound = outbound.clone();
        outbound["tag"] = json!(out_tag);
        outbounds.push(outbound);

        rules.push(json!({
            "type": "field",
            "inboundTag": [in_tag],
            "outboundTag": out_tag,
        }));
    }

    Ok((
        json!({
            "log": { "loglevel": "error" },
            "inbounds": inbounds,
            "outbounds": outbounds,
            "routing": {
                "domainStrategy": "AsIs",
                "rules": rules,
            }
        }),
        ports,
    ))
}

fn make_temp_dir() -> Result<std::path::PathBuf, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let path = std::env::temp_dir().join(format!("proxyrift-xray-{}-{nanos}", std::process::id()));

    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        builder.create(&path).map_err(|error| error.to_string())?;
    }

    #[cfg(not(unix))]
    std::fs::create_dir(&path).map_err(|error| error.to_string())?;

    Ok(path)
}

fn start_xray(
    binary: &str,
    config_path: &std::path::Path,
    log_path: &std::path::Path,
) -> Result<Child, String> {
    let log = File::create(log_path).map_err(|error| error.to_string())?;
    let stderr = log.try_clone().map_err(|error| error.to_string())?;

    Command::new(binary)
        .args(["run", "-c"])
        .arg(config_path)
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(stderr))
        .stdin(Stdio::null())
        .spawn()
        .map_err(|error| error.to_string())
}

fn xray_log_tail_from_contents(contents: &str) -> String {
    let tail = contents
        .chars()
        .rev()
        .take(1200)
        .collect::<String>()
        .chars()
        .rev()
        .collect::<String>();
    let compact = tail
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");
    if compact.is_empty() {
        return "<no diagnostic output captured>".to_string();
    }
    crate::sanitize_core_log_text(&compact)
}

fn xray_log_tail(log_path: &std::path::Path) -> String {
    let contents = std::fs::read_to_string(log_path).unwrap_or_default();
    xray_log_tail_from_contents(&contents)
}

fn xray_log_diagnostic(log_path: &std::path::Path) -> String {
    let contents = std::fs::read_to_string(log_path).unwrap_or_default();
    if crate::compact_logs_enabled() {
        crate::compact_core_log_summary(&contents)
    } else {
        xray_log_tail(log_path)
    }
}

async fn ports_ready(child: &mut Child, ports: &[u16]) -> bool {
    let deadline = tokio::time::Instant::now() + CORE_START_TIMEOUT;
    let mut pending = ports.to_vec();
    let workers = pending.len().clamp(1, 64);

    while !pending.is_empty() && tokio::time::Instant::now() < deadline {
        if child.try_wait().ok().flatten().is_some() {
            return false;
        }

        let checks = stream::iter(pending.clone())
            .map(|port| async move {
                let ready = timeout(
                    Duration::from_millis(150),
                    TcpStream::connect(("127.0.0.1", port)),
                )
                .await
                .ok()
                .and_then(Result::ok)
                .is_some();
                (port, ready)
            })
            .buffer_unordered(workers)
            .collect::<Vec<_>>()
            .await;

        pending = checks
            .into_iter()
            .filter_map(|(port, ready)| (!ready).then_some(port))
            .collect();

        if !pending.is_empty() {
            sleep(Duration::from_millis(50)).await;
        }
    }

    pending.is_empty()
}

pub(crate) fn rate_limit_wait(headers: &reqwest::header::HeaderMap) -> Duration {
    headers
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .map(Duration::from_secs)
        .unwrap_or(RATE_LIMIT_DEFAULT_WAIT)
        .max(RATE_LIMIT_MIN_WAIT)
        .min(RATE_LIMIT_MAX_WAIT)
}

pub(crate) fn timeout_duration(seconds: f64) -> Result<Duration, String> {
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err("timeout must be a positive finite number".to_string());
    }

    Duration::try_from_secs_f64(seconds)
        .map_err(|_| "timeout exceeds the maximum supported duration".to_string())
}

fn client_for_port(
    port: u16,
    timeout_seconds: f64,
    fresh_connections: bool,
) -> Result<Client, String> {
    let request_timeout = timeout_duration(timeout_seconds)?;

    let mut builder = Client::builder()
        .proxy(
            reqwest::Proxy::all(format!("socks5h://127.0.0.1:{port}"))
                .map_err(|error| error.to_string())?,
        )
        .timeout(request_timeout)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("ProxyRift/3.0");

    if fresh_connections {
        builder = builder.pool_max_idle_per_host(0);
    }

    builder.build().map_err(|error| error.to_string())
}

fn valid_probe_status(url: &Url, status: u16) -> bool {
    (url.as_str() != PRIMARY_TARGET && url.as_str() != GOOGLE_GENERATE_204_TARGET) || status == 204
}

pub(crate) fn throughput_bytes_for_target(url: &str) -> Option<usize> {
    if STRICT_THROUGHPUT_TARGETS.contains(&url) {
        Some(STRICT_THROUGHPUT_BYTES)
    } else if LIGHT_TRANSFER_STABILITY_TARGETS.contains(&url) {
        Some(LIGHT_TRANSFER_STABILITY_BYTES)
    } else {
        None
    }
}

pub(crate) fn minimum_probe_body_bytes_for_target(_url: &str, configured_minimum: usize) -> usize {
    configured_minimum
}

pub(crate) fn response_limit_for_target(url: &str) -> usize {
    throughput_bytes_for_target(url).unwrap_or(MAX_RESPONSE_BYTES)
}

pub(crate) fn is_throughput_target(url: &str) -> bool {
    throughput_bytes_for_target(url).is_some()
}

fn valid_probe_body(url: &Url, body: &[u8]) -> bool {
    if let Some(minimum_bytes) = throughput_bytes_for_target(url.as_str()) {
        return body.len() >= minimum_bytes;
    }

    match url.as_str() {
        PRIMARY_TARGET => body.is_empty(),
        "https://example.com/" => !body.is_empty(),
        _ => true,
    }
}

fn append_limited_response_chunk_to(body: &mut Vec<u8>, chunk: &[u8], limit: usize) -> bool {
    if chunk.len() > limit.saturating_sub(body.len()) {
        return false;
    }
    body.extend_from_slice(chunk);
    true
}

pub(crate) async fn read_response_body_limited_to(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, ()> {
    let mut body = Vec::with_capacity(limit.min(16_384));

    while let Some(chunk) = response.chunk().await.map_err(|_| ())? {
        if !append_limited_response_chunk_to(&mut body, &chunk, limit) {
            return Err(());
        }
    }

    Ok(body)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ResponseBodyReadError {
    pub(crate) bytes_transferred: usize,
}

pub(crate) async fn read_response_body_at_least(
    mut response: reqwest::Response,
    minimum: usize,
) -> Result<Vec<u8>, ResponseBodyReadError> {
    let mut body = Vec::with_capacity(minimum.min(16_384));

    while body.len() < minimum {
        let chunk = response
            .chunk()
            .await
            .map_err(|_| ResponseBodyReadError {
                bytes_transferred: body.len(),
            })?
            .ok_or(ResponseBodyReadError {
                bytes_transferred: body.len(),
            })?;
        let needed = minimum - body.len();
        if chunk.len() >= needed {
            body.extend_from_slice(&chunk[..needed]);
            return Ok(body);
        }
        body.extend_from_slice(&chunk);
    }

    Ok(body)
}

pub(crate) async fn read_response_body_at_least_with_max_idle(
    mut response: reqwest::Response,
    minimum: usize,
    max_idle_gap: Duration,
) -> Result<Vec<u8>, ResponseBodyReadError> {
    let mut body = Vec::with_capacity(minimum.min(16_384));
    let mut last_chunk = Instant::now();

    while body.len() < minimum {
        let chunk = response
            .chunk()
            .await
            .map_err(|_| ResponseBodyReadError {
                bytes_transferred: body.len(),
            })?
            .ok_or(ResponseBodyReadError {
                bytes_transferred: body.len(),
            })?;
        if last_chunk.elapsed() > max_idle_gap {
            return Err(ResponseBodyReadError {
                bytes_transferred: body.len().saturating_add(chunk.len()),
            });
        }

        let needed = minimum - body.len();
        if chunk.len() >= needed {
            body.extend_from_slice(&chunk[..needed]);
            return Ok(body);
        }
        body.extend_from_slice(&chunk);
        last_chunk = Instant::now();
    }

    Ok(body)
}

async fn probe_request(client: &Client, url: Url) -> Result<ProbeSample, ProbeError> {
    probe_request_with_minimum(client, url, None).await
}

async fn probe_request_with_minimum(
    client: &Client,
    url: Url,
    minimum_body_bytes: Option<usize>,
) -> Result<ProbeSample, ProbeError> {
    probe_request_with_minimum_mode(client, url, minimum_body_bytes, false).await
}

async fn probe_request_with_minimum_mode(
    client: &Client,
    url: Url,
    minimum_body_bytes: Option<usize>,
    target_pool_mode: bool,
) -> Result<ProbeSample, ProbeError> {
    if target_is_rate_limited(url.as_str()) {
        return Err(ProbeError::TargetCoolingDown);
    }

    let started = Instant::now();
    let minimum_body_bytes = minimum_body_bytes
        .map(|minimum| minimum_probe_body_bytes_for_target(url.as_str(), minimum));
    let response_limit =
        minimum_body_bytes.unwrap_or_else(|| response_limit_for_target(url.as_str()));
    let mut request = client.get(url.as_str());
    if is_throughput_target(url.as_str()) || minimum_body_bytes.is_some() {
        request = request.timeout(SUSTAINED_THROUGHPUT_TIMEOUT);
    }
    let response = request
        .send()
        .await
        .map_err(|error| ProbeError::Failed(classify_probe_reqwest_error(&error)))?;

    if response.status().as_u16() == 429 {
        let wait = rate_limit_wait(response.headers());
        record_target_rate_limit(url.as_str());
        if !target_pool_mode {
            let event = RATE_LIMIT_EVENTS.load(Ordering::Acquire);
            let jitter_ms = RATE_LIMIT_JITTER_BASE_MS + (event % 8) * RATE_LIMIT_JITTER_STEP_MS;
            let delay = wait
                .min(Duration::from_secs(2))
                .max(Duration::from_millis(jitter_ms));
            sleep(delay).await;
        }
        return Err(ProbeError::RateLimited);
    }

    if !response.status().is_success() || !valid_probe_status(&url, response.status().as_u16()) {
        return Err(ProbeError::Failed(classify_http_probe_status(
            response.status().as_u16(),
        )));
    }

    let throughput_target = is_throughput_target(url.as_str());
    if !throughput_target
        && minimum_body_bytes.is_none()
        && response
            .content_length()
            .is_some_and(|length| length as usize > response_limit)
    {
        return Err(ProbeError::Failed(FailureCategory::MalformedResponse));
    }

    let status_is_empty_success = response.status().as_u16() == 204;
    let body = if throughput_target || minimum_body_bytes.is_some() {
        read_response_body_at_least(response, response_limit)
            .await
            .map_err(|error| ProbeError::FailedWithBytes {
                category: FailureCategory::MeasurementIncomplete,
                bytes_transferred: error.bytes_transferred,
            })?
    } else {
        read_response_body_limited_to(response, response_limit)
            .await
            .map_err(|_| ProbeError::Failed(FailureCategory::MalformedResponse))?
    };
    let body_valid = minimum_body_bytes
        .map(|minimum| body.len() >= minimum)
        .unwrap_or_else(|| {
            body.len() <= response_limit
                && (body.len() >= MIN_RESPONSE_BYTES || status_is_empty_success)
                && valid_probe_body(&url, &body)
        });

    if !body_valid {
        return Err(ProbeError::Failed(FailureCategory::MalformedResponse));
    }

    Ok(ProbeSample {
        latency_ms: started.elapsed().as_secs_f64() * 1000.0,
        bytes: body.len(),
    })
}

async fn probe_request_sustained(
    client: &Client,
    url: Url,
    segments: usize,
    minimum_body_bytes: usize,
    max_idle_gap: Duration,
) -> Result<ProbeSample, ProbeError> {
    probe_request_sustained_mode(
        client,
        url,
        segments,
        minimum_body_bytes,
        max_idle_gap,
        false,
    )
    .await
}

async fn probe_request_sustained_mode(
    client: &Client,
    url: Url,
    segments: usize,
    minimum_body_bytes: usize,
    max_idle_gap: Duration,
    target_pool_mode: bool,
) -> Result<ProbeSample, ProbeError> {
    if target_is_rate_limited(url.as_str()) {
        return Err(ProbeError::TargetCoolingDown);
    }

    let started = Instant::now();
    let required_bytes = minimum_probe_body_bytes_for_target(
        url.as_str(),
        segments.max(1).saturating_mul(minimum_body_bytes),
    );

    let mut request = client.get(url.as_str());
    request = request.timeout(SUSTAINED_THROUGHPUT_TIMEOUT);
    let response = request
        .send()
        .await
        .map_err(|error| ProbeError::Failed(classify_probe_reqwest_error(&error)))?;

    if response.status().as_u16() == 429 {
        let wait = rate_limit_wait(response.headers());
        record_target_rate_limit(url.as_str());
        if !target_pool_mode {
            let event = RATE_LIMIT_EVENTS.load(Ordering::Acquire);
            let jitter_ms = RATE_LIMIT_JITTER_BASE_MS + (event % 8) * RATE_LIMIT_JITTER_STEP_MS;
            let delay = wait
                .min(Duration::from_secs(2))
                .max(Duration::from_millis(jitter_ms));
            sleep(delay).await;
        }
        return Err(ProbeError::RateLimited);
    }

    if !response.status().is_success() || !valid_probe_status(&url, response.status().as_u16()) {
        return Err(ProbeError::Failed(classify_http_probe_status(
            response.status().as_u16(),
        )));
    }

    let body = read_response_body_at_least_with_max_idle(response, required_bytes, max_idle_gap)
        .await
        .map_err(|error| ProbeError::FailedWithBytes {
            category: FailureCategory::MeasurementIncomplete,
            bytes_transferred: error.bytes_transferred,
        })?;

    Ok(ProbeSample {
        latency_ms: started.elapsed().as_secs_f64() * 1000.0,
        bytes: body.len(),
    })
}

pub(crate) async fn probe_request_with_validation_policy(
    client: &Client,
    url: Url,
    policy: ValidationPolicy,
) -> Result<ProbeSample, ProbeError> {
    match (
        policy.sustained_stream_segments,
        policy.sustained_stream_max_idle,
        policy.minimum_body_bytes,
    ) {
        (Some(segments), Some(max_idle_gap), Some(minimum_body_bytes)) if segments > 1 => {
            if policy.target_pool_mode {
                probe_request_sustained_mode(
                    client,
                    url,
                    segments,
                    minimum_body_bytes,
                    max_idle_gap,
                    true,
                )
                .await
            } else {
                probe_request_sustained(client, url, segments, minimum_body_bytes, max_idle_gap)
                    .await
            }
        }
        _ => {
            if policy.target_pool_mode {
                probe_request_with_minimum_mode(client, url, policy.minimum_body_bytes, true).await
            } else {
                probe_request_with_minimum(client, url, policy.minimum_body_bytes).await
            }
        }
    }
}

pub(crate) async fn validate_clients_with_target_pool(
    clients: &[Client],
    targets: &[Url],
    workers: usize,
    policy: ValidationPolicy,
) -> Vec<Option<ProxyMetrics>> {
    validate_clients_with_target_pool_inner(clients, targets, workers, policy, None, None).await
}

pub(crate) async fn validate_clients_with_target_pool_detailed(
    clients: &[Client],
    targets: &[Url],
    workers: usize,
    policy: ValidationPolicy,
    candidate_configs: &[String],
    diagnostics: &mut HashMap<String, CandidateValidationEvidence>,
) -> Vec<Option<ProxyMetrics>> {
    validate_clients_with_target_pool_inner(
        clients,
        targets,
        workers,
        policy,
        Some(candidate_configs),
        Some(diagnostics),
    )
    .await
}

async fn validate_clients_with_target_pool_inner(
    clients: &[Client],
    targets: &[Url],
    workers: usize,
    policy: ValidationPolicy,
    candidate_configs: Option<&[String]>,
    diagnostics: Option<&mut HashMap<String, CandidateValidationEvidence>>,
) -> Vec<Option<ProxyMetrics>> {
    let count = clients.len();
    let minimum_targets = policy.min_successful_targets.max(1);
    let mut successful_targets = vec![0usize; count];
    let mut attempts = vec![0usize; count];
    let mut latencies = vec![Vec::<f64>::new(); count];
    let mut throughputs = vec![Vec::<f64>::new(); count];
    let mut successful_target_urls = vec![Vec::<String>::new(); count];
    let mut diagnostic_attempts =
        candidate_configs.map(|_| vec![Vec::<ProbeAttemptEvidence>::new(); count]);
    let mut diagnostic_bytes = candidate_configs.map(|_| vec![0u64; count]);
    let mut diagnostic_durations = candidate_configs.map(|_| vec![0.0f64; count]);
    let mut diagnostic_failures = candidate_configs.map(|_| vec![None::<FailureCategory>; count]);

    for target in targets {
        if successful_targets
            .iter()
            .all(|successes| *successes >= minimum_targets)
        {
            break;
        }
        if target_is_rate_limited(target.as_str()) {
            crate::emit_log_if!(
                !crate::compact_logs_enabled();
                "[INFO] [Targets] Switching away from cooling-down host | {}",
                target.host_str().unwrap_or(target.as_str())
            );
            continue;
        }

        let eligible = (0..count)
            .filter(|&index| successful_targets[index] < minimum_targets)
            .collect::<Vec<_>>();
        let mut target_throttled = false;

        let maximum_chunk_size = workers.clamp(1, TARGET_POOL_MAX_PROBE_CHUNK_SIZE);
        let mut chunk_size = initial_target_pool_probe_chunk_size(
            maximum_chunk_size,
            target_performance_score(target.as_str()),
        );
        let mut offset = 0usize;
        while offset < eligible.len() {
            if target_is_rate_limited(target.as_str()) {
                target_throttled = true;
                break;
            }

            let end = offset.saturating_add(chunk_size).min(eligible.len());
            let chunk = &eligible[offset..end];
            let rate_limits_before = target_rate_limit_events(target.as_str());
            let target_identity = target.as_str().to_string();
            let results = stream::iter(chunk.iter().copied())
                .map(|index| {
                    let client = &clients[index];
                    let target = target.clone();
                    async move {
                        let started = Instant::now();
                        let result =
                            probe_request_with_validation_policy(client, target, policy).await;
                        (index, result, started.elapsed().as_secs_f64() * 1000.0)
                    }
                })
                .buffer_unordered(workers.max(1).min(chunk.len().max(1)))
                .collect::<Vec<_>>()
                .await;

            let mut chunk_probes = 0u64;
            let mut chunk_successes = 0u64;
            let mut chunk_rate_limits = 0u64;
            let mut chunk_successful_latency_ms_per_mib = 0.0;

            for (index, result, request_duration_ms) in results {
                chunk_probes = chunk_probes.saturating_add(1);
                attempts[index] = attempts[index].saturating_add(1);
                if let Some(durations) = diagnostic_durations.as_mut() {
                    durations[index] += request_duration_ms;
                }
                match result {
                    Ok(sample) => {
                        let passed = sample.latency_ms <= policy.max_latency_ms;
                        if let Some(bytes) = diagnostic_bytes.as_mut() {
                            bytes[index] = bytes[index].saturating_add(sample.bytes as u64);
                        }
                        if let Some(attempts_by_candidate) = diagnostic_attempts.as_mut() {
                            attempts_by_candidate[index].push(ProbeAttemptEvidence {
                                attempt_index: u32::try_from(attempts[index]).unwrap_or(u32::MAX),
                                target: target_identity.clone(),
                                reconnect: false,
                                passed,
                                failure_category: (!passed)
                                    .then_some(FailureCategory::ProxyTimeout),
                                latency_ms: Some(sample.latency_ms),
                                bytes_transferred: sample.bytes as u64,
                                duration_ms: request_duration_ms,
                            });
                        }
                        if passed {
                            successful_target_urls[index].push(target_identity.clone());
                            chunk_successes = chunk_successes.saturating_add(1);
                            chunk_successful_latency_ms_per_mib += sample.latency_ms
                                * LIGHT_TRANSFER_STABILITY_BYTES as f64
                                / sample.bytes.max(1) as f64;
                            successful_targets[index] = successful_targets[index].saturating_add(1);
                            latencies[index].push(sample.latency_ms);
                            if sample.latency_ms > 0.0 && is_throughput_target(&target_identity) {
                                throughputs[index]
                                    .push(sample.bytes as f64 * 8.0 / sample.latency_ms);
                            }
                        } else if let Some(failures) = diagnostic_failures.as_mut() {
                            failures[index].get_or_insert(FailureCategory::ProxyTimeout);
                        }
                    }
                    Err(ProbeError::FailedWithBytes {
                        category,
                        bytes_transferred,
                    }) => {
                        if let Some(bytes) = diagnostic_bytes.as_mut() {
                            bytes[index] = bytes[index].saturating_add(bytes_transferred as u64);
                        }
                        if let Some(attempts_by_candidate) = diagnostic_attempts.as_mut() {
                            attempts_by_candidate[index].push(ProbeAttemptEvidence {
                                attempt_index: u32::try_from(attempts[index]).unwrap_or(u32::MAX),
                                target: target_identity.clone(),
                                reconnect: false,
                                passed: false,
                                failure_category: Some(category),
                                latency_ms: None,
                                bytes_transferred: bytes_transferred as u64,
                                duration_ms: request_duration_ms,
                            });
                        }
                        if let Some(failures) = diagnostic_failures.as_mut() {
                            failures[index].get_or_insert(category);
                        }
                    }
                    Err(ProbeError::Failed(category)) => {
                        if let Some(attempts_by_candidate) = diagnostic_attempts.as_mut() {
                            attempts_by_candidate[index].push(ProbeAttemptEvidence {
                                attempt_index: u32::try_from(attempts[index]).unwrap_or(u32::MAX),
                                target: target_identity.clone(),
                                reconnect: false,
                                passed: false,
                                failure_category: Some(category),
                                latency_ms: None,
                                bytes_transferred: 0,
                                duration_ms: request_duration_ms,
                            });
                        }
                        if let Some(failures) = diagnostic_failures.as_mut() {
                            failures[index].get_or_insert(category);
                        }
                    }
                    Err(ProbeError::RateLimited) => {
                        chunk_rate_limits = chunk_rate_limits.saturating_add(1);
                        if let Some(attempts_by_candidate) = diagnostic_attempts.as_mut() {
                            attempts_by_candidate[index].push(ProbeAttemptEvidence {
                                attempt_index: u32::try_from(attempts[index]).unwrap_or(u32::MAX),
                                target: target_identity.clone(),
                                reconnect: false,
                                passed: false,
                                failure_category: Some(FailureCategory::TargetRateLimited),
                                latency_ms: None,
                                bytes_transferred: 0,
                                duration_ms: request_duration_ms,
                            });
                        }
                        if let Some(failures) = diagnostic_failures.as_mut() {
                            failures[index].get_or_insert(FailureCategory::TargetRateLimited);
                        }
                    }
                    Err(ProbeError::TargetCoolingDown) => {
                        if let Some(attempts_by_candidate) = diagnostic_attempts.as_mut() {
                            attempts_by_candidate[index].push(ProbeAttemptEvidence {
                                attempt_index: u32::try_from(attempts[index]).unwrap_or(u32::MAX),
                                target: target_identity.clone(),
                                reconnect: false,
                                passed: false,
                                failure_category: Some(FailureCategory::TargetRateLimited),
                                latency_ms: None,
                                bytes_transferred: 0,
                                duration_ms: request_duration_ms,
                            });
                        }
                        if let Some(failures) = diagnostic_failures.as_mut() {
                            failures[index].get_or_insert(FailureCategory::TargetRateLimited);
                        }
                    }
                }
            }

            record_target_performance(
                target.as_str(),
                chunk_probes,
                chunk_successes,
                chunk_rate_limits,
                chunk_successful_latency_ms_per_mib,
            );

            let rate_limits_in_chunk =
                target_rate_limit_events(target.as_str()).saturating_sub(rate_limits_before);
            offset = end;
            if target_is_rate_limited(target.as_str()) {
                target_throttled = true;
                break;
            }
            chunk_size = next_target_pool_probe_chunk_size(
                chunk_size,
                maximum_chunk_size,
                rate_limits_in_chunk,
            );
        }

        if target_throttled {
            crate::emit_log_if!(
                !crate::compact_logs_enabled();
                "[WARN] [Targets] Switching to an alternate download host | {}",
                target.host_str().unwrap_or(target.as_str())
            );
        }
    }

    let metrics = (0..count)
        .map(|index| {
            if successful_targets[index] < minimum_targets
                || successful_targets[index] < policy.min_successful_attempts
                || latencies[index].is_empty()
                || latencies[index].iter().copied().fold(0.0, f64::max) > policy.max_latency_ms
            {
                return None;
            }

            let mut values = latencies[index].clone();
            values.sort_by(f64::total_cmp);
            let right = values.len() / 2;
            let median = if values.len() % 2 == 1 {
                values[right]
            } else {
                (values[right - 1] + values[right]) / 2.0
            };

            Some(ProxyMetrics {
                successes: successful_targets[index],
                attempts: attempts[index],
                median_ms: median,
                min_ms: values[0],
                jitter_ms: latency_jitter(&values),
                throughput_kbps: throughput_kbps(&throughputs[index]),
                successful_targets: successful_target_urls[index].clone(),
            })
        })
        .collect::<Vec<_>>();

    if let (Some(candidate_configs), Some(evidence)) = (candidate_configs, diagnostics) {
        for index in 0..count.min(candidate_configs.len()) {
            let passed = metrics[index].is_some();
            let failure_category = if passed {
                None
            } else {
                diagnostic_failures
                    .as_ref()
                    .and_then(|failures| failures[index])
                    .or_else(|| (attempts[index] > 0).then_some(FailureCategory::Unknown))
            };
            let probe_attempts = diagnostic_attempts
                .as_ref()
                .map_or_else(Vec::new, |attempts_by_candidate| {
                    attempts_by_candidate[index].clone()
                });
            let bytes_transferred = diagnostic_bytes.as_ref().map_or(0, |bytes| bytes[index]);
            let duration_ms = diagnostic_durations
                .as_ref()
                .map_or(0.0, |durations| durations[index]);
            evidence.insert(
                candidate_configs[index].clone(),
                CandidateValidationEvidence {
                    metrics: metrics[index].clone(),
                    passed,
                    failure_category,
                    attempts: attempts[index],
                    successes: successful_targets[index],
                    bytes_transferred,
                    duration_ms,
                    reconnect_attempted: false,
                    reconnect_metrics: None,
                    reconnect_failure_category: None,
                    reconnect_bytes_transferred: 0,
                    reconnect_duration_ms: 0.0,
                    probe_attempts,
                },
            );
        }
    }

    metrics
}
async fn functional_attempt(client: &Client, target: &Url) -> Result<ProbeSample, ProbeError> {
    probe_request(client, target.clone()).await
}

async fn check_batch(
    binary: &str,
    entries: &[(String, Value)],
    target: &Url,
    workers: usize,
    timeout_seconds: f64,
    xray_cache: &mut XrayEndpointCache,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    if entries.is_empty() {
        return Ok(HashMap::new());
    }

    let mut pending_batches = vec![entries.to_vec()];
    let mut combined = HashMap::new();
    let mut core_failures = 0usize;

    while let Some(batch_entries) = pending_batches.pop() {
        let batch_entries = pin_xray_entries(&batch_entries, xray_cache).await;
        if batch_entries.is_empty() {
            continue;
        }

        let split_batches = split_hysteria2_endpoint_conflicts(&batch_entries);
        if split_batches.len() > 1 {
            for split in split_batches.into_iter().rev() {
                pending_batches.push(split);
            }
            continue;
        }

        let batch_entries = split_batches
            .into_iter()
            .next()
            .expect("split helper always returns at least one batch");

        let work = make_temp_dir()?;
        let config_path = work.join("xray.json");
        let log_path = work.join("xray.log");
        let (config, local_ports) = match xray_config(&batch_entries) {
            Ok(value) => value,
            Err(error) => {
                let _ = fs::remove_dir_all(&work);
                return Err(error);
            }
        };

        if let Err(error) = serde_json::to_vec(&config)
            .map_err(|error| error.to_string())
            .and_then(|bytes| fs::write(&config_path, bytes).map_err(|error| error.to_string()))
        {
            let _ = fs::remove_dir_all(&work);
            return Err(error);
        }

        let mut child = match start_xray(binary, &config_path, &log_path) {
            Ok(child) => child,
            Err(error) => {
                let _ = fs::remove_dir_all(&work);
                return Err(error);
            }
        };

        if !ports_ready(&mut child, &local_ports).await {
            let failure_state = match child.try_wait().ok().flatten() {
                Some(status) => format!(
                    "process exited before listeners were ready (success={}, code={:?})",
                    status.success(),
                    status.code()
                ),
                None => format!(
                    "listeners were not ready within {}s",
                    CORE_START_TIMEOUT.as_secs()
                ),
            };
            core_failures += 1;
            let _ = child.kill();
            let _ = child.wait();

            if batch_entries.len() > 1 && core_failures < MAX_CORE_FAILURES_PER_VALIDATION {
                let mid = batch_entries.len() / 2;
                pending_batches.push(batch_entries[..mid].to_vec());
                pending_batches.push(batch_entries[mid..].to_vec());
            } else {
                let tail = xray_log_diagnostic(&log_path);

                crate::emit_log_if!(!crate::compact_logs_enabled();
                    "[INFO] [Xray] Rejected | {} | Core could not start for this candidate",
                    config_label(&batch_entries[0].0)
                );
                if !tail.is_empty()
                    && !tail.contains(
                        "The feature HTTP transport (without header padding, etc.) has been removed"
                    )
                {
                    crate::emit_log_if!(!crate::compact_logs_enabled();"[INFO] [Xray] Core log | {tail}");
                }
            }

            if core_failures >= MAX_CORE_FAILURES_PER_VALIDATION {
                println!(
                    "[WARN] [Xray] Core failure budget exhausted | Failures: {} | Batch configs: {} | State: {} | Diagnostic: {}",
                    core_failures,
                    batch_entries.len(),
                    failure_state,
                    xray_log_diagnostic(&log_path)
                );
                let _ = fs::remove_dir_all(&work);
                break;
            }

            let _ = fs::remove_dir_all(&work);
            continue;
        }

        let mut active = Vec::with_capacity(batch_entries.len());
        for (index, (config, _)) in batch_entries.iter().enumerate() {
            let client = match client_for_port(local_ports[index], timeout_seconds, false) {
                Ok(client) => client,
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = fs::remove_dir_all(&work);
                    return Err(error);
                }
            };

            active.push((config.clone(), local_ports[index], client));
        }

        let mut successes = HashMap::<String, usize>::new();
        let mut attempts = HashMap::<String, usize>::new();
        let mut latencies = HashMap::<String, Vec<f64>>::new();
        let mut throughputs = HashMap::<String, Vec<f64>>::new();

        for _ in 0..STABILITY_ATTEMPTS {
            if active.is_empty() {
                break;
            }

            let results = stream::iter(active.clone())
                .map(|(config, port, client)| {
                    let target = target.clone();
                    async move {
                        let result = functional_attempt(&client, &target).await;
                        (config, port, result)
                    }
                })
                .buffer_unordered(workers.max(1))
                .collect::<Vec<_>>()
                .await;

            let core_status = child.try_wait().map_err(|error| error.to_string())?;
            if core_status.is_some() {
                let failure_state = core_status
                    .as_ref()
                    .map(|status| {
                        format!(
                            "process exited during probing (success={}, code={:?})",
                            status.success(),
                            status.code()
                        )
                    })
                    .unwrap_or_else(|| "process exited during probing".to_string());
                core_failures += 1;
                if batch_entries.len() > 1 && core_failures < MAX_CORE_FAILURES_PER_VALIDATION {
                    let mid = batch_entries.len() / 2;
                    pending_batches.push(batch_entries[..mid].to_vec());
                    pending_batches.push(batch_entries[mid..].to_vec());
                } else {
                    crate::emit_log_if!(!crate::compact_logs_enabled();
                        "[WARN] [Xray] Core exited | {}",
                        config_label(&batch_entries[0].0)
                    );
                }
                if core_failures >= MAX_CORE_FAILURES_PER_VALIDATION {
                    println!(
                        "[WARN] [Xray] Core failure budget exhausted | Failures: {} | Batch configs: {} | State: {} | Diagnostic: {}",
                    core_failures,
                    batch_entries.len(),
                    failure_state,
                    xray_log_diagnostic(&log_path)
                    );
                    let _ = fs::remove_dir_all(&work);
                    break;
                }
                let _ = fs::remove_dir_all(&work);
                continue;
            }

            for (config, _, result) in results {
                *attempts.entry(config.clone()).or_insert(0) += 1;
                match result {
                    Ok(sample) => {
                        *successes.entry(config.clone()).or_insert(0) += 1;
                        latencies
                            .entry(config.clone())
                            .or_default()
                            .push(sample.latency_ms);
                        if is_throughput_target(target.as_str()) && sample.latency_ms > 0.0 {
                            throughputs
                                .entry(config)
                                .or_default()
                                .push(sample.bytes as f64 * 8.0 / sample.latency_ms);
                        }
                    }
                    Err(
                        ProbeError::Failed(_)
                        | ProbeError::FailedWithBytes { .. }
                        | ProbeError::RateLimited
                        | ProbeError::TargetCoolingDown,
                    ) => {}
                }
            }
        }

        for (config, _) in &batch_entries {
            let values = latencies.get(config).cloned().unwrap_or_default();
            let wins = successes.get(config).copied().unwrap_or(0);

            if wins >= MIN_SUCCESSFUL_ATTEMPTS
                && !values.is_empty()
                && values.iter().copied().fold(0.0, f64::max) <= MAX_LATENCY_MS
            {
                let mut values = values;
                values.sort_by(f64::total_cmp);
                let median = if values.len() % 2 == 1 {
                    values[values.len() / 2]
                } else {
                    let right = values.len() / 2;
                    (values[right - 1] + values[right]) / 2.0
                };

                combined.insert(
                    config.clone(),
                    ProxyMetrics {
                        successes: wins,
                        attempts: attempts.get(config).copied().unwrap_or(0),
                        median_ms: median,
                        min_ms: values[0],
                        jitter_ms: latency_jitter(&values),
                        throughput_kbps: throughput_kbps(
                            throughputs.get(config).map(Vec::as_slice).unwrap_or(&[]),
                        ),
                        successful_targets: vec![target.as_str().to_string()],
                    },
                );
            }
        }

        let _ = child.kill();
        let _ = child.wait();
        let _ = fs::remove_dir_all(&work);
    }

    Ok(combined)
}

pub(crate) fn adaptive_batch_size(requested: usize, total: usize, workers: usize) -> usize {
    if total == 0 {
        return 1;
    }

    let worker_scaled = workers
        .max(1)
        .saturating_mul(64)
        .clamp(MIN_ADAPTIVE_BATCH_SIZE, MAX_ADAPTIVE_BATCH_SIZE);

    requested.max(1).min(worker_scaled).min(total).max(1)
}

fn target_origin_pool_identity(targets: &HashSet<String>) -> Option<[u8; 32]> {
    if targets.is_empty() {
        return None;
    }
    let mut sorted = targets.iter().collect::<Vec<_>>();
    sorted.sort_unstable();
    let mut hasher = Blake2b::<U32>::new();
    for target in sorted {
        hasher.update((target.len() as u64).to_be_bytes());
        hasher.update(target.as_bytes());
    }
    let digest = hasher.finalize();
    let mut identity = [0u8; 32];
    identity.copy_from_slice(digest.as_slice());
    Some(identity)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TargetHealthEvidence {
    pub health: TargetHealth,
    pub target_count: usize,
    pub target_success_count: usize,
    pub unavailable_count: usize,
    pub unknown_count: usize,
    pub rate_limited_count: usize,
    pub target_identity: Option<[u8; 32]>,
}

impl TargetHealthEvidence {
    fn from_counts(
        target_count: usize,
        target_success_count: usize,
        unavailable_count: usize,
        unknown_count: usize,
        rate_limited_count: usize,
        target_identity: Option<[u8; 32]>,
    ) -> Self {
        let health = if target_count >= MIN_INDEPENDENT_TARGETS
            && target_success_count >= MIN_INDEPENDENT_TARGETS
        {
            TargetHealth::Healthy
        } else if target_count > 0 && unavailable_count == target_count && unknown_count == 0 {
            TargetHealth::Unavailable
        } else {
            TargetHealth::Unknown
        };
        Self {
            health,
            target_count,
            target_success_count,
            unavailable_count,
            unknown_count,
            rate_limited_count,
            target_identity,
        }
    }
}

pub fn target_unavailability_failure_category(
    evidence: &TargetHealthEvidence,
) -> crate::observation_v2::FailureCategory {
    if evidence.unavailable_count > 0 && evidence.rate_limited_count == evidence.unavailable_count {
        crate::observation_v2::FailureCategory::TargetRateLimited
    } else {
        crate::observation_v2::FailureCategory::TargetUnavailable
    }
}

pub async fn inspect_target_health(targets: &[&str]) -> TargetHealthEvidence {
    let mut urls = Vec::new();
    let mut seen_origins = HashSet::new();
    let mut target_count = 0usize;
    let mut unknown_count = 0usize;

    for target in targets {
        let target = target.trim();
        if target.is_empty() {
            continue;
        }
        match Url::parse(target) {
            Ok(url) => {
                let Some(host) = url.host_str() else {
                    let invalid_key = format!("invalid:{target}");
                    if seen_origins.insert(invalid_key) {
                        target_count = target_count.saturating_add(1);
                        unknown_count = unknown_count.saturating_add(1);
                    }
                    continue;
                };
                let port = url
                    .port_or_known_default()
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "unknown".to_string());
                let origin_key = format!(
                    "origin:{}://{}:{port}",
                    url.scheme(),
                    host.to_ascii_lowercase()
                );
                if !seen_origins.insert(origin_key) {
                    continue;
                }
                target_count = target_count.saturating_add(1);
                urls.push(url);
            }
            Err(_) => {
                let invalid_key = format!("invalid:{target}");
                if seen_origins.insert(invalid_key) {
                    target_count = target_count.saturating_add(1);
                    unknown_count = unknown_count.saturating_add(1);
                }
            }
        }
    }

    let target_identity = target_origin_pool_identity(&seen_origins);
    if target_count == 0 {
        return TargetHealthEvidence::from_counts(0, 0, 0, 0, 0, None);
    }

    let client = match Client::builder()
        .timeout(TARGET_HEALTH_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("ProxyRift-TargetHealth/1.0")
        .build()
    {
        Ok(client) => client,
        Err(_) => {
            return TargetHealthEvidence::from_counts(
                target_count,
                0,
                0,
                target_count,
                0,
                target_identity,
            );
        }
    };

    let results = stream::iter(urls)
        .map(|target| {
            let client = client.clone();
            async move {
                match client
                    .get(target.as_str())
                    .header(reqwest::header::RANGE, "bytes=0-0")
                    .send()
                    .await
                {
                    Ok(response) => {
                        let status = response.status().as_u16();
                        if target_status_is_healthy(status) {
                            (true, false, false)
                        } else {
                            (false, true, status == 429)
                        }
                    }
                    Err(_) => (false, false, false),
                }
            }
        })
        .buffer_unordered(8)
        .collect::<Vec<_>>()
        .await;

    let mut target_success_count = 0usize;
    let mut unavailable_count = 0usize;
    let mut rate_limited_count = 0usize;
    for (healthy, unavailable, rate_limited) in results {
        if healthy {
            target_success_count = target_success_count.saturating_add(1);
        } else if unavailable {
            unavailable_count = unavailable_count.saturating_add(1);
        } else {
            unknown_count = unknown_count.saturating_add(1);
        }
        if rate_limited {
            rate_limited_count = rate_limited_count.saturating_add(1);
        }
    }

    TargetHealthEvidence::from_counts(
        target_count,
        target_success_count,
        unavailable_count,
        unknown_count,
        rate_limited_count,
        target_identity,
    )
}

fn target_status_is_healthy(status: u16) -> bool {
    (200..300).contains(&status) && status != 429
}

pub(crate) async fn healthy_targets(targets: &[Url], minimum: usize) -> Vec<Url> {
    if targets.is_empty() {
        return Vec::new();
    }

    let mut available = targets
        .iter()
        .filter(|target| !target_is_rate_limited(target.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    sort_targets_by_performance(&mut available);
    if !available.is_empty() && !crate::compact_logs_enabled() {
        let host_order = available
            .iter()
            .map(|target| {
                format!(
                    "{} [{}]",
                    target.host_str().unwrap_or(target.as_str()),
                    target_performance_diagnostics(target.as_str())
                )
            })
            .collect::<Vec<_>>()
            .join(" -> ");
        println!("[INFO] [Targets] Adaptive host order | {host_order}");
    }

    if available.is_empty() {
        return available;
    }

    if available.len() < minimum {
        crate::emit_log_if!(
            !crate::compact_logs_enabled();
            "[WARN] [Targets] Rate limits leave too few alternate hosts | Available: {} | Required: {}",
            available.len(),
            minimum
        );
        return available;
    }

    let client = match Client::builder()
        .timeout(TARGET_HEALTH_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("ProxyRift-TargetHealth/1.0")
        .build()
    {
        Ok(client) => client,
        Err(_) => return available,
    };

    let checks = stream::iter(available.iter().cloned())
        .map(|target| {
            let client = client.clone();
            async move {
                let healthy = match client.get(target.as_str()).send().await {
                    Ok(response) => {
                        let status = response.status().as_u16();
                        if status == 429 {
                            record_target_rate_limit(target.as_str());
                        }
                        target_status_is_healthy(status)
                    }
                    Err(_) => false,
                };
                (target, healthy)
            }
        })
        .buffer_unordered(available.len().clamp(1, 8))
        .collect::<Vec<_>>()
        .await;

    let healthy = checks
        .into_iter()
        .filter_map(|(target, healthy)| healthy.then_some(target))
        .collect::<HashSet<_>>();

    if healthy.len() >= minimum {
        available
            .iter()
            .filter(|target| healthy.contains(*target))
            .cloned()
            .collect()
    } else {
        available
    }
}

pub async fn validate_candidates_with_targets(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    validate_candidates_targets_inner(
        binary,
        candidates,
        targets,
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(
            MAX_LATENCY_MS,
            STABILITY_ATTEMPTS,
            MIN_SUCCESSFUL_ATTEMPTS,
            MIN_SUCCESSFUL_TARGETS,
        ),
    )
    .await
}

pub async fn validate_candidates_with_target_once(
    binary: &str,
    candidates: &[String],
    target: &str,
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    max_latency_ms: f64,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    validate_candidates_targets_inner(
        binary,
        candidates,
        &[target],
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(max_latency_ms, 1, 1, 1),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn validate_candidates_with_target_once_detailed(
    binary: &str,
    candidates: &[String],
    target: &str,
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    max_latency_ms: f64,
) -> Result<HashMap<String, CandidateValidationEvidence>, String> {
    let mut evidence = HashMap::with_capacity(candidates.len());
    let metrics = validate_candidates_targets_inner_with_diagnostics(
        binary,
        candidates,
        &[target],
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(max_latency_ms, 1, 1, 1),
        Some(&mut evidence),
    )
    .await?;

    for (config, metrics) in metrics {
        let entry = evidence
            .entry(config)
            .or_insert(CandidateValidationEvidence {
                metrics: None,
                passed: false,
                failure_category: Some(FailureCategory::Unknown),
                attempts: metrics.attempts,
                successes: metrics.successes,
                bytes_transferred: 0,
                duration_ms: 0.0,
                reconnect_attempted: false,
                reconnect_metrics: None,
                reconnect_failure_category: None,
                reconnect_bytes_transferred: 0,
                reconnect_duration_ms: 0.0,
                probe_attempts: Vec::new(),
            });
        entry.metrics.get_or_insert_with(|| metrics.clone());
        entry.passed = true;
        entry.failure_category = None;
    }

    for config in candidates {
        evidence
            .entry(config.clone())
            .or_insert(CandidateValidationEvidence {
                metrics: None,
                passed: false,
                failure_category: Some(FailureCategory::Unknown),
                attempts: 0,
                successes: 0,
                bytes_transferred: 0,
                duration_ms: 0.0,
                reconnect_attempted: false,
                reconnect_metrics: None,
                reconnect_failure_category: None,
                reconnect_bytes_transferred: 0,
                reconnect_duration_ms: 0.0,
                probe_attempts: Vec::new(),
            });
    }

    Ok(evidence)
}

pub async fn validate_candidates_with_target_pool_once(
    binary: &str,
    candidates: &[String],
    target: &str,
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    max_latency_ms: f64,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    validate_candidates_targets_inner(
        binary,
        candidates,
        &[target],
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(max_latency_ms, 1, 1, 1).with_target_pool(),
    )
    .await
}

pub async fn validate_candidates_with_targets_once(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    max_latency_ms: f64,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    let minimum_targets = targets.len().max(1);
    validate_candidates_targets_inner(
        binary,
        candidates,
        targets,
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(max_latency_ms, 1, 1, minimum_targets),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn validate_candidates_with_targets_once_with_minimum_body(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    max_latency_ms: f64,
    minimum_body_bytes: usize,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    let minimum_targets = targets.len().max(1);
    validate_candidates_targets_inner(
        binary,
        candidates,
        targets,
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(max_latency_ms, 1, 1, minimum_targets)
            .with_minimum_body_bytes(minimum_body_bytes),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn validate_candidates_with_target_pool_once_with_minimum_body(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    max_latency_ms: f64,
    minimum_body_bytes: usize,
    minimum_successful_targets: usize,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    if minimum_successful_targets == 0 || minimum_successful_targets > targets.len() {
        return Err("target-pool minimum must be between 1 and the number of targets".to_string());
    }

    validate_candidates_targets_inner(
        binary,
        candidates,
        targets,
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(max_latency_ms, 1, 1, minimum_successful_targets)
            .with_minimum_body_bytes(minimum_body_bytes)
            .with_target_pool(),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn validate_candidates_with_ordered_target_pool_once_with_minimum_body(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    max_latency_ms: f64,
    minimum_body_bytes: usize,
    minimum_successful_targets: usize,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    if minimum_successful_targets == 0 || minimum_successful_targets > targets.len() {
        return Err("target-pool minimum must be between 1 and the number of targets".to_string());
    }

    validate_candidates_targets_inner(
        binary,
        candidates,
        targets,
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(max_latency_ms, 1, 1, minimum_successful_targets)
            .with_minimum_body_bytes(minimum_body_bytes)
            .with_ordered_target_pool(),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn validate_candidates_with_ordered_target_pool_once_with_minimum_body_detailed(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    max_latency_ms: f64,
    minimum_body_bytes: usize,
    minimum_successful_targets: usize,
) -> Result<HashMap<String, CandidateValidationEvidence>, String> {
    if minimum_successful_targets == 0 || minimum_successful_targets > targets.len() {
        return Err("target-pool minimum must be between 1 and the number of targets".to_string());
    }

    let mut evidence = HashMap::with_capacity(candidates.len());
    let metrics = validate_candidates_targets_inner_with_diagnostics(
        binary,
        candidates,
        targets,
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(max_latency_ms, 1, 1, minimum_successful_targets)
            .with_minimum_body_bytes(minimum_body_bytes)
            .with_ordered_target_pool(),
        Some(&mut evidence),
    )
    .await?;

    for (config, metrics) in metrics {
        let entry = evidence
            .entry(config)
            .or_insert(CandidateValidationEvidence {
                metrics: None,
                passed: false,
                failure_category: Some(FailureCategory::Unknown),
                attempts: metrics.attempts,
                successes: metrics.successes,
                bytes_transferred: 0,
                duration_ms: 0.0,
                reconnect_attempted: false,
                reconnect_metrics: None,
                reconnect_failure_category: None,
                reconnect_bytes_transferred: 0,
                reconnect_duration_ms: 0.0,
                probe_attempts: Vec::new(),
            });
        entry.metrics.get_or_insert_with(|| metrics.clone());
        entry.passed = true;
        entry.failure_category = None;
    }

    for config in candidates {
        evidence
            .entry(config.clone())
            .or_insert(CandidateValidationEvidence {
                metrics: None,
                passed: false,
                failure_category: Some(FailureCategory::Unknown),
                attempts: 0,
                successes: 0,
                bytes_transferred: 0,
                duration_ms: 0.0,
                reconnect_attempted: false,
                reconnect_metrics: None,
                reconnect_failure_category: None,
                reconnect_bytes_transferred: 0,
                reconnect_duration_ms: 0.0,
                probe_attempts: Vec::new(),
            });
    }

    Ok(evidence)
}

#[allow(clippy::too_many_arguments)]
pub async fn validate_candidates_with_targets_once_with_sustained_stream(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    max_latency_ms: f64,
    segments: usize,
    minimum_body_bytes: usize,
    max_idle_gap: Duration,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    let minimum_targets = targets.len().max(1);
    validate_candidates_targets_inner(
        binary,
        candidates,
        targets,
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(max_latency_ms, 1, 1, minimum_targets).with_sustained_stream(
            segments,
            minimum_body_bytes,
            max_idle_gap,
        ),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn validate_candidates_with_target_pool_once_with_sustained_stream(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    max_latency_ms: f64,
    segments: usize,
    minimum_body_bytes: usize,
    max_idle_gap: Duration,
    minimum_successful_targets: usize,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    if minimum_successful_targets == 0 || minimum_successful_targets > targets.len() {
        return Err("target-pool minimum must be between 1 and the number of targets".to_string());
    }

    validate_candidates_targets_inner(
        binary,
        candidates,
        targets,
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(max_latency_ms, 1, 1, minimum_successful_targets)
            .with_sustained_stream(segments, minimum_body_bytes, max_idle_gap)
            .with_target_pool(),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn validate_candidates_with_target_pool_once_with_sustained_stream_detailed(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    max_latency_ms: f64,
    segments: usize,
    minimum_body_bytes: usize,
    max_idle_gap: Duration,
    minimum_successful_targets: usize,
) -> Result<HashMap<String, CandidateValidationEvidence>, String> {
    if minimum_successful_targets == 0 || minimum_successful_targets > targets.len() {
        return Err("target-pool minimum must be between 1 and the number of targets".to_string());
    }

    let mut evidence = HashMap::with_capacity(candidates.len());
    let metrics = validate_candidates_targets_inner_with_diagnostics(
        binary,
        candidates,
        targets,
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(max_latency_ms, 1, 1, minimum_successful_targets)
            .with_sustained_stream(segments, minimum_body_bytes, max_idle_gap)
            .with_target_pool(),
        Some(&mut evidence),
    )
    .await?;

    for (config, metrics) in metrics {
        let entry = evidence
            .entry(config)
            .or_insert(CandidateValidationEvidence {
                metrics: None,
                passed: false,
                failure_category: Some(FailureCategory::Unknown),
                attempts: metrics.attempts,
                successes: metrics.successes,
                bytes_transferred: 0,
                duration_ms: 0.0,
                reconnect_attempted: false,
                reconnect_metrics: None,
                reconnect_failure_category: None,
                reconnect_bytes_transferred: 0,
                reconnect_duration_ms: 0.0,
                probe_attempts: Vec::new(),
            });
        entry.metrics.get_or_insert_with(|| metrics.clone());
        entry.passed = true;
        entry.failure_category = None;
    }

    for config in candidates {
        evidence
            .entry(config.clone())
            .or_insert(CandidateValidationEvidence {
                metrics: None,
                passed: false,
                failure_category: Some(FailureCategory::Unknown),
                attempts: 0,
                successes: 0,
                bytes_transferred: 0,
                duration_ms: 0.0,
                reconnect_attempted: false,
                reconnect_metrics: None,
                reconnect_failure_category: None,
                reconnect_bytes_transferred: 0,
                reconnect_duration_ms: 0.0,
                probe_attempts: Vec::new(),
            });
    }

    Ok(evidence)
}

pub async fn validate_candidates_with_targets_strict(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    validate_candidates_targets_inner(
        binary,
        candidates,
        targets,
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(
            MAX_LATENCY_MS,
            STRICT_STABILITY_ATTEMPTS,
            STRICT_MIN_SUCCESSFUL_ATTEMPTS,
            STRICT_MIN_SUCCESSFUL_TARGETS,
        ),
    )
    .await
}

pub async fn validate_candidates_with_targets_strict_detailed(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
) -> Result<HashMap<String, CandidateValidationEvidence>, String> {
    let mut evidence = HashMap::new();
    let metrics = validate_candidates_targets_inner_with_diagnostics(
        binary,
        candidates,
        targets,
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::new(
            MAX_LATENCY_MS,
            STRICT_STABILITY_ATTEMPTS,
            STRICT_MIN_SUCCESSFUL_ATTEMPTS,
            STRICT_MIN_SUCCESSFUL_TARGETS,
        ),
        Some(&mut evidence),
    )
    .await?;

    for (config, metrics) in metrics {
        let entry = evidence
            .entry(config)
            .or_insert(CandidateValidationEvidence {
                metrics: None,
                passed: false,
                failure_category: Some(FailureCategory::Unknown),
                attempts: metrics.attempts,
                successes: metrics.successes,
                bytes_transferred: 0,
                duration_ms: 0.0,
                reconnect_attempted: false,
                reconnect_metrics: None,
                reconnect_failure_category: None,
                reconnect_bytes_transferred: 0,
                reconnect_duration_ms: 0.0,
                probe_attempts: Vec::new(),
            });
        entry.metrics.get_or_insert_with(|| metrics.clone());
        entry.passed = true;
        entry.failure_category = None;
    }

    for config in candidates {
        evidence
            .entry(config.clone())
            .or_insert(CandidateValidationEvidence {
                metrics: None,
                passed: false,
                failure_category: Some(FailureCategory::Unknown),
                attempts: 0,
                successes: 0,
                bytes_transferred: 0,
                duration_ms: 0.0,
                reconnect_attempted: false,
                reconnect_metrics: None,
                reconnect_failure_category: None,
                reconnect_bytes_transferred: 0,
                reconnect_duration_ms: 0.0,
                probe_attempts: Vec::new(),
            });
    }

    Ok(evidence)
}

pub async fn validate_candidates_with_consumer_targets(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    max_latency_ms: f64,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    validate_candidates_targets_inner(
        binary,
        candidates,
        targets,
        workers,
        batch_size,
        timeout_seconds,
        ValidationPolicy::consumer(max_latency_ms),
    )
    .await
}

pub async fn validate_candidates(
    binary: &str,
    candidates: &[String],
    target: &str,
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    validate_candidates_inner(
        binary,
        candidates,
        target,
        workers,
        batch_size,
        timeout_seconds,
    )
    .await
}

async fn validate_candidates_targets_inner(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    policy: ValidationPolicy,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    validate_candidates_targets_inner_with_diagnostics(
        binary,
        candidates,
        targets,
        workers,
        batch_size,
        timeout_seconds,
        policy,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn validate_candidates_targets_inner_with_diagnostics(
    binary: &str,
    candidates: &[String],
    targets: &[&str],
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
    policy: ValidationPolicy,
    mut diagnostics: Option<&mut HashMap<String, CandidateValidationEvidence>>,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    let mut seen_targets = HashSet::new();
    let mut targets = targets
        .iter()
        .map(|target| Url::parse(target).map_err(|error| error.to_string()))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|target| seen_targets.insert(target.as_str().to_string()))
        .collect::<Vec<_>>();

    if targets.len() < policy.min_successful_targets {
        return Err(format!(
            "Light validation requires at least {} targets",
            policy.min_successful_targets
        ));
    }

    let original_target_count = targets.len();
    if !policy.preserve_target_order {
        targets = healthy_targets(&targets, policy.min_successful_targets).await;
    }
    if !policy.preserve_target_order
        && targets.len() != original_target_count
        && should_log_target_health_summary(targets.len(), original_target_count)
    {
        println!(
            "[INFO] [Targets] Health/Circuit Breaker | {}/{} Usable",
            targets.len(),
            original_target_count
        );
    }
    if targets.len() < policy.min_successful_targets {
        crate::emit_log_if!(
            !crate::compact_logs_enabled();
            "[WARN] [Targets] Not enough non-throttled targets | Available: {} | Required: {} | Skipping this batch",
            targets.len(),
            policy.min_successful_targets
        );
        return Ok(HashMap::new());
    }

    let (parsed, mut rejected) = unique_parsed(candidates);
    let (parsed, mut compatibility_rejected) = xray_compatibility_filter(parsed);
    rejected.append(&mut compatibility_rejected);
    if let Some(evidence) = diagnostics.as_deref_mut() {
        for (config, reason) in &rejected {
            let category = if reason.to_ascii_lowercase().contains("unsupported") {
                FailureCategory::UnsupportedProtocol
            } else {
                FailureCategory::MalformedConfig
            };
            evidence.insert(
                config.clone(),
                CandidateValidationEvidence {
                    metrics: None,
                    passed: false,
                    failure_category: Some(category),
                    attempts: 0,
                    successes: 0,
                    bytes_transferred: 0,
                    duration_ms: 0.0,
                    reconnect_attempted: false,
                    reconnect_metrics: None,
                    reconnect_failure_category: None,
                    reconnect_bytes_transferred: 0,
                    reconnect_duration_ms: 0.0,
                    probe_attempts: Vec::new(),
                },
            );
        }
    }

    crate::emit_log_if!(!crate::compact_logs_enabled();
        "[INFO] [Xray] Input | {} Configs | Accepted: {} | Rejected: {}",
        candidates.len(),
        parsed.len(),
        rejected.len()
    );

    for (config, reason) in rejected.iter().take(8) {
        crate::emit_log_if!(!crate::compact_logs_enabled();
            "[INFO] [Xray] Rejected | {} | {reason}",
            config_label(config)
        );
    }

    if !rejected.is_empty() {
        let mut counts = HashMap::<String, usize>::new();
        for (config, _) in &rejected {
            *counts.entry(scheme_of(clean(config))).or_insert(0) += 1;
        }
        crate::emit_log_if!(
            !crate::compact_logs_enabled();
            "[INFO] [Xray] Rejected by scheme | {:?}",
            counts
        );
    }

    if parsed.is_empty() {
        return Ok(HashMap::new());
    }

    let batch_size = adaptive_batch_size(batch_size, parsed.len(), workers);
    let total_batches = parsed.len().div_ceil(batch_size);
    let mut metadata = HashMap::new();
    let mut xray_cache = XrayEndpointCache::new();

    for (index, batch) in parsed.chunks(batch_size).enumerate() {
        let batch_metadata = check_batch_targets(
            binary,
            batch,
            &targets,
            workers.max(1),
            timeout_seconds,
            policy,
            &mut xray_cache,
            diagnostics.as_deref_mut(),
        )
        .await?;

        crate::emit_log_if!(!crate::compact_logs_enabled();
            "[INFO] [Xray] Batch {}/{} | {} Tested | {} Verified | Requirement: {}/{} | Destinations: {}",
            index + 1,
            total_batches,
            batch.len(),
            batch_metadata.len(),
            policy.min_successful_attempts,
            policy.stability_attempts,
            policy.min_successful_targets
        );

        metadata.extend(batch_metadata);
    }

    crate::emit_log_if!(!crate::compact_logs_enabled();
        "[INFO] [Xray] Complete | {}/{} Verified | Targets: {} | Requirement: {}/{} | Destinations: {}",
        metadata.len(),
        candidates.len(),
        targets.len(),
        policy.min_successful_attempts,
        policy.stability_attempts,
        policy.min_successful_targets
    );

    Ok(metadata)
}

#[allow(clippy::too_many_arguments)]
async fn check_batch_targets(
    binary: &str,
    entries: &[(String, Value)],
    targets: &[Url],
    workers: usize,
    timeout_seconds: f64,
    policy: ValidationPolicy,
    xray_cache: &mut XrayEndpointCache,
    mut diagnostics: Option<&mut HashMap<String, CandidateValidationEvidence>>,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    if entries.is_empty() || targets.is_empty() {
        return Ok(HashMap::new());
    }

    let mut pending_batches = vec![entries.to_vec()];
    let mut combined = HashMap::new();
    let mut core_failures = 0usize;

    while let Some(batch_entries) = pending_batches.pop() {
        let batch_entries = pin_xray_entries(&batch_entries, xray_cache).await;
        if batch_entries.is_empty() {
            continue;
        }

        let split_batches = split_hysteria2_endpoint_conflicts(&batch_entries);
        if split_batches.len() > 1 {
            for split in split_batches.into_iter().rev() {
                pending_batches.push(split);
            }
            continue;
        }

        let batch_entries = split_batches
            .into_iter()
            .next()
            .expect("split helper always returns at least one batch");

        let work = make_temp_dir()?;
        let config_path = work.join("xray.json");
        let log_path = work.join("xray.log");
        let (config, local_ports) = match xray_config(&batch_entries) {
            Ok(value) => value,
            Err(error) => {
                let _ = fs::remove_dir_all(&work);
                return Err(error);
            }
        };

        if let Err(error) = serde_json::to_vec(&config)
            .map_err(|error| error.to_string())
            .and_then(|bytes| fs::write(&config_path, bytes).map_err(|error| error.to_string()))
        {
            let _ = fs::remove_dir_all(&work);
            return Err(error);
        }

        let mut child = match start_xray(binary, &config_path, &log_path) {
            Ok(child) => child,
            Err(error) => {
                let _ = fs::remove_dir_all(&work);
                return Err(error);
            }
        };

        if !ports_ready(&mut child, &local_ports).await {
            let failure_state = match child.try_wait().ok().flatten() {
                Some(status) => format!(
                    "process exited before listeners were ready (success={}, code={:?})",
                    status.success(),
                    status.code()
                ),
                None => format!(
                    "listeners were not ready within {}s",
                    CORE_START_TIMEOUT.as_secs()
                ),
            };
            core_failures += 1;
            let _ = child.kill();
            let _ = child.wait();

            if batch_entries.len() > 1 && core_failures < MAX_CORE_FAILURES_PER_VALIDATION {
                let mid = batch_entries.len() / 2;
                pending_batches.push(batch_entries[..mid].to_vec());
                pending_batches.push(batch_entries[mid..].to_vec());
            } else {
                let tail = xray_log_diagnostic(&log_path);

                if let Some(evidence) = diagnostics.as_deref_mut() {
                    for (config, _) in &batch_entries {
                        evidence
                            .entry(config.clone())
                            .or_insert(CandidateValidationEvidence {
                                metrics: None,
                                passed: false,
                                failure_category: Some(FailureCategory::CoreUnavailable),
                                attempts: 0,
                                successes: 0,
                                bytes_transferred: 0,
                                duration_ms: 0.0,
                                reconnect_attempted: false,
                                reconnect_metrics: None,
                                reconnect_failure_category: None,
                                reconnect_bytes_transferred: 0,
                                reconnect_duration_ms: 0.0,
                                probe_attempts: Vec::new(),
                            });
                    }
                }
                crate::emit_log_if!(!crate::compact_logs_enabled();
                    "[INFO] [Xray] Rejected | {} | Core could not start for this candidate",
                    config_label(&batch_entries[0].0)
                );
                if !tail.is_empty() {
                    crate::emit_log_if!(!crate::compact_logs_enabled();"[INFO] [Xray] Core log | {tail}");
                } else {
                    crate::emit_log_if!(!crate::compact_logs_enabled();"[INFO] [Xray] Core log | No diagnostic output captured");
                }
            }

            if core_failures >= MAX_CORE_FAILURES_PER_VALIDATION {
                println!(
                    "[WARN] [Xray] Core failure budget exhausted | Failures: {} | Batch configs: {} | State: {} | Diagnostic: {}",
                    core_failures,
                    batch_entries.len(),
                    failure_state,
                    xray_log_diagnostic(&log_path)
                );
                let _ = fs::remove_dir_all(&work);
                break;
            }
            let _ = fs::remove_dir_all(&work);
            continue;
        }

        let mut clients = Vec::with_capacity(batch_entries.len());
        for (index, _) in batch_entries.iter().enumerate() {
            match client_for_port(local_ports[index], timeout_seconds, true) {
                Ok(client) => clients.push(client),
                Err(error) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = fs::remove_dir_all(&work);
                    return Err(error);
                }
            }
        }

        if policy.target_pool_mode {
            let candidate_configs = batch_entries
                .iter()
                .map(|(config, _)| config.clone())
                .collect::<Vec<_>>();
            let pooled = if let Some(evidence) = diagnostics.as_deref_mut() {
                validate_clients_with_target_pool_detailed(
                    &clients,
                    targets,
                    workers,
                    policy,
                    &candidate_configs,
                    evidence,
                )
                .await
            } else {
                validate_clients_with_target_pool(&clients, targets, workers, policy).await
            };

            let core_status = child.try_wait().ok().flatten();
            if core_status.is_some() {
                let failure_state = core_status
                    .as_ref()
                    .map(|status| {
                        format!(
                            "process exited during pooled validation (success={}, code={:?})",
                            status.success(),
                            status.code()
                        )
                    })
                    .unwrap_or_else(|| "process exited during pooled validation".to_string());
                core_failures += 1;
                if batch_entries.len() > 1 && core_failures < MAX_CORE_FAILURES_PER_VALIDATION {
                    let mid = batch_entries.len() / 2;
                    pending_batches.push(batch_entries[..mid].to_vec());
                    pending_batches.push(batch_entries[mid..].to_vec());
                } else {
                    crate::emit_log_if!(!crate::compact_logs_enabled();
                        "[WARN] [Xray] Core exited during pooled validation | {}",
                        config_label(&batch_entries[0].0)
                    );
                }

                let _ = child.kill();
                let _ = child.wait();
                if core_failures >= MAX_CORE_FAILURES_PER_VALIDATION {
                    println!(
                        "[WARN] [Xray] Core failure budget exhausted | Failures: {} | Batch configs: {} | State: {} | Diagnostic: {}",
                    core_failures,
                    batch_entries.len(),
                    failure_state,
                    xray_log_diagnostic(&log_path)
                    );
                    let _ = fs::remove_dir_all(&work);
                    break;
                }
                let _ = fs::remove_dir_all(&work);
                continue;
            }

            for (index, metrics) in pooled.into_iter().enumerate() {
                if let Some(metrics) = metrics {
                    combined.insert(batch_entries[index].0.clone(), metrics);
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_dir_all(&work);
            continue;
        }

        let count = batch_entries.len();
        let mut successes = vec![0usize; count];
        let mut attempts = vec![0usize; count];
        let mut late_streak = vec![0usize; count];
        let mut latencies = vec![Vec::<f64>::new(); count];
        let mut throughputs = vec![Vec::<f64>::new(); count];
        let mut bytes_transferred = vec![0u64; count];
        let mut secondary_attempt_totals = vec![0usize; count];
        let mut secondary_success_totals = vec![0usize; count];
        let mut failure_categories = vec![None::<FailureCategory>; count];
        let mut reconnect_attempted = vec![false; count];
        let mut reconnect_samples = vec![None::<ProbeSample>; count];
        let mut reconnect_failure_categories = vec![None::<FailureCategory>; count];
        let mut reconnect_bytes_transferred = vec![0u64; count];
        let mut reconnect_durations_ms = vec![0.0f64; count];
        let mut probe_attempts = vec![Vec::<ProbeAttemptEvidence>::new(); count];
        let candidate_started = vec![Instant::now(); count];
        let mut active = (0..count).collect::<Vec<_>>();

        for attempt in 0..policy.stability_attempts {
            if active.is_empty() {
                break;
            }

            let reconnect_attempt = policy.stability_attempts >= STRICT_STABILITY_ATTEMPTS
                && STRICT_RECONNECT_AFTER_ATTEMPTS.contains(&(attempt + 1));
            if reconnect_attempt {
                for &entry_index in &active {
                    reconnect_attempted[entry_index] = true;
                    let client =
                        match client_for_port(local_ports[entry_index], timeout_seconds, true) {
                            Ok(client) => client,
                            Err(error) => {
                                let _ = child.kill();
                                let _ = child.wait();
                                let _ = fs::remove_dir_all(&work);
                                return Err(error);
                            }
                        };
                    clients[entry_index] = client;
                }
            }

            let results = stream::iter(active.iter().copied())
                .map(|entry_index| {
                    let client = &clients[entry_index];
                    let target = targets[0].clone();
                    let target_identity = target.as_str().to_string();
                    async move {
                        let started = Instant::now();
                        let result =
                            probe_request_with_validation_policy(client, target, policy).await;
                        (
                            entry_index,
                            result,
                            started.elapsed().as_secs_f64() * 1000.0,
                            target_identity,
                        )
                    }
                })
                .buffer_unordered(workers.max(1))
                .collect::<Vec<_>>()
                .await;

            for (entry_index, result, request_duration_ms, target_identity) in results {
                attempts[entry_index] += 1;
                if reconnect_attempt {
                    reconnect_durations_ms[entry_index] = request_duration_ms;
                }
                match result {
                    Ok(sample) => {
                        probe_attempts[entry_index].push(ProbeAttemptEvidence {
                            attempt_index: u32::try_from(attempts[entry_index]).unwrap_or(u32::MAX),
                            target: target_identity,
                            reconnect: reconnect_attempt,
                            passed: true,
                            failure_category: None,
                            latency_ms: Some(sample.latency_ms),
                            bytes_transferred: sample.bytes as u64,
                            duration_ms: request_duration_ms,
                        });
                        successes[entry_index] += 1;
                        late_streak[entry_index] += 1;
                        latencies[entry_index].push(sample.latency_ms);
                        bytes_transferred[entry_index] =
                            bytes_transferred[entry_index].saturating_add(sample.bytes as u64);
                        if reconnect_attempt {
                            reconnect_samples[entry_index] = Some(sample);
                            reconnect_bytes_transferred[entry_index] = sample.bytes as u64;
                        }
                        if is_throughput_target(targets[0].as_str()) && sample.latency_ms > 0.0 {
                            throughputs[entry_index]
                                .push(sample.bytes as f64 * 8.0 / sample.latency_ms);
                        }
                    }
                    Err(ProbeError::FailedWithBytes {
                        category,
                        bytes_transferred: partial_bytes,
                    }) => {
                        probe_attempts[entry_index].push(ProbeAttemptEvidence {
                            attempt_index: u32::try_from(attempts[entry_index]).unwrap_or(u32::MAX),
                            target: target_identity,
                            reconnect: reconnect_attempt,
                            passed: false,
                            failure_category: Some(category),
                            latency_ms: None,
                            bytes_transferred: partial_bytes as u64,
                            duration_ms: request_duration_ms,
                        });
                        bytes_transferred[entry_index] =
                            bytes_transferred[entry_index].saturating_add(partial_bytes as u64);
                        if reconnect_attempt {
                            reconnect_bytes_transferred[entry_index] = partial_bytes as u64;
                            reconnect_failure_categories[entry_index].get_or_insert(category);
                        }
                        failure_categories[entry_index].get_or_insert(category);
                        late_streak[entry_index] = 0;
                    }
                    Err(ProbeError::Failed(category)) => {
                        probe_attempts[entry_index].push(ProbeAttemptEvidence {
                            attempt_index: u32::try_from(attempts[entry_index]).unwrap_or(u32::MAX),
                            target: target_identity,
                            reconnect: reconnect_attempt,
                            passed: false,
                            failure_category: Some(category),
                            latency_ms: None,
                            bytes_transferred: 0,
                            duration_ms: request_duration_ms,
                        });
                        failure_categories[entry_index].get_or_insert(category);
                        if reconnect_attempt {
                            reconnect_failure_categories[entry_index].get_or_insert(category);
                        }
                        late_streak[entry_index] = 0;
                    }
                    Err(ProbeError::RateLimited) => {
                        probe_attempts[entry_index].push(ProbeAttemptEvidence {
                            attempt_index: u32::try_from(attempts[entry_index]).unwrap_or(u32::MAX),
                            target: target_identity,
                            reconnect: reconnect_attempt,
                            passed: false,
                            failure_category: Some(FailureCategory::TargetRateLimited),
                            latency_ms: None,
                            bytes_transferred: 0,
                            duration_ms: request_duration_ms,
                        });
                        failure_categories[entry_index]
                            .get_or_insert(FailureCategory::TargetRateLimited);
                        if reconnect_attempt {
                            reconnect_failure_categories[entry_index]
                                .get_or_insert(FailureCategory::TargetRateLimited);
                        }
                        late_streak[entry_index] = 0;
                    }
                    Err(ProbeError::TargetCoolingDown) => {
                        probe_attempts[entry_index].push(ProbeAttemptEvidence {
                            attempt_index: u32::try_from(attempts[entry_index]).unwrap_or(u32::MAX),
                            target: target_identity,
                            reconnect: reconnect_attempt,
                            passed: false,
                            failure_category: Some(FailureCategory::TargetRateLimited),
                            latency_ms: None,
                            bytes_transferred: 0,
                            duration_ms: request_duration_ms,
                        });
                        failure_categories[entry_index]
                            .get_or_insert(FailureCategory::TargetRateLimited);
                        if reconnect_attempt {
                            reconnect_failure_categories[entry_index]
                                .get_or_insert(FailureCategory::TargetRateLimited);
                        }
                        late_streak[entry_index] = 0;
                    }
                }
            }

            let remaining = policy.stability_attempts.saturating_sub(attempt + 1);
            if remaining == 0 {
                active.clear();
            } else {
                active.retain(|&entry_index| {
                    if policy.stability_attempts < STRICT_STABILITY_ATTEMPTS
                        && successes[entry_index] >= policy.min_successful_attempts
                    {
                        return false;
                    }

                    successes[entry_index] + remaining >= policy.min_successful_attempts
                        && (policy.stability_attempts < STRICT_STABILITY_ATTEMPTS
                            || late_streak[entry_index] + remaining >= STRICT_LATE_SUCCESS_STREAK)
                });
            }

            if !active.is_empty()
                && policy.stability_attempts >= STRICT_STABILITY_ATTEMPTS
                && attempt + 1 < policy.stability_attempts
            {
                sleep(STRICT_INTER_ATTEMPT_DELAY).await;
            }
        }

        let mut secondary_success = vec![false; count];
        let mut secondary_response_count = 0usize;
        if policy.min_successful_targets > 1 {
            for target in targets.iter().skip(1) {
                let mut secondary_attempts = vec![0usize; count];
                let mut secondary_successes = vec![0usize; count];

                for attempt in 0..policy.secondary_attempts {
                    let eligible = (0..count)
                        .filter(|&entry_index| {
                            !secondary_success[entry_index]
                                && secondary_attempts[entry_index] < policy.secondary_attempts
                                && successes[entry_index] >= policy.min_successful_attempts
                                && (policy.stability_attempts < STRICT_STABILITY_ATTEMPTS
                                    || late_streak[entry_index] >= STRICT_LATE_SUCCESS_STREAK)
                        })
                        .collect::<Vec<_>>();

                    if eligible.is_empty() {
                        break;
                    }

                    let results = stream::iter(eligible)
                        .map(|entry_index| {
                            let client = &clients[entry_index];
                            let target = target.clone();
                            let target_identity = target.as_str().to_string();
                            async move {
                                let started = Instant::now();
                                let result =
                                    probe_request_with_validation_policy(client, target, policy)
                                        .await;
                                (
                                    entry_index,
                                    result,
                                    started.elapsed().as_secs_f64() * 1000.0,
                                    target_identity,
                                )
                            }
                        })
                        .buffer_unordered(workers.max(1))
                        .collect::<Vec<_>>()
                        .await;

                    for (entry_index, result, request_duration_ms, target_identity) in results {
                        secondary_attempts[entry_index] += 1;
                        secondary_attempt_totals[entry_index] =
                            secondary_attempt_totals[entry_index].saturating_add(1);
                        let attempt_index = attempts[entry_index]
                            .saturating_add(secondary_attempt_totals[entry_index]);
                        match result {
                            Ok(sample) => {
                                probe_attempts[entry_index].push(ProbeAttemptEvidence {
                                    attempt_index: u32::try_from(attempt_index).unwrap_or(u32::MAX),
                                    target: target_identity,
                                    reconnect: false,
                                    passed: true,
                                    failure_category: None,
                                    latency_ms: Some(sample.latency_ms),
                                    bytes_transferred: sample.bytes as u64,
                                    duration_ms: request_duration_ms,
                                });
                                bytes_transferred[entry_index] = bytes_transferred[entry_index]
                                    .saturating_add(sample.bytes as u64);
                                if sample.latency_ms <= policy.max_latency_ms {
                                    secondary_successes[entry_index] += 1;
                                    secondary_success_totals[entry_index] =
                                        secondary_success_totals[entry_index].saturating_add(1);
                                }
                                if is_throughput_target(target.as_str()) && sample.latency_ms > 0.0
                                {
                                    throughputs[entry_index]
                                        .push(sample.bytes as f64 * 8.0 / sample.latency_ms);
                                }
                            }
                            Err(ProbeError::FailedWithBytes {
                                category,
                                bytes_transferred: partial_bytes,
                            }) => {
                                probe_attempts[entry_index].push(ProbeAttemptEvidence {
                                    attempt_index: u32::try_from(attempt_index).unwrap_or(u32::MAX),
                                    target: target_identity,
                                    reconnect: false,
                                    passed: false,
                                    failure_category: Some(category),
                                    latency_ms: None,
                                    bytes_transferred: partial_bytes as u64,
                                    duration_ms: request_duration_ms,
                                });
                                bytes_transferred[entry_index] = bytes_transferred[entry_index]
                                    .saturating_add(partial_bytes as u64);
                                failure_categories[entry_index].get_or_insert(category);
                            }
                            Err(ProbeError::Failed(category)) => {
                                probe_attempts[entry_index].push(ProbeAttemptEvidence {
                                    attempt_index: u32::try_from(attempt_index).unwrap_or(u32::MAX),
                                    target: target_identity,
                                    reconnect: false,
                                    passed: false,
                                    failure_category: Some(category),
                                    latency_ms: None,
                                    bytes_transferred: 0,
                                    duration_ms: request_duration_ms,
                                });
                                failure_categories[entry_index].get_or_insert(category);
                            }
                            Err(ProbeError::RateLimited | ProbeError::TargetCoolingDown) => {
                                probe_attempts[entry_index].push(ProbeAttemptEvidence {
                                    attempt_index: u32::try_from(attempt_index).unwrap_or(u32::MAX),
                                    target: target_identity,
                                    reconnect: false,
                                    passed: false,
                                    failure_category: Some(FailureCategory::TargetRateLimited),
                                    latency_ms: None,
                                    bytes_transferred: 0,
                                    duration_ms: request_duration_ms,
                                });
                                failure_categories[entry_index]
                                    .get_or_insert(FailureCategory::TargetRateLimited);
                            }
                        }
                    }

                    if attempt + 1 < policy.secondary_attempts
                        && policy.stability_attempts >= STRICT_STABILITY_ATTEMPTS
                    {
                        sleep(STRICT_INTER_ATTEMPT_DELAY).await;
                    }
                }

                for entry_index in 0..count {
                    if secondary_successes[entry_index] >= policy.secondary_min_successful_attempts
                    {
                        secondary_success[entry_index] = true;
                    }
                }
                secondary_response_count = secondary_successes
                    .iter()
                    .filter(|&&count| count > 0)
                    .count();
            }
        }

        if let Some(minimum) = policy.minimum_body_bytes {
            let primary_successes = successes.iter().filter(|&&count| count > 0).count();
            let secondary_successes_count = secondary_response_count;
            if let (Some(segments), Some(max_idle_gap)) = (
                policy.sustained_stream_segments,
                policy.sustained_stream_max_idle,
            ) {
                crate::emit_log_if!(
                    !crate::compact_logs_enabled();
                    "[INFO] [Stream] Target 1 | {primary_successes}/{count} Responded | Segments: {segments} | Min body: {minimum} bytes | Max idle: {}ms",
                    max_idle_gap.as_millis()
                );
                crate::emit_log_if!(
                    !crate::compact_logs_enabled();
                    "[INFO] [Stream] Target 2 | {secondary_successes_count}/{count} Responded | Segments: {segments} | Min body: {minimum} bytes | Max idle: {}ms",
                    max_idle_gap.as_millis()
                );
            } else {
                crate::emit_log_if!(
                    !crate::compact_logs_enabled();
                    "[INFO] [Transfer] Target 1 | {primary_successes}/{count} Responded | Min body: {minimum} bytes"
                );
                crate::emit_log_if!(
                    !crate::compact_logs_enabled();
                    "[INFO] [Transfer] Target 2 | {secondary_successes_count}/{count} Responded | Min body: {minimum} bytes"
                );
            }
        }

        for index in 0..count {
            let target_count =
                usize::from(successes[index] > 0) + usize::from(secondary_success[index]);

            let passed = successes[index] >= policy.min_successful_attempts
                && target_count >= policy.min_successful_targets
                && (policy.stability_attempts < STRICT_STABILITY_ATTEMPTS
                    || late_streak[index] >= STRICT_LATE_SUCCESS_STREAK)
                && latencies[index].iter().copied().fold(0.0, f64::max) <= policy.max_latency_ms;

            let mut values = latencies[index].clone();
            values.sort_by(f64::total_cmp);
            let measurement_metrics = if values.is_empty() {
                None
            } else {
                let median = if values.len() % 2 == 1 {
                    values[values.len() / 2]
                } else {
                    let right = values.len() / 2;
                    (values[right - 1] + values[right]) / 2.0
                };
                let mut successful_targets = Vec::new();
                if successes[index] > 0 {
                    successful_targets.push(targets[0].as_str().to_string());
                }
                if secondary_success[index] && targets.len() > 1 {
                    successful_targets.push(targets[1].as_str().to_string());
                }
                Some(ProxyMetrics {
                    successes: successes[index].saturating_add(secondary_success_totals[index]),
                    attempts: attempts[index].saturating_add(secondary_attempt_totals[index]),
                    median_ms: median,
                    min_ms: values[0],
                    jitter_ms: latency_jitter(&values),
                    throughput_kbps: throughput_kbps(&throughputs[index]),
                    successful_targets,
                })
            };

            if passed {
                let mut values = std::mem::take(&mut latencies[index]);
                values.sort_by(f64::total_cmp);
                let median = if values.len() % 2 == 1 {
                    values[values.len() / 2]
                } else {
                    let right = values.len() / 2;
                    (values[right - 1] + values[right]) / 2.0
                };
                combined.insert(
                    batch_entries[index].0.clone(),
                    ProxyMetrics {
                        successes: successes[index],
                        attempts: attempts[index],
                        median_ms: median,
                        min_ms: values[0],
                        jitter_ms: latency_jitter(&values),
                        throughput_kbps: throughput_kbps(&throughputs[index]),
                        successful_targets: {
                            let mut passed_targets = Vec::new();
                            if successes[index] > 0 {
                                passed_targets.push(targets[0].as_str().to_string());
                            }
                            if secondary_success[index] && targets.len() > 1 {
                                passed_targets.push(targets[1].as_str().to_string());
                            }
                            passed_targets
                        },
                    },
                );
            }

            if let Some(evidence) = diagnostics.as_deref_mut() {
                let reconnect_metrics = reconnect_samples[index].map(|sample| ProxyMetrics {
                    successes: 1,
                    attempts: 1,
                    median_ms: sample.latency_ms,
                    min_ms: sample.latency_ms,
                    jitter_ms: 0.0,
                    throughput_kbps: if sample.latency_ms > 0.0 {
                        sample.bytes as f64 * 8.0 / sample.latency_ms
                    } else {
                        0.0
                    },
                    successful_targets: vec![targets[0].as_str().to_string()],
                });
                let total_attempts =
                    attempts[index].saturating_add(secondary_attempt_totals[index]);
                let total_successes =
                    successes[index].saturating_add(secondary_success_totals[index]);
                let failure_category = if passed {
                    None
                } else {
                    Some(failure_categories[index].unwrap_or(FailureCategory::Unknown))
                };
                evidence.insert(
                    batch_entries[index].0.clone(),
                    CandidateValidationEvidence {
                        metrics: measurement_metrics,
                        passed,
                        failure_category,
                        attempts: total_attempts,
                        successes: total_successes,
                        bytes_transferred: bytes_transferred[index],
                        duration_ms: candidate_started[index].elapsed().as_secs_f64() * 1000.0,
                        reconnect_attempted: reconnect_attempted[index],
                        reconnect_metrics,
                        reconnect_failure_category: reconnect_failure_categories[index],
                        reconnect_bytes_transferred: reconnect_bytes_transferred[index],
                        reconnect_duration_ms: reconnect_durations_ms[index],
                        probe_attempts: probe_attempts[index].clone(),
                    },
                );
            }
        }

        let _ = child.kill();
        let _ = child.wait();
        let _ = fs::remove_dir_all(&work);
    }

    Ok(combined)
}

async fn validate_candidates_inner(
    binary: &str,
    candidates: &[String],
    target: &str,
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
) -> Result<HashMap<String, ProxyMetrics>, String> {
    let (parsed, rejected) = unique_parsed(candidates);

    crate::emit_log_if!(!crate::compact_logs_enabled();
        "[INFO] [Xray] Input | {} Configs | Accepted: {} | Rejected: {}",
        candidates.len(),
        parsed.len(),
        rejected.len()
    );

    for (config, reason) in rejected.iter().take(8) {
        crate::emit_log_if!(!crate::compact_logs_enabled();
            "[INFO] [Xray] Rejected | {} | {reason}",
            config_label(config)
        );
    }

    if !rejected.is_empty() {
        let mut counts = HashMap::<String, usize>::new();
        for (config, _) in &rejected {
            *counts.entry(scheme_of(clean(config))).or_insert(0) += 1;
        }
        crate::emit_log_if!(
            !crate::compact_logs_enabled();
            "[INFO] [Xray] Rejected by scheme | {:?}",
            counts
        );
    }

    if parsed.is_empty() {
        return Ok(HashMap::new());
    }

    let target = Url::parse(target).map_err(|error| error.to_string())?;
    let batch_size = batch_size.max(1);
    let total_batches = parsed.len().div_ceil(batch_size);
    let mut metadata = HashMap::new();
    let mut xray_cache = XrayEndpointCache::new();

    for (index, batch) in parsed.chunks(batch_size).enumerate() {
        let batch_metadata = check_batch(
            binary,
            batch,
            &target,
            workers.max(1),
            timeout_seconds,
            &mut xray_cache,
        )
        .await?;

        crate::emit_log_if!(!crate::compact_logs_enabled();
            "[INFO] [Xray] Batch {}/{} | {} Tested | {} Verified | Requirement: {}/{}",
            index + 1,
            total_batches,
            batch.len(),
            batch_metadata.len(),
            MIN_SUCCESSFUL_ATTEMPTS,
            STABILITY_ATTEMPTS
        );

        metadata.extend(batch_metadata);
    }

    crate::emit_log_if!(!crate::compact_logs_enabled();
        "[INFO] [Xray] Complete | {}/{} Verified | Requirement: {}/{} | Latency ≤ {}ms",
        metadata.len(),
        candidates.len(),
        MIN_SUCCESSFUL_ATTEMPTS,
        STABILITY_ATTEMPTS,
        MAX_LATENCY_MS
    );

    Ok(metadata)
}

pub fn write_metadata(path: &str, metadata: &HashMap<String, ProxyMetrics>) -> Result<(), String> {
    let mut output = serde_json::Map::new();
    for (config, metrics) in metadata {
        output.insert(
            config.clone(),
            json!({
                "successes": metrics.successes,
                "attempts": metrics.attempts,
                "median_ms": metrics.median_ms,
                "min_ms": metrics.min_ms,
                "jitter_ms": metrics.jitter_ms,
                "throughput_kbps": metrics.throughput_kbps,
            }),
        );
    }

    write_atomic(
        path,
        &serde_json::to_vec(&Value::Object(output)).map_err(|error| error.to_string())?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::STANDARD;
    use reqwest::header::{HeaderMap, HeaderValue};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn transfer_targets_have_four_independent_external_download_hosts() {
        assert_eq!(STRICT_THROUGHPUT_TARGETS.len(), 4);
        assert_eq!(
            WOBCOM_SPEEDTEST_100MB_TARGET,
            "https://speedtest.wobcom.de/sparsefiles/100M"
        );
        assert_eq!(LIGHT_TRANSFER_STABILITY_TARGETS.len(), 4);

        let hosts = STRICT_THROUGHPUT_TARGETS
            .iter()
            .map(|target| Url::parse(target).unwrap().host_str().unwrap().to_string())
            .collect::<HashSet<_>>();
        assert_eq!(hosts.len(), 4);
        assert!(STRICT_THROUGHPUT_TARGETS.contains(&STRICT_THROUGHPUT_TARGET));
        assert!(STRICT_THROUGHPUT_TARGETS.contains(&WOBCOM_SPEEDTEST_100MB_TARGET));
        assert!(STRICT_THROUGHPUT_TARGETS.contains(&TRUEFILESIZE_SPEEDTEST_100MB_TARGET));
        assert!(STRICT_THROUGHPUT_TARGETS.contains(&CACHEFLY_SPEEDTEST_100MB_TARGET));
        assert!(!STRICT_THROUGHPUT_TARGETS
            .iter()
            .any(|target| { target.contains("arvancloud") || target.contains("mobinhost") }));
        assert!(STRICT_THROUGHPUT_TARGETS
            .iter()
            .all(|target| is_throughput_target(target)));
    }

    #[test]
    fn target_scheduler_prefers_fast_reliable_hosts_and_explores_unknowns() {
        let fast = "https://scheduler-fast-test.invalid/data";
        let slow = "https://scheduler-slow-test.invalid/data";
        let limited = "https://scheduler-limited-test.invalid/data";
        let unknown = "https://scheduler-unknown-test.invalid/data";

        record_target_performance(fast, 40, 38, 0, 4_000.0);
        record_target_performance(slow, 40, 37, 0, 400_000.0);
        record_target_performance(limited, 40, 32, 16, 20_000.0);

        let fast_score = target_performance_score(fast);
        let unknown_score = target_performance_score(unknown);
        assert!(fast_score > unknown_score);
        assert!(unknown_score > target_performance_score(slow));
        assert!(unknown_score > target_performance_score(limited));

        let mut targets = vec![
            Url::parse(slow).unwrap(),
            Url::parse(unknown).unwrap(),
            Url::parse(fast).unwrap(),
        ];
        sort_targets_by_performance(&mut targets);
        assert_eq!(targets[0].host_str(), Some("scheduler-fast-test.invalid"));
        assert_eq!(
            targets[1].host_str(),
            Some("scheduler-unknown-test.invalid")
        );

        assert_eq!(initial_target_pool_probe_chunk_size(16, fast_score), 16);
        assert_eq!(initial_target_pool_probe_chunk_size(16, unknown_score), 8);
        assert_eq!(initial_target_pool_probe_chunk_size(1, fast_score), 1);
    }

    #[tokio::test]
    async fn sustained_stream_reader_rejects_long_idle_gap() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0_u8; 1024];
            loop {
                let bytes_read = socket.read(&mut buffer).await.unwrap();
                assert!(bytes_read > 0);
                request.extend_from_slice(&buffer[..bytes_read]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            let response = b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\n";
            socket.write_all(response).await.unwrap();
            socket.write_all(b"abcd").await.unwrap();
            sleep(Duration::from_millis(100)).await;
            socket.write_all(b"efgh").await.unwrap();
        });

        let client = Client::new();
        let response = client
            .get(format!("http://{address}"))
            .send()
            .await
            .unwrap();

        let result =
            read_response_body_at_least_with_max_idle(response, 8, Duration::from_millis(50)).await;

        assert!(result.is_err());
        server.await.unwrap();
    }

    #[tokio::test]
    async fn incomplete_probe_preserves_partial_body_byte_count_in_attempt_evidence() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0_u8; 1024];
            loop {
                let bytes_read = socket.read(&mut buffer).await.unwrap();
                assert!(bytes_read > 0);
                request.extend_from_slice(&buffer[..bytes_read]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }

            socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 1048576\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
            socket.write_all(&vec![b'x'; 64_000]).await.unwrap();
        });

        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let target = Url::parse(&format!("http://{address}/partial")).unwrap();
        let candidates = vec!["socks5://partial-body-fixture.invalid:1080".to_string()];
        let policy = ValidationPolicy::new(2_000.0, 1, 1, 1)
            .with_minimum_body_bytes(100_000)
            .with_target_pool();
        let mut evidence = HashMap::new();

        let metrics = validate_clients_with_target_pool_detailed(
            &[client],
            std::slice::from_ref(&target),
            1,
            policy,
            &candidates,
            &mut evidence,
        )
        .await;
        server.await.unwrap();

        assert!(metrics[0].is_none());
        let candidate_evidence = evidence.get(&candidates[0]).unwrap();
        assert!(!candidate_evidence.passed);
        assert_eq!(candidate_evidence.attempts, 1);
        assert_eq!(candidate_evidence.successes, 0);
        assert_eq!(candidate_evidence.bytes_transferred, 64_000);
        assert_eq!(
            candidate_evidence.failure_category,
            Some(FailureCategory::MeasurementIncomplete)
        );
        assert_eq!(candidate_evidence.probe_attempts.len(), 1);
        assert!(!candidate_evidence.probe_attempts[0].passed);
        assert_eq!(
            candidate_evidence.probe_attempts[0].failure_category,
            Some(FailureCategory::MeasurementIncomplete)
        );
        assert_eq!(
            candidate_evidence.probe_attempts[0].bytes_transferred,
            64_000
        );
    }

    #[tokio::test]
    async fn controlled_loopback_validation_benchmark_checks_repeatability_and_failure_classification(
    ) {
        const SAMPLE_COUNT: usize = 5;
        const ONE_MIB: usize = 1_048_576;
        const NINE_MIB: usize = 9 * ONE_MIB;
        const REPEATABILITY_TOLERANCE_MS: f64 = 100.0;

        let one_mib_body = vec![b'a'; ONE_MIB];
        let stability_responses = (0..SAMPLE_COUNT)
            .map(|_| ControlledProxyResponse {
                status: 200,
                content_length: ONE_MIB,
                body: one_mib_body.clone(),
                chunk_size: 256 * 1024,
                chunk_delay: Duration::from_millis(5),
            })
            .collect::<Vec<_>>();
        let (stability_proxy, stability_server) =
            serve_controlled_http_proxy(stability_responses).await;
        let stability_client = controlled_http_proxy_client(&stability_proxy);
        let stability_target = Url::parse("http://validation-benchmark.invalid/one-mib").unwrap();
        let stability_policy =
            ValidationPolicy::new(15_000.0, 1, 1, 1).with_minimum_body_bytes(ONE_MIB);
        let mut stability_latencies = Vec::new();
        let mut stability_throughputs = Vec::new();
        let mut positive_pass_count = 0usize;

        for _ in 0..SAMPLE_COUNT {
            match probe_request_with_validation_policy(
                &stability_client,
                stability_target.clone(),
                stability_policy,
            )
            .await
            {
                Ok(sample) if sample.bytes == ONE_MIB => {
                    positive_pass_count += 1;
                    stability_latencies.push(sample.latency_ms);
                    stability_throughputs
                        .push(sample.bytes as f64 * 8.0 / sample.latency_ms.max(f64::MIN_POSITIVE));
                }
                Ok(_) | Err(_) => {}
            }
        }
        stability_server.await.unwrap();

        let stability_min_latency_ms = stability_latencies
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        let stability_max_latency_ms = stability_latencies.iter().copied().fold(0.0, f64::max);
        let mut sorted_stability_latencies = stability_latencies.clone();
        sorted_stability_latencies.sort_by(f64::total_cmp);
        let stability_median_latency_ms = sorted_stability_latencies
            .get(sorted_stability_latencies.len() / 2)
            .copied()
            .unwrap_or_default();
        let stability_jitter_ms = latency_jitter(&stability_latencies);
        let stability_throughput_kbps = throughput_kbps(&stability_throughputs);
        let stability_spread_ms = stability_max_latency_ms - stability_min_latency_ms;
        let stability_repeatable = stability_latencies.len() == SAMPLE_COUNT
            && stability_spread_ms <= REPEATABILITY_TOLERANCE_MS;

        let stream_responses = (0..SAMPLE_COUNT)
            .map(|_| ControlledProxyResponse {
                status: 200,
                content_length: NINE_MIB,
                body: vec![b's'; NINE_MIB],
                chunk_size: ONE_MIB,
                chunk_delay: Duration::from_millis(5),
            })
            .collect::<Vec<_>>();
        let (stream_proxy, stream_server) = serve_controlled_http_proxy(stream_responses).await;
        let stream_client = controlled_http_proxy_client(&stream_proxy);
        let stream_target = Url::parse("http://validation-benchmark.invalid/nine-mib").unwrap();
        let stream_started = Instant::now();
        let mut stream_latencies = Vec::new();
        let mut stream_throughputs = Vec::new();
        let mut stream_total_bytes = 0u64;

        for _ in 0..SAMPLE_COUNT {
            match probe_request_sustained(
                &stream_client,
                stream_target.clone(),
                9,
                ONE_MIB,
                SUSTAINED_STREAM_MAX_IDLE,
            )
            .await
            {
                Ok(sample) if sample.bytes == NINE_MIB => {
                    positive_pass_count += 1;
                    stream_total_bytes = stream_total_bytes.saturating_add(sample.bytes as u64);
                    stream_latencies.push(sample.latency_ms);
                    stream_throughputs
                        .push(sample.bytes as f64 * 8.0 / sample.latency_ms.max(f64::MIN_POSITIVE));
                }
                Ok(_) | Err(_) => {}
            }
        }
        stream_server.await.unwrap();
        let stream_elapsed_ms = stream_started.elapsed().as_secs_f64() * 1000.0;
        let stream_min_latency_ms = stream_latencies
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        let stream_max_latency_ms = stream_latencies.iter().copied().fold(0.0, f64::max);
        let mut sorted_stream_latencies = stream_latencies.clone();
        sorted_stream_latencies.sort_by(f64::total_cmp);
        let stream_median_latency_ms = sorted_stream_latencies
            .get(sorted_stream_latencies.len() / 2)
            .copied()
            .unwrap_or_default();
        let stream_jitter_ms = latency_jitter(&stream_latencies);
        let stream_throughput_kbps = throughput_kbps(&stream_throughputs);
        let stream_spread_ms = stream_max_latency_ms - stream_min_latency_ms;
        let stream_repeatability_tolerance_ms = 250.0;
        let stream_repeatable = stream_latencies.len() == SAMPLE_COUNT
            && stream_spread_ms <= stream_repeatability_tolerance_ms;
        let stream_bytes = stream_total_bytes;

        let (authentication_proxy, authentication_server) =
            serve_controlled_http_proxy(vec![ControlledProxyResponse {
                status: 407,
                content_length: 0,
                body: Vec::new(),
                chunk_size: 1,
                chunk_delay: Duration::ZERO,
            }])
            .await;
        let authentication_client = controlled_http_proxy_client(&authentication_proxy);
        let authentication_result = probe_request_with_validation_policy(
            &authentication_client,
            Url::parse("http://validation-benchmark.invalid/authentication").unwrap(),
            ValidationPolicy::new(15_000.0, 1, 1, 1),
        )
        .await;
        authentication_server.await.unwrap();
        let authentication_classified = matches!(
            authentication_result,
            Err(ProbeError::Failed(FailureCategory::AuthenticationFailure))
        );

        let (upstream_proxy, upstream_server) =
            serve_controlled_http_proxy(vec![ControlledProxyResponse {
                status: 503,
                content_length: 0,
                body: Vec::new(),
                chunk_size: 1,
                chunk_delay: Duration::ZERO,
            }])
            .await;
        let upstream_client = controlled_http_proxy_client(&upstream_proxy);
        let upstream_result = probe_request_with_validation_policy(
            &upstream_client,
            Url::parse("http://validation-benchmark.invalid/upstream").unwrap(),
            ValidationPolicy::new(15_000.0, 1, 1, 1),
        )
        .await;
        upstream_server.await.unwrap();
        let upstream_classified = matches!(
            upstream_result,
            Err(ProbeError::Failed(FailureCategory::UpstreamBlocked))
        );

        let (incomplete_proxy, incomplete_server) =
            serve_controlled_http_proxy(vec![ControlledProxyResponse {
                status: 200,
                content_length: ONE_MIB,
                body: vec![b'i'; 64_000],
                chunk_size: 64_000,
                chunk_delay: Duration::ZERO,
            }])
            .await;
        let incomplete_client = controlled_http_proxy_client(&incomplete_proxy);
        let incomplete_result = probe_request_with_validation_policy(
            &incomplete_client,
            Url::parse("http://validation-benchmark.invalid/incomplete").unwrap(),
            ValidationPolicy::new(15_000.0, 1, 1, 1).with_minimum_body_bytes(100_000),
        )
        .await;
        incomplete_server.await.unwrap();
        let incomplete_classified = matches!(
            incomplete_result,
            Err(ProbeError::FailedWithBytes {
                category: FailureCategory::MeasurementIncomplete,
                bytes_transferred: 64_000,
            })
        );

        let expected_positive_count = SAMPLE_COUNT * 2;
        let false_negative_count = expected_positive_count.saturating_sub(positive_pass_count);
        let negative_results = [authentication_result, upstream_result, incomplete_result];
        let false_positive_count = negative_results
            .iter()
            .filter(|result| result.is_ok())
            .count();
        let negative_classification_count = usize::from(authentication_classified)
            + usize::from(upstream_classified)
            + usize::from(incomplete_classified);
        let failure_category_mismatch_count = negative_results
            .len()
            .saturating_sub(false_positive_count + negative_classification_count);
        let report = json!({
            "schema_version": 1,
            "validator_version": crate::observation_v2::VALIDATOR_VERSION,
            "benchmark_profile": "controlled_loopback_http_proxy",
            "sample_budget": {
                "stability_1_mib_samples": SAMPLE_COUNT,
                "stability_1_mib_bytes_per_sample": ONE_MIB,
                "sustained_stream_samples": SAMPLE_COUNT,
                "sustained_stream_segments": 9,
                "sustained_stream_segment_bytes": ONE_MIB,
                "sustained_stream_expected_bytes": NINE_MIB,
                "negative_fixtures": 3,
                "request_timeout_ms": SUSTAINED_THROUGHPUT_TIMEOUT.as_millis(),
                "max_stream_idle_gap_ms": SUSTAINED_STREAM_MAX_IDLE.as_millis(),
            },
            "positive_cases": {
                "expected": expected_positive_count,
                "passed": positive_pass_count,
                "false_negative_count": false_negative_count,
            },
            "negative_cases": {
                "expected": negative_results.len(),
                "classified": negative_classification_count,
                "false_positive_count": false_positive_count,
                "failure_category_mismatch_count": failure_category_mismatch_count,
                "authentication_failure": authentication_classified,
                "upstream_blocked": upstream_classified,
                "measurement_incomplete_with_partial_bytes": incomplete_classified,
            },
            "stability_1_mib": {
                "samples": stability_latencies.len(),
                "bytes_per_sample": ONE_MIB,
                "latency_min_ms": stability_min_latency_ms,
                "latency_median_ms": stability_median_latency_ms,
                "latency_max_ms": stability_max_latency_ms,
                "latency_jitter_stddev_ms": stability_jitter_ms,
                "latency_spread_ms": stability_spread_ms,
                "repeatability_tolerance_ms": REPEATABILITY_TOLERANCE_MS,
                "within_repeatability_tolerance": stability_repeatable,
                "median_throughput_kbps": stability_throughput_kbps,
            },
            "sustained_stream_9_mib": {
                "samples": stream_latencies.len(),
                "bytes_per_sample": NINE_MIB,
                "total_bytes_transferred": stream_bytes,
                "latency_min_ms": stream_min_latency_ms,
                "latency_median_ms": stream_median_latency_ms,
                "latency_max_ms": stream_max_latency_ms,
                "latency_jitter_stddev_ms": stream_jitter_ms,
                "latency_spread_ms": stream_spread_ms,
                "repeatability_tolerance_ms": stream_repeatability_tolerance_ms,
                "within_repeatability_tolerance": stream_repeatable,
                "median_throughput_kbps": stream_throughput_kbps,
                "elapsed_ms": stream_elapsed_ms,
                "passed": stream_latencies.len() == SAMPLE_COUNT
                    && stream_bytes == (NINE_MIB * SAMPLE_COUNT) as u64,
            },
            "false_positives": false_positive_count,
            "false_negatives": false_negative_count,
        });
        let serialized = serde_json::to_string(&report).unwrap();
        for marker in [
            "127.0.0.1",
            "http://",
            "validation-benchmark.invalid",
            "Proxy-Authenticate",
        ] {
            assert!(!serialized.contains(marker));
        }
        if let Ok(path) = std::env::var("PROXYRIFT_VALIDATOR_BENCHMARK_TEST_ARTIFACT") {
            let artifact_path = std::path::Path::new(&path);
            if let Some(parent) = artifact_path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(artifact_path, serialized).unwrap();
        }

        assert_eq!(positive_pass_count, expected_positive_count);
        assert_eq!(false_negative_count, 0);
        assert_eq!(false_positive_count, 0);
        assert_eq!(failure_category_mismatch_count, 0);
        assert!(stability_repeatable);
        assert!(stability_jitter_ms.is_finite());
        assert!(stability_throughput_kbps.is_finite() && stability_throughput_kbps > 0.0);
        assert_eq!(stream_latencies.len(), SAMPLE_COUNT);
        assert_eq!(stream_bytes, (NINE_MIB * SAMPLE_COUNT) as u64);
        assert!(stream_repeatable);
        assert!(stream_jitter_ms.is_finite());
        assert!(stream_throughput_kbps.is_finite() && stream_throughput_kbps > 0.0);
    }

    #[tokio::test]
    async fn probe_measurements_capture_bytes_and_bounded_latency_over_repeated_http_requests() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            for _ in 0..3 {
                let (mut socket, _) = timeout(Duration::from_secs(2), listener.accept())
                    .await
                    .unwrap()
                    .unwrap();
                let mut request = Vec::new();
                let mut buffer = [0_u8; 1024];
                loop {
                    let bytes_read = timeout(Duration::from_secs(2), socket.read(&mut buffer))
                        .await
                        .unwrap()
                        .unwrap();
                    assert!(bytes_read > 0);
                    request.extend_from_slice(&buffer[..bytes_read]);
                    if request.windows(4).any(|window| window == b"\r\n\r\n") {
                        break;
                    }
                }
                let response =
                    b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\npong";
                socket.write_all(response).await.unwrap();
            }
        });

        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let url = Url::parse(&format!("http://{address}/probe")).unwrap();
        let policy = ValidationPolicy::new(2_000.0, 1, 1, 1);
        let mut samples = Vec::new();

        for _ in 0..3 {
            samples.push(
                probe_request_with_validation_policy(&client, url.clone(), policy)
                    .await
                    .unwrap(),
            );
        }
        server.await.unwrap();

        assert_eq!(
            samples
                .iter()
                .map(|sample| sample.bytes)
                .collect::<Vec<_>>(),
            vec![4, 4, 4]
        );
        let latencies = samples
            .iter()
            .map(|sample| sample.latency_ms)
            .collect::<Vec<_>>();
        assert!(latencies
            .iter()
            .all(|latency| latency.is_finite() && *latency > 0.0 && *latency <= 2_000.0));
        let minimum = latencies.iter().copied().fold(f64::INFINITY, f64::min);
        let maximum = latencies.iter().copied().fold(0.0, f64::max);
        assert!(maximum - minimum <= 1_500.0);
        assert!(latency_jitter(&latencies).is_finite());
    }

    #[tokio::test]
    async fn sustained_target_pool_validation_captures_per_attempt_evidence() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0_u8; 1024];
            loop {
                let bytes_read = socket.read(&mut buffer).await.unwrap();
                assert!(bytes_read > 0);
                request.extend_from_slice(&buffer[..bytes_read]);
                if request.windows(4).any(|window| window == b"\r\n\r\n") {
                    break;
                }
            }
            socket
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\nConnection: close\r\n\r\nabcdefgh",
                )
                .await
                .unwrap();
        });

        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()
            .unwrap();
        let target = Url::parse(&format!("http://{address}/sustained")).unwrap();
        let candidates = vec!["socks5://stream-evidence.invalid:1080".to_string()];
        let policy = ValidationPolicy::new(2_000.0, 1, 1, 1)
            .with_sustained_stream(2, 4, Duration::from_secs(1))
            .with_target_pool();
        let mut evidence = HashMap::new();

        let metrics = validate_clients_with_target_pool_detailed(
            &[client],
            std::slice::from_ref(&target),
            1,
            policy,
            &candidates,
            &mut evidence,
        )
        .await;
        server.await.unwrap();

        let metric = metrics[0].as_ref().unwrap();
        assert_eq!(metric.attempts, 1);
        assert_eq!(metric.successes, 1);
        assert_eq!(metric.successful_targets, vec![target.to_string()]);

        let candidate_evidence = evidence.get(&candidates[0]).unwrap();
        assert!(candidate_evidence.passed);
        assert_eq!(candidate_evidence.attempts, 1);
        assert_eq!(candidate_evidence.successes, 1);
        assert_eq!(candidate_evidence.bytes_transferred, 8);
        assert_eq!(candidate_evidence.probe_attempts.len(), 1);
        assert_eq!(candidate_evidence.probe_attempts[0].attempt_index, 1);
        assert_eq!(
            candidate_evidence.probe_attempts[0].target,
            target.to_string()
        );
        assert!(candidate_evidence.probe_attempts[0].passed);
        assert_eq!(candidate_evidence.probe_attempts[0].bytes_transferred, 8);
    }

    #[tokio::test]
    async fn target_pool_concurrency_never_exceeds_worker_budget() {
        const CANDIDATE_COUNT: usize = 8;
        const WORKER_BUDGET: usize = 2;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let active = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let maximum_active = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));

        let server_active = std::sync::Arc::clone(&active);
        let server_maximum = std::sync::Arc::clone(&maximum_active);
        let server = tokio::spawn(async move {
            let mut handlers = Vec::with_capacity(CANDIDATE_COUNT);
            for _ in 0..CANDIDATE_COUNT {
                let (mut socket, _) = timeout(Duration::from_secs(2), listener.accept())
                    .await
                    .unwrap()
                    .unwrap();
                let active = std::sync::Arc::clone(&server_active);
                let maximum = std::sync::Arc::clone(&server_maximum);
                handlers.push(tokio::spawn(async move {
                    let mut request = Vec::new();
                    let mut buffer = [0_u8; 1024];
                    timeout(Duration::from_secs(2), async {
                        loop {
                            let bytes_read = socket.read(&mut buffer).await.unwrap();
                            assert!(bytes_read > 0);
                            request.extend_from_slice(&buffer[..bytes_read]);
                            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                                break;
                            }
                        }
                    })
                    .await
                    .unwrap();

                    let current = active.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    maximum.fetch_max(current, std::sync::atomic::Ordering::SeqCst);
                    sleep(Duration::from_millis(40)).await;
                    socket
                        .write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\npong",
                        )
                        .await
                        .unwrap();
                    active.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                }));
            }

            for handler in handlers {
                handler.await.unwrap();
            }
        });

        let clients = (0..CANDIDATE_COUNT)
            .map(|_| {
                Client::builder()
                    .no_proxy()
                    .timeout(Duration::from_secs(2))
                    .build()
                    .unwrap()
            })
            .collect::<Vec<_>>();
        let candidates = (0..CANDIDATE_COUNT)
            .map(|index| format!("socks5://worker-budget-{index}.invalid:1080"))
            .collect::<Vec<_>>();
        let target = Url::parse(&format!("http://{address}/worker-budget")).unwrap();
        let policy = ValidationPolicy::new(2_000.0, 1, 1, 1)
            .with_minimum_body_bytes(4)
            .with_target_pool();
        let mut evidence = HashMap::new();

        let metrics = validate_clients_with_target_pool_detailed(
            &clients,
            std::slice::from_ref(&target),
            WORKER_BUDGET,
            policy,
            &candidates,
            &mut evidence,
        )
        .await;
        server.await.unwrap();

        assert_eq!(metrics.len(), CANDIDATE_COUNT);
        assert!(metrics.iter().all(Option::is_some));
        assert_eq!(
            maximum_active.load(std::sync::atomic::Ordering::SeqCst),
            WORKER_BUDGET
        );
        assert_eq!(active.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(evidence.len(), CANDIDATE_COUNT);
        assert!(evidence.values().all(|candidate| {
            candidate.passed
                && candidate.attempts == 1
                && candidate.successes == 1
                && candidate.bytes_transferred == 4
                && candidate.probe_attempts.len() == 1
                && candidate.probe_attempts[0].passed
        }));
    }

    #[tokio::test]
    async fn target_pool_failover_preserves_failed_attempt_before_success() {
        let responses = vec![
            ControlledProxyResponse {
                status: 503,
                content_length: 0,
                body: Vec::new(),
                chunk_size: 1,
                chunk_delay: Duration::ZERO,
            },
            ControlledProxyResponse {
                status: 200,
                content_length: 4,
                body: b"pong".to_vec(),
                chunk_size: 4,
                chunk_delay: Duration::ZERO,
            },
        ];
        let (proxy, server) = serve_controlled_http_proxy(responses).await;
        let client = controlled_http_proxy_client(&proxy);
        let targets = vec![
            Url::parse("http://failover-first.invalid/probe").unwrap(),
            Url::parse("http://failover-second.invalid/probe").unwrap(),
        ];
        let candidates = vec!["socks5://failover-candidate.invalid:1080".to_string()];
        let policy = ValidationPolicy::new(2_000.0, 1, 1, 1)
            .with_minimum_body_bytes(4)
            .with_target_pool();
        let mut evidence = HashMap::new();

        let metrics = validate_clients_with_target_pool_detailed(
            &[client],
            &targets,
            1,
            policy,
            &candidates,
            &mut evidence,
        )
        .await;
        server.await.unwrap();

        let metric = metrics[0].as_ref().unwrap();
        assert_eq!(metric.attempts, 2);
        assert_eq!(metric.successes, 1);
        assert_eq!(metric.successful_targets, vec![targets[1].to_string()]);

        let candidate = evidence.get(&candidates[0]).unwrap();
        assert!(candidate.passed);
        assert_eq!(candidate.attempts, 2);
        assert_eq!(candidate.successes, 1);
        assert_eq!(candidate.probe_attempts.len(), 2);
        assert_eq!(
            candidate.probe_attempts[0].failure_category,
            Some(FailureCategory::UpstreamBlocked)
        );
        assert!(!candidate.probe_attempts[0].passed);
        assert_eq!(candidate.probe_attempts[0].bytes_transferred, 0);
        assert!(candidate.probe_attempts[1].passed);
        assert_eq!(candidate.probe_attempts[1].target, targets[1].to_string());
        assert_eq!(candidate.probe_attempts[1].bytes_transferred, 4);
    }

    #[test]
    fn sustained_stream_policy_is_bounded() {
        let policy = ValidationPolicy::new(15_000.0, 1, 1, 2).with_sustained_stream(
            SUSTAINED_STREAM_SEGMENTS,
            SUSTAINED_STREAM_SEGMENT_BYTES,
            SUSTAINED_STREAM_MAX_IDLE,
        );

        assert_eq!(policy.sustained_stream_segments, Some(3));
        assert_eq!(
            policy.minimum_body_bytes,
            Some(SUSTAINED_STREAM_SEGMENT_BYTES)
        );
        assert_eq!(
            policy.sustained_stream_max_idle,
            Some(SUSTAINED_STREAM_MAX_IDLE)
        );
    }

    #[test]
    fn hysteria2_conflict_batches_keep_endpoints_unique() {
        let entries = vec![
            (
                "hy2://a@example-a:443".to_string(),
                json!({"settings":{"address":"example-a","port":443}}),
            ),
            (
                "hy2://b@example-b:443".to_string(),
                json!({"settings":{"address":"example-b","port":443}}),
            ),
            (
                "hy2://c@example-c:443".to_string(),
                json!({"settings":{"address":"example-c","port":443}}),
            ),
            (
                "hy2://d@example-a:443".to_string(),
                json!({"settings":{"address":"example-a","port":443}}),
            ),
        ];

        let batches = super::split_hysteria2_endpoint_conflicts(&entries);
        assert!(batches.len() >= 2);

        for batch in batches {
            let mut endpoints = HashSet::new();
            for (_, value) in batch {
                let host = value["settings"]["address"].as_str().unwrap();
                let port = value["settings"]["port"].as_u64().unwrap() as u16;
                assert!(endpoints.insert((host.to_string(), port)));
            }
        }
    }

    #[test]
    fn separates_hysteria2_configs_sharing_an_endpoint() {
        let entries = vec![
            (
                "hy2://first@example.com:443".to_string(),
                parse_config("hy2://first@example.com:443").unwrap(),
            ),
            (
                "hy2://second@example.com:443".to_string(),
                parse_config("hy2://second@example.com:443").unwrap(),
            ),
            (
                "vless://00000000-0000-0000-0000-000000000001@example.net:443".to_string(),
                parse_config("vless://00000000-0000-0000-0000-000000000001@example.net:443")
                    .unwrap(),
            ),
        ];

        let mut aliased_entries = entries.clone();
        aliased_entries[0].1["settings"]["address"] = Value::String("203.0.113.10".to_string());
        aliased_entries[1].1["settings"]["address"] = Value::String("203.0.113.10".to_string());

        let batches = split_hysteria2_endpoint_conflicts(&aliased_entries);

        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].len(), 2);
        assert_eq!(batches[1].len(), 1);
        assert_eq!(
            batches[0]
                .iter()
                .filter(|(config, _)| matches!(
                    scheme_of(clean(config)).as_str(),
                    "hysteria2" | "hy2"
                ))
                .count(),
            1
        );
        assert_eq!(
            batches[1]
                .iter()
                .filter(|(config, _)| matches!(
                    scheme_of(clean(config)).as_str(),
                    "hysteria2" | "hy2"
                ))
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn reuses_cached_xray_endpoint() {
        let entries = vec![
            (
                "vless://00000000-0000-0000-0000-000000000001@example.com:443".to_string(),
                parse_config("vless://00000000-0000-0000-0000-000000000001@example.com:443")
                    .unwrap(),
            ),
            (
                "vless://00000000-0000-0000-0000-000000000002@example.com:443".to_string(),
                parse_config("vless://00000000-0000-0000-0000-000000000002@example.com:443")
                    .unwrap(),
            ),
        ];
        let ip = "93.184.216.34".parse::<IpAddr>().unwrap();
        let mut cache = HashMap::from([(("example.com".to_string(), 443, true), ip)]);

        let pinned = pin_xray_entries(&entries, &mut cache).await;

        assert_eq!(pinned.len(), entries.len());
        assert_eq!(pinned[0].1["settings"]["address"], ip.to_string());
        assert_eq!(pinned[1].1["settings"]["address"], ip.to_string());
    }

    #[tokio::test]
    async fn rejects_private_literal_xray_endpoint() {
        let config =
            parse_config("vless://00000000-0000-0000-0000-000000000001@127.0.0.1:443").unwrap();
        let entries = vec![(
            "vless://00000000-0000-0000-0000-000000000001@127.0.0.1:443".to_string(),
            config,
        )];

        let mut cache = XrayEndpointCache::new();
        let pinned = pin_xray_entries(&entries, &mut cache).await;

        assert!(pinned.is_empty());
    }

    #[test]
    fn xray_rejects_public_unencrypted_vless_before_starting_core() {
        let config = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none",
        )
        .expect("plaintext VLESS should parse for compatible backends");
        let (supported, rejected) = xray_compatibility_filter(vec![(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none"
                .to_string(),
            config,
        )]);

        assert!(supported.is_empty());
        assert_eq!(rejected.len(), 1);
        assert!(rejected[0]
            .1
            .contains("without TLS/REALITY or VLESS encryption"));
    }

    #[test]
    fn xray_keeps_vless_with_protocol_encryption_without_tls() {
        let config = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none&encryption=mlkem768x25519plus",
        )
        .expect("VLESS protocol encryption should parse");
        let (supported, rejected) = xray_compatibility_filter(vec![(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none&encryption=mlkem768x25519plus"
                .to_string(),
            config,
        )]);

        assert_eq!(supported.len(), 1);
        assert!(rejected.is_empty());
    }

    #[test]
    fn xray_rejects_removed_http_transport_before_starting_core() {
        let config =
            parse_config("vless://00000000-0000-0000-0000-000000000001@example.com:80?type=http")
                .expect("legacy HTTP transport should still parse for non-Xray backends");

        let (supported, rejected) = xray_compatibility_filter(vec![(
            "vless://00000000-0000-0000-0000-000000000001@example.com:80?type=http".to_string(),
            config,
        )]);

        assert!(supported.is_empty());
        assert_eq!(rejected.len(), 1);
        assert!(rejected[0].1.contains("Xray HTTP transport removed"));
    }

    #[test]
    fn xray_defers_quic_transport_to_singbox() {
        let config = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none&type=quic",
        )
        .expect("QUIC should be represented for sing-box");

        let (supported, rejected) = xray_compatibility_filter(vec![(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none&type=quic"
                .to_string(),
            config,
        )]);

        assert!(supported.is_empty());
        assert_eq!(rejected.len(), 1);
        assert!(rejected[0].1.contains("sing-box-compatible backend"));
    }

    #[test]
    fn xray_keeps_httpupgrade_transport_supported() {
        let config = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:80?security=tls&type=httpupgrade",
        )
        .expect("HTTPUpgrade should remain supported");

        let (supported, rejected) = xray_compatibility_filter(vec![(
            "vless://00000000-0000-0000-0000-000000000001@example.com:80?security=tls&type=httpupgrade"
                .to_string(),
            config,
        )]);

        assert_eq!(supported.len(), 1);
        assert!(rejected.is_empty());
    }

    #[test]
    fn probe_failure_classifier_preserves_specific_network_and_protocol_categories() {
        use crate::observation_v2::FailureCategory;

        let cases = [
            ("dns lookup failed", FailureCategory::DnsFailure),
            ("no such host", FailureCategory::DnsFailure),
            ("connection refused", FailureCategory::ConnectionRefused),
            ("connect timed out", FailureCategory::ConnectionTimeout),
            ("connection timeout", FailureCategory::ConnectionTimeout),
            ("operation timed out", FailureCategory::ProxyTimeout),
            (
                "TLS certificate verification failed",
                FailureCategory::TlsFailure,
            ),
            (
                "SNI server name does not match certificate",
                FailureCategory::TlsFailure,
            ),
            ("connection reset by peer", FailureCategory::ProxyReset),
            ("reset by peer", FailureCategory::ProxyReset),
            (
                "proxy authentication required: 407",
                FailureCategory::AuthenticationFailure,
            ),
            (
                "SOCKS5 authentication failed",
                FailureCategory::AuthenticationFailure,
            ),
            (
                "upstream returned HTTP 403",
                FailureCategory::UpstreamBlocked,
            ),
            (
                "protocol handshake mismatch",
                FailureCategory::ProtocolMismatch,
            ),
            ("unsupported protocol", FailureCategory::ProtocolMismatch),
            (
                "response body was malformed",
                FailureCategory::MalformedResponse,
            ),
            (
                "response shorter than required minimum",
                FailureCategory::MeasurementIncomplete,
            ),
        ];

        for (message, expected) in cases {
            assert_eq!(
                super::classify_probe_failure_message(message),
                expected,
                "{message}"
            );
        }
    }

    #[test]
    fn http_probe_status_classifier_keeps_proxy_auth_and_upstream_failures_distinct() {
        use crate::observation_v2::FailureCategory;

        for (status, expected) in [
            (407, FailureCategory::AuthenticationFailure),
            (401, FailureCategory::UpstreamBlocked),
            (403, FailureCategory::UpstreamBlocked),
            (400, FailureCategory::ProtocolMismatch),
            (405, FailureCategory::ProtocolMismatch),
            (426, FailureCategory::ProtocolMismatch),
            (408, FailureCategory::ProxyTimeout),
            (504, FailureCategory::ProxyTimeout),
            (429, FailureCategory::MalformedResponse),
            (502, FailureCategory::UpstreamBlocked),
        ] {
            assert_eq!(
                super::classify_http_probe_status(status),
                expected,
                "HTTP {status}"
            );
        }
    }

    #[tokio::test]
    async fn reqwest_probe_classifier_distinguishes_connect_refusal_from_response_timeout() {
        use crate::observation_v2::FailureCategory;

        let refused_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let refused_address = refused_listener.local_addr().unwrap();
        drop(refused_listener);

        let refused_error = reqwest::Client::new()
            .get(format!("http://{refused_address}/"))
            .send()
            .await
            .unwrap_err();
        assert!(refused_error.is_connect());
        assert_eq!(
            super::classify_probe_reqwest_error(&refused_error),
            FailureCategory::ConnectionRefused
        );

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
        });
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(20))
            .build()
            .unwrap();
        let timeout_error = client
            .get(format!("http://{address}/"))
            .send()
            .await
            .unwrap_err();
        assert!(timeout_error.is_timeout());
        assert!(!timeout_error.is_connect());
        assert_eq!(
            super::classify_probe_reqwest_error(&timeout_error),
            FailureCategory::ProxyTimeout
        );
        server.abort();
    }

    #[test]
    fn target_unavailability_category_requires_all_failures_to_be_rate_limited() {
        let rate_limited = TargetHealthEvidence::from_counts(4, 0, 4, 0, 4, None);
        assert_eq!(
            target_unavailability_failure_category(&rate_limited),
            crate::observation_v2::FailureCategory::TargetRateLimited
        );

        let mixed = TargetHealthEvidence::from_counts(4, 0, 4, 0, 1, None);
        assert_eq!(
            target_unavailability_failure_category(&mixed),
            crate::observation_v2::FailureCategory::TargetUnavailable
        );
    }

    #[test]
    fn target_health_requires_a_quorum_of_two_independent_targets() {
        let quorum = TargetHealthEvidence::from_counts(4, 2, 1, 1, 0, None);
        assert_eq!(quorum.health, crate::observation_v2::TargetHealth::Healthy);

        let insufficient = TargetHealthEvidence::from_counts(3, 1, 1, 1, 0, None);
        assert_eq!(
            insufficient.health,
            crate::observation_v2::TargetHealth::Unknown
        );

        let single = TargetHealthEvidence::from_counts(1, 1, 0, 0, 0, None);
        assert_eq!(single.health, crate::observation_v2::TargetHealth::Unknown);

        let unavailable = TargetHealthEvidence::from_counts(3, 0, 3, 0, 1, None);
        assert_eq!(
            unavailable.health,
            crate::observation_v2::TargetHealth::Unavailable
        );
    }

    #[tokio::test]
    async fn target_health_counts_each_origin_only_once() {
        let (target_url, target_task) = serve_target_status(204).await;
        let alternate_path = format!("{target_url}alternate");

        let evidence = inspect_target_health(&[target_url.as_str(), alternate_path.as_str()]).await;

        assert_eq!(evidence.target_count, 1);
        assert_eq!(evidence.target_success_count, 1);
        assert_eq!(
            evidence.health,
            crate::observation_v2::TargetHealth::Unknown
        );
        assert!(evidence.target_identity.is_some());

        target_task.await.unwrap();
    }

    #[test]
    fn target_health_rejects_rate_limits_and_failures() {
        assert!(target_status_is_healthy(200));
        assert!(target_status_is_healthy(204));
        assert!(!target_status_is_healthy(429));
        assert!(!target_status_is_healthy(500));
        assert!(!target_status_is_healthy(404));
    }

    struct ControlledProxyResponse {
        status: u16,
        content_length: usize,
        body: Vec<u8>,
        chunk_size: usize,
        chunk_delay: Duration,
    }

    async fn serve_controlled_http_proxy(
        responses: Vec<ControlledProxyResponse>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();

        let task = tokio::spawn(async move {
            for response in responses {
                let (mut socket, _) = timeout(Duration::from_secs(2), listener.accept())
                    .await
                    .unwrap()
                    .unwrap();
                let mut request = Vec::new();
                let mut buffer = [0_u8; 1024];
                timeout(Duration::from_secs(2), async {
                    loop {
                        let bytes_read = socket.read(&mut buffer).await.unwrap();
                        assert!(bytes_read > 0);
                        request.extend_from_slice(&buffer[..bytes_read]);
                        if request.windows(4).any(|window| window == b"\r\n\r\n") {
                            break;
                        }
                    }
                })
                .await
                .unwrap();

                let reason = match response.status {
                    200 => "OK",
                    407 => "Proxy Authentication Required",
                    503 => "Service Unavailable",
                    _ => "Controlled Fixture",
                };
                let proxy_authentication = if response.status == 407 {
                    "Proxy-Authenticate: Basic realm=\"controlled-fixture\"\r\n"
                } else {
                    ""
                };
                let headers = format!(
                    "HTTP/1.1 {} {}\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    response.status, reason, proxy_authentication, response.content_length
                );
                socket.write_all(headers.as_bytes()).await.unwrap();

                for chunk in response.body.chunks(response.chunk_size.max(1)) {
                    socket.write_all(chunk).await.unwrap();
                    if !response.chunk_delay.is_zero() {
                        sleep(response.chunk_delay).await;
                    }
                }
            }
        });

        (format!("http://{address}"), task)
    }

    fn controlled_http_proxy_client(proxy_url: &str) -> Client {
        Client::builder()
            .proxy(reqwest::Proxy::http(proxy_url).unwrap())
            .timeout(SUSTAINED_THROUGHPUT_TIMEOUT)
            .build()
            .unwrap()
    }

    async fn serve_target_status(status: u16) -> (String, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request).await;
            let reason = match status {
                204 => "No Content",
                429 => "Too Many Requests",
                503 => "Service Unavailable",
                _ => "Test Response",
            };
            let response = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        });
        (format!("http://{address}/"), task)
    }

    #[tokio::test]
    async fn direct_target_health_keeps_healthy_unavailable_and_unknown_distinct() {
        let (healthy_url, healthy_task) = serve_target_status(204).await;
        let (unavailable_url, unavailable_task) = serve_target_status(503).await;
        let (rate_limited_url, rate_limited_task) = serve_target_status(429).await;
        let mixed = inspect_target_health(&[
            healthy_url.as_str(),
            unavailable_url.as_str(),
            rate_limited_url.as_str(),
        ])
        .await;
        assert_eq!(mixed.health, crate::observation_v2::TargetHealth::Unknown);
        assert_eq!(mixed.target_count, 3);
        assert_eq!(mixed.target_success_count, 1);
        assert_eq!(mixed.unavailable_count, 2);
        assert_eq!(mixed.rate_limited_count, 1);
        assert!(mixed.target_identity.is_some());

        let (unavailable_only_url, unavailable_only_task) = serve_target_status(503).await;
        let unavailable = inspect_target_health(&[unavailable_only_url.as_str()]).await;
        assert_eq!(
            unavailable.health,
            crate::observation_v2::TargetHealth::Unavailable
        );
        assert_eq!(unavailable.target_count, 1);
        assert_eq!(unavailable.target_success_count, 0);
        assert_eq!(unavailable.unavailable_count, 1);
        assert!(unavailable.target_identity.is_some());

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        drop(listener);
        let unreachable = format!("http://{address}/");
        let unknown = inspect_target_health(&[unreachable.as_str()]).await;
        assert_eq!(unknown.health, crate::observation_v2::TargetHealth::Unknown);
        assert_eq!(unknown.target_count, 1);
        assert_eq!(unknown.unknown_count, 1);
        assert_eq!(unknown.unavailable_count, 0);
        assert!(unknown.target_identity.is_some());

        healthy_task.await.unwrap();
        unavailable_task.await.unwrap();
        rate_limited_task.await.unwrap();
        unavailable_only_task.await.unwrap();
    }

    #[test]
    fn target_origin_pool_identity_is_order_independent_and_membership_sensitive() {
        let first = HashSet::from([
            "https://first.invalid/".to_string(),
            "https://second.invalid/".to_string(),
        ]);
        let reordered = HashSet::from([
            "https://second.invalid/".to_string(),
            "https://first.invalid/".to_string(),
        ]);
        let changed = HashSet::from([
            "https://first.invalid/".to_string(),
            "https://third.invalid/".to_string(),
        ]);

        assert_eq!(
            target_origin_pool_identity(&first),
            target_origin_pool_identity(&reordered)
        );
        assert_ne!(
            target_origin_pool_identity(&first),
            target_origin_pool_identity(&changed)
        );
    }

    #[test]
    fn ordered_target_pool_preserves_the_requested_priority() {
        let ordered = ValidationPolicy::new(100.0, 1, 1, 1).with_ordered_target_pool();
        assert!(ordered.target_pool_mode);
        assert!(ordered.preserve_target_order);

        let adaptive = ValidationPolicy::new(100.0, 1, 1, 1).with_target_pool();
        assert!(adaptive.target_pool_mode);
        assert!(!adaptive.preserve_target_order);
    }

    #[test]
    fn target_pool_chunk_size_ramps_on_clean_chunks_and_resets_after_rate_limits() {
        assert_eq!(next_target_pool_probe_chunk_size(8, 32, 0), 16);
        assert_eq!(next_target_pool_probe_chunk_size(16, 32, 0), 32);
        assert_eq!(next_target_pool_probe_chunk_size(32, 32, 0), 32);
        assert_eq!(next_target_pool_probe_chunk_size(32, 32, 1), 8);
        assert_eq!(next_target_pool_probe_chunk_size(4, 4, 1), 4);
    }

    #[test]
    fn target_rate_limit_circuit_is_host_specific_and_opens_after_a_burst() {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after the Unix epoch")
            .as_nanos();
        let target = format!("https://rate-limit-circuit-{suffix}.invalid/10mb.bin");
        let unrelated = "https://unrelated-rate-limit-circuit.invalid/10mb.bin";

        for _ in 0..TARGET_RATE_LIMIT_THRESHOLD.saturating_sub(1) {
            record_target_rate_limit(&target);
            assert!(!target_is_rate_limited(&target));
        }
        record_target_rate_limit(&target);

        assert!(target_is_rate_limited(&target));
        assert_eq!(
            target_rate_limit_events(&target),
            u64::from(TARGET_RATE_LIMIT_THRESHOLD)
        );
        assert!(!target_is_rate_limited(unrelated));
    }

    #[test]
    fn primary_probe_is_cloudflare_and_requires_http_204() {
        assert_eq!(PRIMARY_TARGET, "http://cp.cloudflare.com/");
        let primary = Url::parse(PRIMARY_TARGET).expect("primary target should parse");
        assert!(valid_probe_status(&primary, 204));
        assert!(!valid_probe_status(&primary, 200));

        let other = Url::parse("https://example.com/").expect("example target should parse");
        assert!(valid_probe_status(&other, 200));
        let google =
            Url::parse(GOOGLE_GENERATE_204_TARGET).expect("Google fallback target should parse");
        assert!(valid_probe_status(&google, 204));
        assert!(!valid_probe_status(&google, 200));
        assert!(valid_probe_body(&google, &[]));
    }

    #[test]
    fn transfer_payload_size_is_scoped_to_each_validation_stage() {
        let stream_bytes = SUSTAINED_STREAM_SEGMENTS * SUSTAINED_STREAM_SEGMENT_BYTES;
        assert_eq!(STRICT_THROUGHPUT_TARGETS.len(), 4);
        let hosts = STRICT_THROUGHPUT_TARGETS
            .iter()
            .map(|target| Url::parse(target).unwrap().host_str().unwrap().to_string())
            .collect::<HashSet<_>>();
        assert_eq!(hosts.len(), 4);
        for target in STRICT_THROUGHPUT_TARGETS {
            assert!(LIGHT_TRANSFER_STABILITY_TARGETS.contains(target));
            assert_eq!(
                throughput_bytes_for_target(target),
                Some(STRICT_THROUGHPUT_BYTES)
            );
            assert_eq!(
                minimum_probe_body_bytes_for_target(target, STRICT_THROUGHPUT_BYTES),
                STRICT_THROUGHPUT_BYTES
            );
            assert_eq!(
                minimum_probe_body_bytes_for_target(target, LIGHT_TRANSFER_STABILITY_BYTES),
                LIGHT_TRANSFER_STABILITY_BYTES
            );
            assert_eq!(
                minimum_probe_body_bytes_for_target(target, stream_bytes),
                stream_bytes
            );
            let parsed = Url::parse(target).expect("external throughput target should parse");
            assert!(!valid_probe_body(
                &parsed,
                &vec![0_u8; STRICT_THROUGHPUT_BYTES - 1]
            ));
            assert!(valid_probe_body(
                &parsed,
                &vec![0_u8; STRICT_THROUGHPUT_BYTES]
            ));
        }
        assert!(!STRICT_THROUGHPUT_TARGETS
            .iter()
            .any(|target| { target.contains("arvancloud") || target.contains("mobinhost") }));
    }

    #[test]
    fn transfer_pools_use_four_rate_limit_failover_hosts() {
        assert_eq!(STRICT_THROUGHPUT_TARGETS.len(), 4);
        assert_eq!(LIGHT_TRANSFER_STABILITY_TARGETS.len(), 4);
        assert_eq!(LIGHT_TRANSFER_MINIMUM_TARGETS, 1);
        assert!(STRICT_THROUGHPUT_TARGETS.contains(&STRICT_THROUGHPUT_TARGET));
        assert!(STRICT_THROUGHPUT_TARGETS.contains(&WOBCOM_SPEEDTEST_100MB_TARGET));
        assert!(STRICT_THROUGHPUT_TARGETS.contains(&TRUEFILESIZE_SPEEDTEST_100MB_TARGET));
        assert!(STRICT_THROUGHPUT_TARGETS.contains(&CACHEFLY_SPEEDTEST_100MB_TARGET));
        for target in STRICT_THROUGHPUT_TARGETS {
            assert!(LIGHT_TRANSFER_STABILITY_TARGETS.contains(target));
        }
    }

    #[test]
    fn throughput_probe_accepts_at_least_10_mib() {
        let target = Url::parse(STRICT_THROUGHPUT_TARGET).expect("throughput target should parse");
        assert!(!valid_probe_body(
            &target,
            &vec![0_u8; STRICT_THROUGHPUT_BYTES - 1]
        ));
        assert!(valid_probe_body(
            &target,
            &vec![0_u8; STRICT_THROUGHPUT_BYTES]
        ));
        assert!(valid_probe_body(
            &target,
            &vec![0_u8; STRICT_THROUGHPUT_BYTES + 1]
        ));
    }

    #[test]
    fn bounded_response_chunk_rejects_overflow() {
        let mut body = Vec::new();
        assert!(super::append_limited_response_chunk_to(
            &mut body,
            &[1, 2, 3],
            super::MAX_RESPONSE_BYTES
        ));
        assert_eq!(body.len(), 3);

        let remaining = super::MAX_RESPONSE_BYTES - body.len();
        assert!(super::append_limited_response_chunk_to(
            &mut body,
            &vec![0u8; remaining],
            super::MAX_RESPONSE_BYTES
        ));
        assert_eq!(body.len(), super::MAX_RESPONSE_BYTES);
        assert!(!super::append_limited_response_chunk_to(
            &mut body,
            &[0],
            super::MAX_RESPONSE_BYTES
        ));
        assert_eq!(body.len(), super::MAX_RESPONSE_BYTES);
    }

    #[test]
    fn probe_targets_require_expected_payloads() {
        let primary = Url::parse(PRIMARY_TARGET).expect("primary HTTPS target should parse");
        assert!(valid_probe_body(&primary, b""));

        let strict_speed = Url::parse(STRICT_THROUGHPUT_TARGET).expect("strict speed target");
        assert!(valid_probe_body(
            &strict_speed,
            &vec![0_u8; STRICT_THROUGHPUT_BYTES]
        ));
        assert!(!valid_probe_body(
            &strict_speed,
            &vec![0_u8; STRICT_THROUGHPUT_BYTES - 1]
        ));

        let example = Url::parse("https://example.com/").expect("example.com");
        assert!(valid_probe_body(&example, b"<html>"));
        assert!(!valid_probe_body(&example, b""));
    }

    #[test]
    fn ignores_removed_allow_insecure_vless_option() {
        for parameter in ["insecure=1", "allowInsecure=1"] {
            let config = parse_config(&format!(
                "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&{parameter}"
            ))
            .expect("VLESS TLS should parse");

            assert!(config["streamSettings"]["tlsSettings"]
                .get("allowInsecure")
                .is_none());
        }
    }

    #[test]
    fn vless_percent_encoded_username_is_decoded() {
        let config = "vless://user%40name@example.com:443?security=tls&sni=edge.example";
        let parsed = parse_config(config).expect("VLESS should parse");
        assert_eq!(parsed["settings"]["id"], "user@name");
        assert_eq!(
            parsed["streamSettings"]["tlsSettings"]["serverName"],
            "edge.example"
        );
    }

    #[test]
    fn vless_ws_path_early_data_is_normalized() {
        let config = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none&type=ws&path=/?ed=2560",
        )
        .expect("VLESS WS should parse");

        assert_eq!(config["streamSettings"]["wsSettings"]["path"], "/");
        assert_eq!(config["streamSettings"]["wsSettings"]["maxEarlyData"], 2560);
        assert_eq!(
            config["streamSettings"]["wsSettings"]["earlyDataHeaderName"],
            "Sec-WebSocket-Protocol"
        );
    }

    #[test]
    fn repairs_concatenated_websocket_early_data_query() {
        for separator in ["security%3Dtls", "%26security%3Dtls", "%20security%3Dtls"] {
            let config = parse_config(&format!(
                "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none&type=ws&path=%2F%3Fed%3D2560{separator}",
            ))
            .expect("concatenated WebSocket early-data should be repaired");

            assert_eq!(config["streamSettings"]["wsSettings"]["path"], "/");
            assert_eq!(config["streamSettings"]["wsSettings"]["maxEarlyData"], 2560);
        }
    }

    #[test]
    fn trims_malformed_websocket_early_data_value() {
        let config = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=ws&ed=2560%20",
        )
        .expect("whitespace around WebSocket early-data should be harmless");

        assert_eq!(config["streamSettings"]["wsSettings"]["maxEarlyData"], 2560);
    }

    #[test]
    fn ignores_invalid_websocket_early_data() {
        let config = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=ws&ed=not-a-number",
        )
        .expect("invalid optional WebSocket early data should be ignored");

        assert_eq!(
            config["streamSettings"]["wsSettings"].get("maxEarlyData"),
            None
        );
    }

    #[test]
    fn ignores_oversized_websocket_early_data() {
        let config = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=ws&ed=4294967296",
        )
        .expect("oversized optional WebSocket early data should be ignored");

        assert_eq!(
            config["streamSettings"]["wsSettings"].get("maxEarlyData"),
            None
        );
    }

    #[test]
    fn normalizes_multi_transport_vmess() {
        let payload = json!({
            "add": "example.com",
            "port": 443,
            "id": "00000000-0000-0000-0000-000000000001",
            "net": "tcp,udp",
            "tls": "tls"
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));
        let parsed =
            parse_config(&config).expect("multi-value VMess transport should be normalized");
        assert_eq!(parsed["streamSettings"]["network"], "raw");
    }

    #[test]
    fn rejects_reality_on_incompatible_transport() {
        let error = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=reality&type=ws&sni=example.com&pbk=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA&sid=",
        )
        .expect_err("invalid REALITY transport must be rejected instead of downgraded");

        assert!(error.contains("Reality security is incompatible with ws transport"));
    }

    #[test]
    fn trims_malformed_security_suffix() {
        let config = parse_config("trojan://password@example.com:443?security=tls...%20&type=tcp")
            .expect("trailing security punctuation should be repaired");

        assert_eq!(config["streamSettings"]["security"], "tls");
    }

    #[test]
    fn repairs_truncated_tls_security_values() {
        for value in ["t", "tl"] {
            let config = parse_config(&format!(
                "trojan://password@example.com:443?security={value}&type=tcp"
            ))
            .expect("truncated TLS security should be repaired");

            assert_eq!(config["streamSettings"]["security"], "tls");
        }
    }

    #[test]
    fn ignores_blank_security_values() {
        let config = parse_config("trojan://password@example.com:443?security=%20&type=tcp")
            .expect("blank security should use Trojan's TLS default");

        assert_eq!(config["streamSettings"]["security"], "tls");
    }

    #[test]
    fn accepts_deeply_encoded_xhttp_extra() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=xhttp&extra=%2525257B%25252522mode%25252522%253A%25252522auto%25252522%2525257D";
        parse_config(config).expect("deeply encoded XHTTP extra should parse");
    }

    #[test]
    fn accepts_form_encoded_xhttp_extra() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=xhttp&extra=%7B%22mode%22%3A+%22auto%22%7D";
        parse_config(config).expect("form-encoded XHTTP extra should parse");
    }

    #[test]
    fn accepts_legacy_splithttp_transport_name() {
        let config = "vmess://eyJhZGQiOiJleGFtcGxlLmNvbSIsInBvcnQiOjQ0MywiaWQiOiIwMDAwMDAwMC0wMDAwLTAwMDAtMDAwMC0wMDAwMDAwMDAwMDEiLCJuZXQiOiJzcGxpdGh0dHAiLCJ0bHMiOiJ0bHMifQ==";
        let parsed = parse_config(config).expect("legacy SplitHTTP VMess should parse");
        assert_eq!(parsed["streamSettings"]["network"], "xhttp");
    }

    #[test]
    fn vless_ws_long_early_data_parameters_are_preserved() {
        let config = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none&type=ws&max_early_data=2048&early_data_header_name=Sec-WebSocket-Protocol",
        )
        .expect("VLESS WS should parse");

        assert_eq!(config["streamSettings"]["wsSettings"]["maxEarlyData"], 2048);
        assert_eq!(
            config["streamSettings"]["wsSettings"]["earlyDataHeaderName"],
            "Sec-WebSocket-Protocol"
        );
    }

    #[test]
    fn ignores_invalid_xhttp_extra() {
        let invalid_json =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none&type=xhttp&extra=not-json";
        let parsed =
            parse_config(invalid_json).expect("invalid optional XHTTP extra should be ignored");
        assert_eq!(parsed["streamSettings"]["xhttpSettings"].get("extra"), None);

        let non_object =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none&type=xhttp&extra=%5B1%2C2%5D";
        let parsed =
            parse_config(non_object).expect("non-object optional XHTTP extra should be ignored");
        assert_eq!(parsed["streamSettings"]["xhttpSettings"].get("extra"), None);
    }

    #[test]
    fn accepts_string_wrapped_xhttp_extra() {
        let config =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=xhttp&extra=%22%7B%5C%22mode%5C%22%3A%5C%22auto%5C%22%7D%22";
        parse_config(config).expect("JSON-string-wrapped XHTTP extra should parse");
    }

    #[test]
    fn accepts_xhttp_extra_with_plus_and_double_encoding() {
        let single_encoded =
            "vless://00000000-0000-0000-0000-000000000001@darsadgir.ir:2087?security=tls&type=xhttp&extra=%7B%22mode%22%3A%22auto%22%2C%22xPaddingKey%22%3A%22a%2Bb%22%7D";
        let parsed = parse_config(single_encoded).expect("single-encoded XHTTP extra should parse");
        assert_eq!(
            parsed["streamSettings"]["xhttpSettings"]["extra"]["xPaddingKey"],
            "a+b"
        );

        let double_encoded =
            "vless://00000000-0000-0000-0000-000000000001@darsadgir.ir:2087?security=tls&type=xhttp&extra=%257B%2522mode%2522%253A%2522auto%2522%252C%2522xPaddingKey%2522%253A%2522a%252Bb%2522%257D";
        let parsed = parse_config(double_encoded).expect("double-encoded XHTTP extra should parse");
        assert_eq!(
            parsed["streamSettings"]["xhttpSettings"]["extra"]["xPaddingKey"],
            "a+b"
        );
    }

    #[test]
    fn repairs_double_encoded_websocket_early_data_suffix() {
        let config = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none&type=ws&path=%2F%3Fed%3D2560%2526security%253Dtls",
        )
        .expect("double-encoded WebSocket early-data suffix should be repaired");

        assert_eq!(config["streamSettings"]["wsSettings"]["maxEarlyData"], 2560);
    }

    #[test]
    fn explicit_tcp_transport_is_normalized_to_raw() {
        let config = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=tcp",
        )
        .expect("explicit TCP transport should parse");
        assert_eq!(config["streamSettings"]["network"], "raw");
    }

    #[test]
    fn accepts_websocket_early_data_header_without_size() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=ws&eh=Sec-WebSocket-Protocol";
        let parsed = parse_config(config).expect("unused WebSocket early-data header should parse");
        let ws = &parsed["streamSettings"]["wsSettings"];
        assert_eq!(ws.get("maxEarlyData"), None);
        assert_eq!(ws.get("earlyDataHeaderName"), None);
    }

    #[test]
    fn supports_shadowsocks_sip003_plugins() {
        assert!(supported_ss_plugin("plugin", "obfs-local;obfs=http"));
        assert!(supported_ss_plugin(
            "plugin",
            "obfs-local;obfs=tls;obfs-host=example.com"
        ));
        assert!(supported_ss_plugin("plugin", "v2ray-plugin;tls"));
        assert!(supported_ss_plugin(
            "plugin",
            "v2ray-plugin;mode=websocket;tls=true;host=example.com;path=/ws;mux=false"
        ));
        assert!(!supported_ss_plugin("plugin", "unsupported-plugin"));
        assert!(supported_ss_plugin("plugin", "v2ray-plugin;mode=quic"));
        assert!(!supported_ss_plugin("plugin", "obfs-local;obfs=unknown"));
        assert!(!supported_ss_plugin(
            "plugin",
            "v2ray-plugin;tls=true;tls=false"
        ));
    }

    #[test]
    fn maps_vmess_boolean_tls_to_transport_security() {
        for (tls, expected) in [(true, "tls"), (false, "none")] {
            let payload = json!({
                "add": "example.com",
                "port": 443,
                "id": "00000000-0000-0000-0000-000000000001",
                "aid": 0,
                "scy": "auto",
                "net": "tcp",
                "tls": tls,
            });
            let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));
            let parsed = parse_config(&config).expect("VMess boolean TLS should parse");

            assert_eq!(parsed["streamSettings"]["security"], expected);
        }
    }

    #[test]
    fn maps_vmess_string_boolean_tls_to_transport_security() {
        for (tls, expected) in [("true", "tls"), ("false", "none"), (" tls ", "tls")] {
            let payload = json!({
                "add": "example.com",
                "port": 443,
                "id": "00000000-0000-0000-0000-000000000001",
                "aid": 0,
                "scy": "auto",
                "net": "tcp",
                "tls": tls,
            });
            let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));
            let parsed = parse_config(&config).expect("VMess string TLS boolean should parse");

            assert_eq!(parsed["streamSettings"]["security"], expected);
        }
    }

    #[test]
    fn cheaply_rejects_unknown_vmess_tls_values_before_core_validation() {
        let payload = json!({
            "add": "example.com",
            "port": 443,
            "id": "00000000-0000-0000-0000-000000000001",
            "aid": 0,
            "scy": "auto",
            "net": "tcp",
            "tls": "definitely-not-a-tls-mode",
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));

        assert!(!is_cheaply_supported_config(&config));
    }

    #[test]
    fn vmess_tcp_http_preserves_path_and_host() {
        let payload = json!({
            "add": "example.com",
            "port": 443,
            "id": "00000000-0000-0000-0000-000000000001",
            "aid": 0,
            "scy": "auto",
            "net": "tcp",
            "tls": "tls",
            "type": "http",
            "host": "origin.example",
            "path": "/proxy",
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));
        let parsed = parse_config(&config).expect("VMess should parse");

        assert_eq!(
            parsed["streamSettings"]["rawSettings"]["header"]["type"],
            "http"
        );
        assert_eq!(
            parsed["streamSettings"]["rawSettings"]["header"]["request"]["path"][0],
            "/proxy"
        );
        assert_eq!(
            parsed["streamSettings"]["rawSettings"]["header"]["request"]["headers"]["Host"][0],
            "origin.example"
        );
    }

    #[test]
    fn vmess_grpc_keeps_service_name_from_path() {
        let payload = json!({
            "add": "example.com",
            "port": 443,
            "id": "00000000-0000-0000-0000-000000000001",
            "net": "grpc",
            "tls": "tls",
            "type": "gun",
            "path": "TunService",
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));
        let parsed = parse_config(&config).expect("VMess gRPC should parse");

        assert_eq!(
            parsed["streamSettings"]["grpcSettings"]["serviceName"],
            "TunService"
        );
    }

    #[test]
    fn basic_proxy_endpoint_defaults_are_preserved() {
        assert_eq!(
            endpoint("socks5://127.0.0.1").expect("SOCKS endpoint"),
            ("127.0.0.1".to_string(), 1080)
        );
        assert_eq!(
            endpoint("http://127.0.0.1").expect("HTTP endpoint"),
            ("127.0.0.1".to_string(), 80)
        );
    }

    #[test]
    fn http_proxy_parser_uses_same_default_port_as_endpoint() {
        let parsed = parse_config("http://127.0.0.1").expect("HTTP proxy should parse");
        assert_eq!(parsed["settings"]["port"], 80);
    }

    #[test]
    fn hysteria2_endpoint_defaults_only_when_port_is_omitted() {
        assert_eq!(
            endpoint("hy2://password@proxy.example.com"),
            Some(("proxy.example.com".to_string(), 443))
        );
        assert!(endpoint("hy2://password@proxy.example.com:not-a-port").is_none());
        assert!(endpoint("hy2://password@proxy.example.com:0").is_none());
    }

    #[test]
    fn endpoint_defaults_match_proxy_parser() {
        assert_eq!(
            endpoint("http://127.0.0.1").expect("HTTP endpoint"),
            ("127.0.0.1".to_string(), 80)
        );
    }

    #[test]
    fn config_label_never_exposes_userinfo() {
        assert_eq!(
            config_label("trojan://secret-password@example.com:443"),
            "trojan://example.com:443"
        );
    }

    #[test]
    fn ipv6_endpoints_are_unbracketed_and_labels_bracketed_once() {
        assert_eq!(
            endpoint("trojan://secret@[2001:db8::1]:443"),
            Some(("2001:db8::1".to_string(), 443))
        );
        assert_eq!(
            config_label("trojan://secret@[2001:db8::1]:443"),
            "trojan://[2001:db8::1]:443"
        );

        let parsed =
            parse_config("trojan://secret@[2001:db8::1]:443").expect("IPv6 Trojan should parse");
        assert_eq!(parsed["settings"]["address"], "2001:db8::1");
    }

    #[test]
    fn hysteria2_endpoint_defaults_to_443() {
        assert_eq!(
            endpoint("hysteria2://password@example.com"),
            Some(("example.com".to_string(), 443))
        );
    }

    #[test]
    fn hysteria2_endpoint_uses_first_multi_port() {
        assert_eq!(
            endpoint("hy2://password@example.com:1234,5000-6000"),
            Some(("example.com".to_string(), 1234))
        );
    }

    #[test]
    fn parse_config_accepts_hysteria2_port_hopping() {
        let parsed = parse_config("hy2://password@example.com:1234,5000-5002")
            .expect("port-hopping Hysteria2 should reach parse_hy2");

        assert_eq!(parsed["settings"]["port"], 1234);
    }

    #[test]
    fn wireguard_ipv6_endpoint_is_bracketed() {
        let private_key = STANDARD.encode([7_u8; 32]);
        let public_key = STANDARD.encode([9_u8; 32]);
        let config =
            format!("wg://[2001:db8::1]:51820?privatekey={private_key}&publickey={public_key}");

        let parsed = parse_config(&config).expect("WireGuard IPv6 endpoint should parse");
        assert_eq!(
            parsed["settings"]["peers"][0]["endpoint"],
            "[2001:db8::1]:51820"
        );
    }

    #[test]
    fn wireguard_keys_with_unescaped_plus_survive_query_parsing() {
        let key = STANDARD.encode([0xfb_u8; 32]);
        assert!(key.contains('+'));

        let config = format!("wg://192.0.2.1:51820?privatekey={key}&publickey={key}");
        let parsed = parse_config(&config).expect("keys containing '+' should parse");

        assert_eq!(parsed["settings"]["secretKey"], key);
        assert_eq!(parsed["settings"]["peers"][0]["publicKey"], key);
    }

    #[test]
    fn vmess_endpoint_comes_from_decoded_payload() {
        let payload = json!({
            "add": "proxy.example",
            "port": 8443,
            "id": "00000000-0000-0000-0000-000000000001"
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));
        assert_eq!(
            endpoint(&config).expect("VMess endpoint"),
            ("proxy.example".to_string(), 8443)
        );
    }

    #[test]
    fn legacy_shadowsocks_links_have_an_endpoint_and_parse() {
        let config = format!(
            "ss://{}",
            STANDARD.encode("aes-256-gcm:secret@example.com:8388")
        );

        assert_eq!(endpoint(&config), Some(("example.com".to_string(), 8388)));

        let parsed = parse_config(&config).expect("legacy Shadowsocks should parse");
        assert_eq!(parsed["settings"]["method"], "aes-256-gcm");
        assert_eq!(parsed["settings"]["password"], "secret");
        assert_eq!(parsed["settings"]["port"], 8388);
    }

    #[test]
    fn sip002_shadowsocks_accepts_percent_encoded_padding() {
        let credentials = STANDARD.encode("aes-256-gcm:pw");
        let encoded = credentials.replace('=', "%3D");
        let config = format!("ss://{encoded}@example.com:8388");

        let parsed = parse_config(&config).expect("percent-encoded credentials should parse");
        assert_eq!(parsed["settings"]["password"], "pw");
    }

    #[test]
    fn ipv4_public_filter_rejects_special_purpose_ranges() {
        for address in ["192.88.99.1", "192.88.99.254"] {
            let ip: IpAddr = address.parse().expect("valid IPv4 address");
            assert!(!is_public_ip(&ip), "{address}");
        }

        for address in ["1.1.1.1", "93.184.216.34"] {
            let ip: IpAddr = address.parse().expect("valid IPv4 address");
            assert!(is_public_ip(&ip), "{address}");
        }
    }

    #[test]
    fn public_tcp_host_cache_normalizes_keys_and_expires_entries() {
        let mut cache = PublicTcpHostCache::new();
        let now = Instant::now();
        let address: IpAddr = "93.184.216.34".parse().expect("valid public address");

        remember_public_tcp_host_in(&mut cache, "Raw.GitHubusercontent.com.", 443, address, now);

        assert_eq!(
            cached_public_tcp_host_in(
                &mut cache,
                "raw.githubusercontent.com",
                443,
                now + Duration::from_secs(1),
            ),
            Some(address)
        );

        assert_eq!(
            cached_public_tcp_host_in(
                &mut cache,
                "raw.githubusercontent.com",
                443,
                now + PUBLIC_TCP_HOST_CACHE_TTL,
            ),
            None
        );
        assert!(cache.is_empty());
    }

    #[test]
    fn public_tcp_host_cache_rejects_non_public_addresses() {
        let mut cache = PublicTcpHostCache::new();
        let now = Instant::now();
        let address: IpAddr = "127.0.0.1".parse().expect("valid loopback address");

        remember_public_tcp_host_in(&mut cache, "localhost", 443, address, now);

        assert!(cache.is_empty());
    }

    #[test]
    fn public_tcp_host_cache_stays_bounded() {
        let mut cache = PublicTcpHostCache::new();
        let now = Instant::now();
        let address: IpAddr = "93.184.216.34".parse().expect("valid public address");

        for index in 0..MAX_PUBLIC_TCP_HOST_CACHE_ENTRIES {
            remember_public_tcp_host_in(
                &mut cache,
                &format!("host-{index}.example"),
                443,
                address,
                now,
            );
        }
        remember_public_tcp_host_in(&mut cache, "one-more.example", 443, address, now);

        assert_eq!(cache.len(), MAX_PUBLIC_TCP_HOST_CACHE_ENTRIES);
        assert_eq!(
            cached_public_tcp_host_in(&mut cache, "one-more.example", 443, now,),
            None
        );
    }

    #[test]
    fn ipv6_public_filter_rejects_reserved_and_special_purpose_ranges() {
        for address in [
            "100::1",
            "100:0:0:1::1",
            "2001:0::1",
            "2001:2::1",
            "2001:10::1",
            "2001:20::1",
            "2001:db8::1",
            "2002::1",
            "2002:0a00:0001::1",
            "3fff::1",
            "4000::1",
            "5f00::1",
            "fc00::1",
            "fe80::1",
        ] {
            let ip: IpAddr = address.parse().expect("valid IPv6 address");
            assert!(!is_public_ip(&ip), "{address}");
        }

        for address in ["2001:4860:4860::8888", "2606:4700:4700::1111"] {
            let ip: IpAddr = address.parse().expect("valid IPv6 address");
            assert!(is_public_ip(&ip), "{address}");
        }
    }

    #[test]
    fn retry_after_is_conservative_and_bounded() {
        let mut headers = HeaderMap::new();

        headers.insert("retry-after", HeaderValue::from_static("30"));
        assert_eq!(rate_limit_wait(&headers), Duration::from_secs(30));

        headers.insert("retry-after", HeaderValue::from_static("0"));
        assert_eq!(rate_limit_wait(&headers), RATE_LIMIT_MIN_WAIT);

        headers.insert("retry-after", HeaderValue::from_static("900"));
        assert_eq!(rate_limit_wait(&headers), RATE_LIMIT_MAX_WAIT);

        headers.insert("retry-after", HeaderValue::from_static("invalid"));
        assert_eq!(rate_limit_wait(&headers), RATE_LIMIT_DEFAULT_WAIT);
    }

    #[test]
    fn invalid_timeouts_are_reported_not_replaced() {
        assert!(client_for_port(1080, 0.0, false).is_err());
        assert!(client_for_port(1080, f64::NAN, false).is_err());
        assert!(client_for_port(1080, 3.0, false).is_ok());
        assert!(timeout_duration(f64::MAX).is_err());
    }

    #[test]
    fn cheap_compatibility_accepts_plain_vless_tcp() {
        assert!(is_cheaply_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?encryption=none&type=tcp"
        ));
    }

    #[test]
    fn cheap_compatibility_accepts_socks4_and_socks4a() {
        assert!(is_cheaply_supported_config("socks4://example.com:1080"));
        assert!(is_cheaply_supported_config("socks4a://example.com:1080"));
        assert!(is_light_consumer_compatible("socks4://example.com:1080"));
        assert!(is_light_consumer_compatible("socks4a://example.com:1080"));
    }

    #[test]
    fn unsupported_security_context_preserves_invalid_empty_normalizations() {
        for security in [".", "..", "%20", "%20%20"] {
            let config = format!("trojan://secret@example.com:443?type=tcp&security={security}");
            assert_eq!(
                cheap_compatibility_rejection_reason(&config),
                Some("unsupported-security"),
                "{security}"
            );

            let context = cheap_compatibility_rejection_context(&config, "unsupported-security");
            assert_eq!(context.security, "other", "{security}");
            assert_eq!(context.detail, "security=other", "{security}");
        }
    }

    #[test]
    fn rejection_context_is_sanitized_and_identifies_hysteria_transport_candidates() {
        let config =
            "vless://private-user@example.com:443?type=hysteria&security=tls&token=secret-value";
        assert_eq!(
            cheap_compatibility_rejection_reason(config),
            Some("unsupported-transport")
        );
        let context = cheap_compatibility_rejection_context(config, "unsupported-transport");

        assert_eq!(context.scheme, "vless");
        assert_eq!(context.transport, "hysteria");
        assert_eq!(context.security, "tls");
        assert_eq!(context.detail, "transport=unsupported");
        let serialized = format!("{context:?}");
        for secret in ["private-user", "example.com", "secret-value"] {
            assert!(!serialized.contains(secret));
        }
    }

    #[test]
    fn rejection_context_classifies_vmess_reality_without_logging_payload_values() {
        let payload = serde_json::json!({
            "add": "private.example.com",
            "port": "443",
            "id": "secret-uuid",
            "net": "tcp",
            "tls": "reality"
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));
        assert_eq!(
            cheap_compatibility_rejection_reason(&config),
            Some("unsupported-vmess-tls")
        );

        let context = cheap_compatibility_rejection_context(&config, "unsupported-vmess-tls");
        assert_eq!(context.scheme, "vmess");
        assert_eq!(context.transport, "raw");
        assert_eq!(context.security, "reality");
        assert_eq!(context.detail, "vmess-tls=reality");
        let serialized = format!("{context:?}");
        assert!(!serialized.contains("private.example.com"));
        assert!(!serialized.contains("secret-uuid"));
    }

    #[test]
    fn rejection_context_reports_shadowsocks_plugin_family_not_plugin_values() {
        let config =
            "ss://method:secret-password@example.com:443/?plugin=custom-plugin;secret-option=value";
        assert_eq!(
            cheap_compatibility_rejection_reason(config),
            Some("unsupported-shadowsocks-plugin")
        );
        let context =
            cheap_compatibility_rejection_context(config, "unsupported-shadowsocks-plugin");
        assert_eq!(context.scheme, "shadowsocks");
        assert_eq!(context.detail, "plugin=other");
        let serialized = format!("{context:?}");
        for secret in [
            "secret-password",
            "example.com",
            "custom-plugin",
            "secret-option",
        ] {
            assert!(!serialized.contains(secret));
        }
    }

    #[test]
    fn cheap_compatibility_accepts_supported_v2ray_plugin_client_options() {
        for plugin in [
            "v2ray-plugin;mode=quic;host=example.com",
            "v2ray-plugin;mode=websocket;mux=8;host=example.com",
            "v2ray-plugin;mode=websocket;loglevel=warning;tls;path=/ws",
        ] {
            let config = format!(
                "ss://YWVzLTI1Ni1nY206cGFzc3dvcmQ@example.com:443/?plugin={}",
                urlencoding(plugin)
            );
            assert_eq!(
                cheap_compatibility_rejection_reason(&config),
                None,
                "{plugin}"
            );
            assert!(is_cheaply_supported_config(&config), "{plugin}");
        }
    }

    #[test]
    fn cheap_compatibility_accepts_v2ray_plugin_custom_certificates() {
        for plugin in [
            "v2ray-plugin;mode=websocket;cert=/etc/ssl/client.pem",
            "v2ray-plugin;mode=websocket;certRaw=-----BEGIN CERTIFICATE-----",
        ] {
            let config = format!(
                "ss://YWVzLTI1Ni1nY206cGFzc3dvcmQ@example.com:443/?plugin={}",
                urlencoding(plugin)
            );
            assert_eq!(
                cheap_compatibility_rejection_reason(&config),
                None,
                "{plugin}"
            );
            assert!(is_cheaply_supported_config(&config), "{plugin}");
        }
    }

    #[test]
    fn cheap_compatibility_accepts_supported_simple_obfs_client_options() {
        for plugin in [
            "obfs-local;obfs=http;obfs-host=example.com;obfs-uri=/index.html",
            "obfs-local;obfs=tls;obfs-host=example.com;fast-open;mptcp",
        ] {
            let config = format!(
                "ss://YWVzLTI1Ni1nY206cGFzc3dvcmQ@example.com:443/?plugin={}",
                urlencoding(plugin)
            );
            assert_eq!(
                cheap_compatibility_rejection_reason(&config),
                None,
                "{plugin}"
            );
            assert!(is_cheaply_supported_config(&config), "{plugin}");
        }
    }

    #[test]
    fn cheap_compatibility_reports_stable_rejection_reasons() {
        assert_eq!(
            cheap_compatibility_rejection_reason(
                "vless://00000000-0000-0000-0000-000000000001@example.com:443?type=madeup"
            ),
            Some("unsupported-transport")
        );
        assert_eq!(
            cheap_compatibility_rejection_reason(
                "vless://00000000-0000-0000-0000-000000000001@example.com:443?flow=legacy-flow"
            ),
            Some("unsupported-flow")
        );
        assert_eq!(
            cheap_compatibility_rejection_reason("hy2://example.com:443"),
            Some("invalid-hysteria2-endpoint-or-auth")
        );
    }

    #[test]
    fn shadowsocks_plugin_diagnostics_explain_rejections_without_values() {
        let diagnostic = compatibility_shadowsocks_plugin_diagnostics(
            "v2ray-plugin;mode=invalid;tls;secret-option=private-value;mode=quic",
        );
        assert_eq!(diagnostic["category"], "v2ray-plugin");
        assert_eq!(diagnostic["supported"], false);
        assert_eq!(
            diagnostic["option_names"],
            json!(["mode", "tls", "secret-option"])
        );
        assert_eq!(diagnostic["invalid_options"], json!(["mode"]));
        assert_eq!(diagnostic["unsupported_options"], json!(["secret-option"]));
        assert_eq!(diagnostic["duplicate_options"], json!(["mode"]));
        let serialized = diagnostic.to_string();
        assert!(!serialized.contains("private-value"));
        assert!(!serialized.contains("mode=invalid"));
    }

    #[test]
    fn cheap_compatibility_rejects_vless_none_transport() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?type=none";
        assert_eq!(
            cheap_compatibility_rejection_reason(config),
            Some("unsupported-transport")
        );
        assert!(!is_cheaply_supported_config(config));
        assert!(!is_light_consumer_compatible(config));
    }

    #[test]
    fn cheap_compatibility_accepts_security_provider_suffixes_and_trailing_markers() {
        for security in [
            "tls%40freenettir",
            "tls%3D",
            "tls...",
            "tls%26alpn=h2",
            "tls%5Cu0026alpn=h2",
            "tl%E2%80%A6",
        ] {
            let config = format!("trojan://password@example.com:443?security={security}&type=tcp");
            assert_eq!(
                cheap_compatibility_rejection_reason(&config),
                None,
                "{security}"
            );
            assert!(is_cheaply_supported_config(&config), "{security}");
            assert!(is_light_consumer_compatible(&config), "{security}");
            let parsed = parse_config(&config).expect("TLS with provider suffix should parse");
            assert_eq!(parsed["streamSettings"]["security"], "tls", "{security}");
        }
    }

    #[test]
    fn cheap_compatibility_repairs_escaped_query_suffixes() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls%5Cu0026alpn=h2%26type=grpc%5Cu0026serviceName=svc";
        assert_eq!(cheap_compatibility_rejection_reason(config), None);
        assert!(is_light_consumer_compatible(config));
        let parsed = parse_config(config).expect("escaped query separators should be repaired");
        assert_eq!(parsed["streamSettings"]["security"], "tls");
        assert_eq!(parsed["streamSettings"]["network"], "grpc");
        assert_eq!(
            parsed["streamSettings"]["grpcSettings"]["serviceName"],
            "svc"
        );
    }

    #[test]
    fn cheap_compatibility_accepts_repeated_supported_vless_flow_suffixes() {
        for (flow, expected) in [
            ("xtls-rprx-vision-udp443-udp443", "xtls-rprx-vision-udp443"),
            (
                "xtls-rprx-vision-udp443-udp443-udp443",
                "xtls-rprx-vision-udp443",
            ),
        ] {
            let config = format!(
                "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=tcp&flow={flow}"
            );
            assert_eq!(
                cheap_compatibility_rejection_reason(&config),
                None,
                "{flow}"
            );
            assert!(is_light_consumer_compatible(&config), "{flow}");
            let parsed = parse_config(&config).expect("recognized duplicated flow should parse");
            assert_eq!(parsed["settings"]["flow"], expected);
        }
    }

    #[test]
    fn cheap_compatibility_rejects_orphan_vless_flow_suffix() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=tcp&flow=-udp443";
        assert_eq!(
            cheap_compatibility_rejection_reason(config),
            Some("unsupported-flow")
        );
        assert!(!is_light_consumer_compatible(config));
        assert!(parse_config(config).is_err());
    }

    #[test]
    fn cheap_compatibility_accepts_common_transport_aliases() {
        for (transport, expected) in [
            ("websocket", "ws"),
            ("http-upgrade", "httpupgrade"),
            ("grpc%26serviceName=vless", "grpc"),
            ("ws%5Cu0026path=%2Fws", "ws"),
            ("xhttp%5Cu0026mode=auto", "xhttp"),
            ("ws...", "ws"),
            ("tcp%E2%80%A6", "raw"),
            ("tcp%23provider@oneclickvpnkeys", "raw"),
            ("tcp@freenettir", "raw"),
            ("tcp¬e=volt____network", "raw"),
            ("xhttpÂ¬e=@FreeOnlineVPN", "xhttp"),
            ("tcp?type=tcp", "raw"),
            ("tcp:443", "raw"),
            ("xhttp@freenettir", "xhttp"),
            ("ws@freenettir", "ws"),
        ] {
            let config = format!(
                "vless://00000000-0000-0000-0000-000000000001@example.com:443?type={transport}"
            );
            assert_eq!(
                cheap_compatibility_rejection_reason(&config),
                None,
                "{transport}"
            );
            let parsed = parse_config(&config).expect("recognized transport alias should parse");
            assert_eq!(parsed["streamSettings"]["network"], expected);
        }

        let malformed = "vless://00000000-0000-0000-0000-000000000001@example.com:443?type=...";
        assert_eq!(
            cheap_compatibility_rejection_reason(malformed),
            Some("unsupported-transport")
        );
    }

    #[test]
    fn cheap_compatibility_accepts_supported_mkcp_and_rejects_legacy_obfuscation() {
        for config in [
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=kcp",
            "trojan://password@example.com:443?security=tls&type=mkcp",
        ] {
            assert!(is_cheaply_supported_config(config), "{config}");
        }

        assert!(!is_cheaply_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=kcp&headerType=wechat-video"
        ));
        assert!(!is_cheaply_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=kcp&seed=legacy"
        ));
        assert!(!is_cheaply_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=reality&type=kcp&pbk=key"
        ));
        assert!(is_light_consumer_compatible(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=kcp"
        ));
    }

    #[test]
    fn parses_mkcp_to_xray_kcp_settings() {
        let parsed = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=kcp",
        )
        .expect("mKCP should be represented for Xray validation");

        assert_eq!(parsed["streamSettings"]["network"], "kcp");
        assert_eq!(
            parsed["streamSettings"]["kcpSettings"],
            serde_json::json!({})
        );
        assert!(is_locally_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=kcp"
        ));

        let tuned = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=mkcp&mtu=1200&tti=30&uplinkCapacity=10&downlinkCapacity=100&cwndMultiplier=2&maxSendingWindow=2097152",
        )
        .expect("supported mKCP tuning parameters should be preserved");
        assert_eq!(tuned["streamSettings"]["kcpSettings"]["mtu"], 1200);
        assert_eq!(tuned["streamSettings"]["kcpSettings"]["tti"], 30);
        assert_eq!(tuned["streamSettings"]["kcpSettings"]["uplinkCapacity"], 10);
        assert_eq!(
            tuned["streamSettings"]["kcpSettings"]["downlinkCapacity"],
            100
        );
        assert_eq!(tuned["streamSettings"]["kcpSettings"]["cwndMultiplier"], 2);
        assert_eq!(
            tuned["streamSettings"]["kcpSettings"]["maxSendingWindow"],
            2097152
        );
        assert!(is_cheaply_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=kcp&mtu=1200&tti=30"
        ));
        assert_eq!(
            cheap_compatibility_rejection_reason(
                "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=kcp&mtu=2000"
            ),
            Some("invalid-kcp-parameters")
        );
        assert_eq!(
            cheap_compatibility_rejection_reason(
                "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=kcp&congestion=true"
            ),
            Some("invalid-kcp-parameters")
        );
    }

    #[test]
    fn vmess_mkcp_settings_are_preserved_and_screened() {
        let payload = serde_json::json!({
            "v": "2",
            "add": "example.com",
            "port": "443",
            "id": "00000000-0000-0000-0000-000000000001",
            "net": "mkcp",
            "type": "none",
            "mtu": 1200,
            "tti": 30,
            "uplinkCapacity": 10,
            "downlinkCapacity": 100
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));
        let parsed = parse_config(&config).expect("VMess mKCP settings should parse");

        assert_eq!(parsed["streamSettings"]["kcpSettings"]["mtu"], 1200);
        assert_eq!(parsed["streamSettings"]["kcpSettings"]["tti"], 30);
        assert_eq!(
            parsed["streamSettings"]["kcpSettings"]["uplinkCapacity"],
            10
        );
        assert_eq!(
            parsed["streamSettings"]["kcpSettings"]["downlinkCapacity"],
            100
        );
        assert!(is_cheaply_supported_config(&config));
        assert!(is_light_consumer_compatible(&config));
    }

    #[test]
    fn cheap_compatibility_accepts_valid_tuic_and_rejects_invalid_tuic_options() {
        let config = "tuic://00000000-0000-0000-0000-000000000001:secret@example.com:443?congestion_control=bbr&udp_relay_mode=quic&sni=example.com";
        assert_eq!(cheap_compatibility_rejection_reason(config), None);
        assert!(is_light_consumer_compatible(config));
        assert!(is_locally_supported_config(config));
        assert!(is_supported_tuic_config(&format!("{config}&heartbeat=30s")));
        assert!(!is_supported_tuic_config(&format!(
            "{config}&heartbeat=invalid"
        )));

        assert_eq!(
            cheap_compatibility_rejection_reason(
                "tuic://00000000-0000-0000-0000-000000000001:secret@example.com:443?congestion_control=invalid"
            ),
            Some("invalid-tuic-config")
        );
        assert_eq!(
            cheap_compatibility_rejection_reason("tuic://not-a-uuid:secret@example.com:443"),
            Some("invalid-tuic-config")
        );
    }

    #[test]
    fn cheap_compatibility_normalizes_boolean_vmess_tls_aliases() {
        let payload = serde_json::json!({
            "v": "2",
            "add": "example.com",
            "port": "443",
            "id": "00000000-0000-0000-0000-000000000001",
            "net": "tcp",
            "tls": "1"
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));

        assert!(is_cheaply_supported_config(&config));
        let parsed = parse_config(&config).expect("VMess TLS alias should parse");
        assert_eq!(parsed["streamSettings"]["security"], "tls");
    }

    #[test]
    fn cheap_compatibility_accepts_alternate_reality_public_key_names() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=reality&type=tcp&public_key=public-key&sni=example.com";
        assert_eq!(cheap_compatibility_rejection_reason(config), None);
        let parsed = parse_config(config).expect("alternate Reality public key name should parse");
        assert_eq!(
            parsed["streamSettings"]["realitySettings"]["publicKey"],
            "public-key"
        );
    }

    #[test]
    fn reality_is_not_silently_downgraded_on_unsupported_transports() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=reality&type=ws&pbk=public-key&sni=example.com";
        assert_eq!(
            cheap_compatibility_rejection_reason(config),
            Some("incompatible-security-transport")
        );
        assert!(parse_config(config).is_err());
        assert!(!is_light_consumer_compatible(config));
    }

    #[test]
    fn reality_aliases_are_preserved_for_local_and_light_consumers() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=reality&type=tcp&public_key=public-key&short_id=abcd&server_name=cover.example.com";

        assert_eq!(cheap_compatibility_rejection_reason(config), None);
        assert!(is_light_consumer_compatible(config));

        let parsed = parse_config(config).expect("Reality aliases should parse");
        assert_eq!(
            parsed["streamSettings"]["realitySettings"]["serverName"],
            "cover.example.com"
        );
        assert_eq!(
            parsed["streamSettings"]["realitySettings"]["shortId"],
            "abcd"
        );
    }

    #[test]
    fn cheap_compatibility_accepts_vmess_tls_none_alias() {
        let payload = serde_json::json!({
            "v": "2",
            "add": "example.com",
            "port": "443",
            "id": "00000000-0000-0000-0000-000000000001",
            "net": "tcp",
            "tls": "none"
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));

        assert!(is_cheaply_supported_config(&config));
        let parsed = parse_config(&config).expect("VMess no-TLS alias should parse");
        assert_eq!(parsed["streamSettings"]["security"], "none");
    }

    #[test]
    fn cheap_compatibility_accepts_singbox_quic_subset() {
        let config =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none&type=quic";
        assert!(is_cheaply_supported_config(config));
        assert!(is_light_consumer_compatible(config));
        assert!(is_locally_supported_config(config));

        let parsed = parse_config(config).expect("QUIC should map into the shared transport model");
        assert_eq!(parsed["streamSettings"]["network"], "quic");
        assert_eq!(
            parsed["streamSettings"]["quicSettings"],
            serde_json::json!({})
        );

        assert_eq!(
            cheap_compatibility_rejection_reason(
                "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=none&type=quic&quicSecurity=aes-128-gcm&key=secret"
            ),
            Some("unsupported-quic-encryption")
        );
        assert!(!is_cheaply_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=reality&type=quic&pbk=key&sni=example.com"
        ));
    }

    #[test]
    fn cheap_compatibility_accepts_vmess_quic_without_legacy_parameters() {
        let payload = serde_json::json!({
            "v": "2",
            "add": "example.com",
            "port": "443",
            "id": "00000000-0000-0000-0000-000000000001",
            "net": "quic",
            "type": "none",
            "tls": "tls"
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));

        assert!(is_cheaply_supported_config(&config));
        assert!(is_light_consumer_compatible(&config));
        assert!(is_locally_supported_config(&config));
    }

    #[test]
    fn cheap_compatibility_accepts_vmess_tcp_transport_with_provider_suffix() {
        let payload = serde_json::json!({
            "v": "2",
            "add": "example.com",
            "port": "443",
            "id": "00000000-0000-0000-0000-000000000001",
            "aid": "0",
            "net": "tcp#90@oneclickvpnkeys",
            "type": "none",
            "tls": ""
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));

        assert_eq!(cheap_compatibility_rejection_reason(&config), None);
        assert!(is_cheaply_supported_config(&config));
        assert!(is_light_consumer_compatible(&config));
        let parsed = parse_config(&config).expect("VMess TCP with provider suffix should parse");
        assert_eq!(parsed["streamSettings"]["network"], "raw");
    }

    #[test]
    fn cheap_compatibility_defaults_unsupported_vmess_networks_to_tcp() {
        for network in ["none", "udp", "auto", "madeup"] {
            let payload = serde_json::json!({
                "v": "2",
                "add": "example.com",
                "port": "443",
                "id": "00000000-0000-0000-0000-000000000001",
                "net": network,
                "type": "none",
                "tls": ""
            });
            let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));

            assert_eq!(
                cheap_compatibility_rejection_reason(&config),
                None,
                "{network}"
            );
            assert!(is_cheaply_supported_config(&config), "{network}");
            assert!(is_light_consumer_compatible(&config), "{network}");
            let parsed =
                parse_config(&config).expect("unsupported VMess network should default to TCP");
            assert_eq!(parsed["streamSettings"]["network"], "raw", "{network}");
            assert!(is_locally_supported_config(&config), "{network}");
        }
    }

    #[test]
    fn cheap_compatibility_treats_empty_vmess_network_as_tcp_default() {
        let payload = serde_json::json!({
            "v": "2",
            "add": "example.com",
            "port": "443",
            "id": "00000000-0000-0000-0000-000000000001",
            "net": ""
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));

        assert_eq!(cheap_compatibility_rejection_reason(&config), None);
        let parsed = parse_config(&config).expect("empty VMess network should use TCP");
        assert_eq!(parsed["streamSettings"]["network"], "raw");
        assert!(is_locally_supported_config(&config));
    }

    #[test]
    fn cheap_compatibility_accepts_standard_vmess_tcp_with_none_header() {
        let payload = serde_json::json!({
            "v": "2",
            "add": "example.com",
            "port": "443",
            "id": "00000000-0000-0000-0000-000000000001",
            "aid": "0",
            "scy": "auto",
            "net": "tcp",
            "type": "none",
            "tls": ""
        });
        let config = format!("vmess://{}", STANDARD.encode(payload.to_string()));

        assert_eq!(cheap_compatibility_rejection_reason(&config), None);
        assert!(is_cheaply_supported_config(&config));
        assert!(is_light_consumer_compatible(&config));
        let parsed = parse_config(&config).expect("standard VMess TCP link should parse");
        assert_eq!(parsed["streamSettings"]["network"], "raw");
        assert!(is_locally_supported_config(&config));
    }

    #[test]
    fn cheap_compatibility_rejects_unsupported_vless_transport() {
        assert!(!is_cheaply_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?type=madeup"
        ));
    }

    #[test]
    fn cheap_compatibility_normalizes_vless_flow_and_ignores_trojan_flow() {
        let vless =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?flow=XTLS-RPRX-VISION";
        assert_eq!(cheap_compatibility_rejection_reason(vless), None);
        let parsed = parse_config(vless).expect("case-insensitive VLESS flow should parse");
        assert_eq!(parsed["settings"]["flow"], "xtls-rprx-vision");

        let trojan = "trojan://secret@example.com:443?security=tls&flow=legacy-flow";
        assert_eq!(cheap_compatibility_rejection_reason(trojan), None);
        assert!(parse_config(trojan).is_ok());
    }

    #[test]
    fn cheap_compatibility_treats_explicit_vless_flow_none_as_unset() {
        let config =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?type=ws&security=tls&flow=none";

        assert_eq!(cheap_compatibility_rejection_reason(config), None);
        assert!(is_cheaply_supported_config(config));
        assert!(is_light_consumer_compatible(config));
        assert!(is_locally_supported_config(config));

        let parsed = parse_config(config).expect("flow=none should behave like an unset flow");
        assert_eq!(
            parsed["settings"]
                .get("flow")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            ""
        );
    }

    #[test]
    fn cheap_compatibility_rejects_unsupported_vless_flow() {
        assert!(!is_cheaply_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?flow=xtls-rprx-vision-legacy"
        ));
        assert!(is_cheaply_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?flow=xtls-rprx-vision"
        ));
        assert!(is_cheaply_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?flow=xtls-rprx-vision-udp443"
        ));
    }

    #[test]
    fn cheap_compatibility_rejects_hysteria2_without_password() {
        assert!(!is_cheaply_supported_config("hy2://example.com:443"));
    }

    #[test]
    fn cheap_compatibility_accepts_mihomo_hysteria_v1_protocols_but_keeps_singbox_restricted() {
        for protocol in ["udp", "wechat-video", "faketcp"] {
            let config = format!(
                "hysteria://password@example.com:443?protocol={protocol}&upmbps=100&downmbps=100"
            );
            assert_eq!(
                cheap_compatibility_rejection_reason(&config),
                None,
                "{protocol}"
            );
        }

        let alias =
            "hysteria://password@example.com:443?obfs-protocol=faketcp&upmbps=100&downmbps=100";
        assert_eq!(cheap_compatibility_rejection_reason(alias), None);
        assert!(!is_locally_supported_config(alias));

        let conflicting_aliases = "hysteria://password@example.com:443?protocol=udp&obfs-protocol=faketcp&upmbps=100&downmbps=100";
        assert_eq!(
            cheap_compatibility_rejection_reason(conflicting_aliases),
            None
        );
        assert!(!is_locally_supported_config(conflicting_aliases));

        let unsupported =
            "hysteria://password@example.com:443?protocol=tcp&upmbps=100&downmbps=100";
        assert_eq!(
            cheap_compatibility_rejection_reason(unsupported),
            Some("unsupported-hysteria-transport")
        );
    }

    #[test]
    fn cheap_compatibility_preserves_trojan_username_fallback() {
        assert!(is_cheaply_supported_config(
            "trojan://user:@example.com:443?security=tls"
        ));
    }

    #[test]
    fn cheap_compatibility_keeps_passwordless_http_proxy() {
        assert!(is_cheaply_supported_config(
            "socks5://user@example.com:1080"
        ));
    }

    #[test]
    fn cheap_compatibility_accepts_percent_encoded_plain_sip002_credentials() {
        let config = "ss://aes-256-gcm%3Apass%40word@example.com:8388";

        assert_eq!(cheap_compatibility_rejection_reason(config), None);
        let parsed = parse_config(config).expect("percent-encoded SIP002 credentials should parse");
        assert_eq!(parsed["settings"]["method"], "aes-256-gcm");
        assert_eq!(parsed["settings"]["password"], "pass@word");
    }

    #[test]
    fn cheap_compatibility_rejects_percent_encoded_empty_sip002_password() {
        let config = "ss://aes-256-gcm%3A@example.com:8388";
        assert_eq!(
            cheap_compatibility_rejection_reason(config),
            Some("missing-shadowsocks-credential")
        );
        let context =
            cheap_compatibility_rejection_context(config, "missing-shadowsocks-credential");
        assert_eq!(context.detail, "credential=missing");
        assert!(!format!("{context:?}").contains("password="));
    }

    #[test]
    fn cheap_compatibility_rejects_empty_sip002_shadowsocks_password() {
        assert!(!is_cheaply_supported_config(
            "ss://YWVzLTI1Ni1nY206@example.com:8388"
        ));
        assert!(is_cheaply_supported_config(
            "ss://YWVzLTI1Ni1nY206cGFzcw==@example.com:8388"
        ));
    }

    #[test]
    fn cheap_compatibility_rejects_empty_legacy_shadowsocks_password() {
        assert!(!is_cheaply_supported_config(
            "ss://YWVzLTI1Ni1nY206QGV4YW1wbGUuY29tOjgzODg="
        ));
    }

    #[test]
    fn light_consumer_accepts_plain_vless_tcp() {
        assert!(is_light_consumer_compatible(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?encryption=none&type=tcp"
        ));
    }

    #[test]
    fn light_consumer_accepts_common_vless_reality() {
        assert!(is_light_consumer_compatible(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?encryption=none&security=reality&type=tcp&flow=xtls-rprx-vision&pbk=public-key&sni=www.example.com&fp=chrome"
        ));
    }

    #[test]
    fn light_consumer_rejects_vless_xhttp() {
        assert!(!is_light_consumer_compatible(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?encryption=none&security=tls&type=xhttp"
        ));
    }

    #[test]
    fn light_consumer_rejects_vless_websocket_early_data() {
        assert!(!is_light_consumer_compatible(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=ws&path=/proxy&ed=2560"
        ));
    }

    #[test]
    fn light_consumer_rejects_vmess_legacy_http_transport() {
        let payload = serde_json::json!({
            "add": "example.com",
            "port": 443,
            "id": "00000000-0000-0000-0000-000000000001",
            "net": "tcp",
            "type": "http",
        });
        let encoded = STANDARD.encode(payload.to_string());
        assert!(!is_light_consumer_compatible(&format!("vmess://{encoded}")));
    }

    #[test]
    fn light_consumer_accepts_vmess_websocket() {
        let payload = serde_json::json!({
            "add": "example.com",
            "port": 443,
            "id": "00000000-0000-0000-0000-000000000001",
            "net": "ws",
            "path": "/proxy",
            "tls": "tls",
            "type": "none",
        });
        let encoded = STANDARD.encode(payload.to_string());
        assert!(is_light_consumer_compatible(&format!("vmess://{encoded}")));
    }

    #[test]
    fn light_consumer_rejects_shadowsocks_plugins() {
        assert!(!is_light_consumer_compatible(
            "ss://aes-256-gcm:password@example.com:8388?plugin=obfs-local;obfs=http"
        ));
        assert!(is_light_consumer_compatible(
            "ss://aes-256-gcm:password@example.com:8388"
        ));
    }

    #[test]
    fn light_consumer_rejects_hysteria2_port_hopping() {
        assert!(!is_light_consumer_compatible(
            "hy2://password@example.com:443,5000-5002?sni=example.com"
        ));
    }

    #[test]
    fn light_consumer_rejects_advanced_vless_extensions() {
        assert!(!is_light_consumer_compatible(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=tcp&ech=YWJj"
        ));
    }

    #[test]
    fn local_compatibility_accepts_plain_vless_tcp() {
        assert!(is_locally_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?encryption=none&type=tcp"
        ));
    }

    #[test]
    fn local_compatibility_rejects_unsupported_vless_transport() {
        assert!(!is_locally_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?type=madeup"
        ));
    }

    #[test]
    fn local_compatibility_rejects_unsupported_vless_flow() {
        assert!(!is_locally_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?flow=xtls-rprx-vision-legacy"
        ));
    }

    #[test]
    fn cheap_compatibility_accepts_supported_vless_flow() {
        assert!(is_locally_supported_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?flow=xtls-rprx-vision"
        ));
    }

    #[test]
    fn local_compatibility_rejects_hysteria2_without_password() {
        assert!(!is_locally_supported_config("hy2://example.com:443"));
    }

    #[test]
    fn light_consumer_rejects_unsupported_vmess_mode() {
        let mut payload = serde_json::json!({
            "v": "2",
            "add": "example.com",
            "port": "443",
            "id": "00000000-0000-0000-0000-000000000001",
            "net": "tcp",
            "mode": "gun"
        });
        let supported = format!("vmess://{}", STANDARD.encode(payload.to_string()));
        assert!(is_light_consumer_compatible(&supported));

        payload["mode"] = serde_json::Value::String("origin".to_string());
        let unsupported = format!("vmess://{}", STANDARD.encode(payload.to_string()));
        assert!(!is_light_consumer_compatible(&unsupported));
    }

    #[test]
    fn light_consumer_rejects_unsupported_hysteria2_options() {
        let base = "hy2://password@example.com:443";
        assert!(is_light_consumer_compatible(base));

        for option in ["pinSHA256=AA:BB:CC:DD", "ech=YWJj", "insecure=1"] {
            assert!(
                !is_light_consumer_compatible(&format!("{base}?{option}")),
                "{option}"
            );
        }
    }

    #[test]
    fn local_compatibility_keeps_legacy_hysteria_for_special_handling() {
        assert!(is_locally_supported_config(
            "hysteria://example.com:443?upmbps=100&downmbps=100"
        ));
        assert!(!is_locally_supported_config(
            "hysteria://example.com:443?protocol=tcp&upmbps=100&downmbps=100"
        ));
        assert!(!is_locally_supported_config(
            "hysteria://example.com:443?upmbps=0&downmbps=100"
        ));
    }

    #[test]
    fn local_compatibility_rejects_empty_shadowsocks_password() {
        assert!(!is_locally_supported_config(
            "ss://aes-256-gcm:@example.com:8388"
        ));
        assert!(is_locally_supported_config(
            "ss://aes-256-gcm:pass@example.com:8388"
        ));
    }

    #[test]
    fn parses_standard_trojan_password() {
        let config = parse_trojan(
            "trojan://MiTiVPN@167.82.96.58:443?type=ws&security=tls&sni=ssl.fastly.com",
        )
        .expect("standard Trojan URI should parse");

        assert_eq!(config["settings"]["password"], "MiTiVPN");
    }

    #[test]
    fn parses_percent_encoded_trojan_password() {
        let config = parse_trojan(
            "trojan://%4D%49%54%49%56%50%4E@104.26.14.137:2096?type=ws&security=tls&sni=de-ms.App-Cloud.ir",
        )
        .expect("percent-encoded Trojan URI should parse");

        assert_eq!(config["settings"]["password"], "MITIVPN");
    }

    #[test]
    fn parses_trojan_user_password_form() {
        let config = parse_trojan("trojan://user:secret@127.0.0.1:443?security=tls")
            .expect("user/password Trojan URI should parse");

        assert_eq!(config["settings"]["password"], "secret");
    }

    #[test]
    fn urlencoding_escapes_reserved_and_non_ascii_bytes() {
        assert_eq!(urlencoding("a b/c?é"), "a%20b%2Fc%3F%C3%A9");
    }

    #[test]
    fn defaults_trojan_to_tls_when_security_is_omitted() {
        let config = parse_trojan("trojan://user:secret@example.com:443?sni=example.com")
            .expect("Trojan without an explicit security mode should parse");

        assert_eq!(config["streamSettings"]["security"], "tls");
        assert_eq!(
            config["streamSettings"]["tlsSettings"]["serverName"],
            "example.com"
        );
    }

    #[test]
    fn defaults_trojan_to_tls_when_security_is_empty() {
        let config = parse_trojan("trojan://user:secret@example.com:443?security=")
            .expect("Trojan with an empty security value should default to TLS");

        assert_eq!(config["streamSettings"]["security"], "tls");
    }

    #[test]
    fn ignores_removed_allow_insecure_hysteria2_option() {
        let config = parse_hy2("hysteria2://password@example.com:443?insecure=1")
            .expect("Hysteria2 TLS should parse");

        assert!(config["streamSettings"]["tlsSettings"]
            .get("allowInsecure")
            .is_none());
    }

    #[test]
    fn parses_hysteria2_obfuscation_and_port_hopping() {
        let config = parse_hy2(
            "hysteria2://password@example.com:1234,5000-6000?obfs=salamander&obfs-password=secret&insecure=1",
        )
        .expect("Hysteria2 obfuscation and port hopping should parse");

        assert_eq!(config["settings"]["port"], 1234);
        assert_eq!(
            config["streamSettings"]["finalmask"]["udp"][0]["type"],
            "salamander"
        );
        assert_eq!(
            config["streamSettings"]["finalmask"]["udp"][0]["settings"]["password"],
            "secret"
        );
        assert_eq!(
            config["streamSettings"]["finalmask"]["quicParams"]["udpHop"]["ports"],
            "1234,5000-6000"
        );
        assert!(config["streamSettings"]["tlsSettings"]
            .get("allowInsecure")
            .is_none());
    }

    #[test]
    fn parses_hysteria2_with_default_port() {
        let config = parse_hy2("hy2://password@example.com").expect("Hysteria2 should parse");

        assert_eq!(config["settings"]["port"], 443);
        assert_eq!(
            config["streamSettings"]["tlsSettings"]["serverName"],
            "example.com"
        );
    }

    #[test]
    fn strict_validation_policy_balances_reliability_and_runtime() {
        assert_eq!(STRICT_STABILITY_ATTEMPTS, 6);
        assert_eq!(STRICT_MIN_SUCCESSFUL_ATTEMPTS, 4);
        assert_eq!(STRICT_MIN_SUCCESSFUL_TARGETS, 2);
        assert_eq!(STRICT_INTER_ATTEMPT_DELAY, Duration::from_secs(1));
        assert_eq!(STRICT_LATE_SUCCESS_STREAK, 2);
        assert_eq!(STRICT_RECONNECT_AFTER_ATTEMPTS, &[3]);
        assert_eq!(STRICT_SECONDARY_ATTEMPTS, 2);
        assert_eq!(STRICT_SECONDARY_MIN_SUCCESSFUL_ATTEMPTS, 1);
    }

    #[test]
    fn rejects_unsupported_grpc_mode() {
        let config =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=grpc&serviceName=Tun&mode=guna";

        let error = parse_config(config).expect_err("guna is unsupported by Xray");
        assert!(error.contains("unsupported gRPC mode guna"));
    }

    #[test]
    fn preserves_xray_vless_tls_extensions() {
        let pin = "00".repeat(32);
        let config = format!(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&ech=YWJj&pcs={pin}&vcn=example.com,alt.example.com"
        );
        let parsed = parse_config(&config).expect("Xray TLS extensions should parse");
        let tls = &parsed["streamSettings"]["tlsSettings"];
        assert_eq!(tls["echConfigList"], "YWJj");
        assert_eq!(tls["pinnedPeerCertSha256"], pin);
        assert_eq!(tls["verifyPeerCertByName"], "example.com,alt.example.com");
    }

    #[test]
    fn preserves_literal_plus_in_xray_ech_values() {
        let config = "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&ech=QUJD+REVGRw==";
        let parsed = parse_config(config).expect("ECH value should parse");
        assert_eq!(
            parsed["streamSettings"]["tlsSettings"]["echConfigList"],
            "QUJD+REVGRw=="
        );
    }

    #[test]
    fn preserves_hysteria2_ech_values() {
        let parsed = parse_hy2("hysteria2://password@example.com:443?ech=YWJj")
            .expect("Hysteria2 ECH should parse");
        assert_eq!(
            parsed["streamSettings"]["tlsSettings"]["echConfigList"],
            "YWJj"
        );
    }

    #[test]
    fn preserves_hysteria2_pin_sha256_for_xray() {
        let parsed = parse_hy2("hysteria2://password@example.com:443?pinSHA256=AA:BB:CC:DD")
            .expect("Hysteria2 certificate pin should parse");
        assert_eq!(
            parsed["streamSettings"]["tlsSettings"]["pinnedPeerCertSha256"],
            "AA:BB:CC:DD"
        );
    }

    #[test]
    fn rejects_vless_flow_unsupported_by_xray() {
        let error = parse_vless(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&flow=xtls-rprx-direct-udp443",
        )
        .expect_err("unsupported VLESS flow should be rejected");

        assert!(error.contains("unsupported VLESS flow"));
    }

    #[test]
    fn preserves_supported_vless_flow_for_core_validation() {
        let parsed = parse_vless(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&flow=xtls-rprx-vision",
        )
        .expect("supported VLESS flow should be preserved");

        assert_eq!(parsed["settings"]["flow"], "xtls-rprx-vision");
    }

    #[test]
    fn outbound_parsers_emit_flat_settings_for_current_xray_core() {
        let vless = parse_config(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&flow=xtls-rprx-vision",
        )
        .expect("VLESS should parse");
        assert_eq!(vless["settings"]["address"], "example.com");
        assert_eq!(
            vless["settings"]["id"],
            "00000000-0000-0000-0000-000000000001"
        );
        assert_eq!(vless["settings"]["encryption"], "none");
        assert_eq!(vless["settings"]["flow"], "xtls-rprx-vision");

        let vmess_payload = json!({
            "add": "example.com",
            "port": "443",
            "id": "00000000-0000-0000-0000-000000000002",
            "net": "tcp",
            "scy": "auto",
            "experiments": "enabled",
        });
        let vmess = parse_config(&format!(
            "vmess://{}",
            STANDARD.encode(vmess_payload.to_string())
        ))
        .expect("VMess should parse");
        assert_eq!(vmess["settings"]["address"], "example.com");
        assert_eq!(
            vmess["settings"]["id"],
            "00000000-0000-0000-0000-000000000002"
        );
        assert_eq!(vmess["settings"]["security"], "auto");
        assert_eq!(vmess["settings"]["experiments"], "enabled");

        let trojan = parse_config("trojan://secret@example.com:443?security=tls")
            .expect("Trojan should parse");
        assert_eq!(trojan["settings"]["password"], "secret");

        let shadowsocks = parse_config("ss://aes-256-gcm:secret@example.com:8388")
            .expect("Shadowsocks should parse");
        assert_eq!(shadowsocks["settings"]["method"], "aes-256-gcm");
        assert_eq!(shadowsocks["settings"]["password"], "secret");

        let http = parse_config("http://user:secret@example.com:8080").expect("HTTP should parse");
        assert_eq!(http["settings"]["user"], "user");
        assert_eq!(http["settings"]["pass"], "secret");

        let socks =
            parse_config("socks5://user:secret@example.com:1080").expect("SOCKS should parse");
        assert_eq!(socks["settings"]["user"], "user");
        assert_eq!(socks["settings"]["pass"], "secret");

        for (protocol, config) in [
            ("vless", vless),
            ("vmess", vmess),
            ("trojan", trojan),
            ("shadowsocks", shadowsocks),
            ("http", http),
            ("socks", socks),
        ] {
            assert!(config["settings"].get("vnext").is_none(), "{protocol}");
            assert!(config["settings"].get("servers").is_none(), "{protocol}");
        }
    }

    #[test]
    fn xray_log_tail_redacts_proxy_uris_and_secret_fields() {
        let path = std::env::temp_dir().join(format!(
            "proxyrift-xray-log-redaction-{}-{}.log",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let diagnostics = concat!(
            "core error vless://user-id:proxy-secret@proxy.example.invalid:443?token=query-secret\n",
            "core error vmess://encoded-secret\n",
            "core error password=standalone-secret\n",
            "core error uuid=00000000-0000-0000-0000-000000000001\n"
        );
        std::fs::write(&path, diagnostics).unwrap();
        let redacted = xray_log_tail(&path);
        std::fs::remove_file(&path).unwrap();

        for secret in [
            "user-id",
            "proxy-secret",
            "proxy.example.invalid",
            "query-secret",
            "encoded-secret",
            "standalone-secret",
            "00000000-0000-0000-0000-000000000001",
        ] {
            assert!(!redacted.contains(secret));
        }
        assert!(redacted.contains("<redacted-uri>"));
        assert!(redacted.contains("password=<redacted>"));
        assert!(redacted.contains("uuid=<redacted>"));
    }
}

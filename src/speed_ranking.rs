use crate::backend::decode_vmess;
use crate::light_training::FEATURE_EXTRACTION_VERSION;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;

const DEFAULT_SCORE: f64 = 0.5;
const DEFAULT_TRAINING_PATH: &str = "subscriptions/light-training.jsonl";
const DEFAULT_SCORE_PATH: &str = "/tmp/proxyrift/speed-ranking-scores.json";
const MAX_SCORE: f64 = 1.0;
const MIN_SCORE: f64 = 0.0;
const STRUCTURAL_FEATURE_COUNT: usize = 53;

const PROTOCOLS: &[&str] = &[
    "vless",
    "vmess",
    "trojan",
    "ss",
    "socks",
    "socks4",
    "socks4a",
    "socks5",
    "socks5h",
    "http",
    "hysteria",
    "hysteria2",
    "hy2",
    "tuic",
    "wg",
    "other",
];

const BACKENDS: &[&str] = &["sing-box", "xray", "fallback", "other"];

const TRANSPORTS: &[&str] = &[
    "tcp",
    "ws",
    "grpc",
    "xhttp",
    "splithttp",
    "h2",
    "httpupgrade",
    "quic",
    "wireguard",
    "raw",
    "default",
    "other",
];

const SECURITIES: &[&str] = &["none", "tls", "reality", "xtls", "default", "other"];

const PORT_BUCKETS: &[&str] = &["web", "alt-web", "other", "unknown"];

#[derive(Clone, Debug)]
struct SpeedObservation {
    observed_at: u64,
    fingerprint: String,
    family: String,
    speed_kbps: f64,
}

#[derive(Clone, Debug, Default)]
struct SpeedHistory {
    count: usize,
    log_speed_sum: f64,
}

impl SpeedHistory {
    fn record(&mut self, log_speed: f64, _observed_at: u64) {
        if !log_speed.is_finite() {
            return;
        }
        self.count = self.count.saturating_add(1);
        self.log_speed_sum += log_speed;
    }

    fn average_log_speed(&self, fallback: f64) -> f64 {
        if self.count == 0 {
            fallback
        } else {
            self.log_speed_sum / self.count as f64
        }
    }
}

fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() || values.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_unstable_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        Some((sorted[middle - 1] + sorted[middle]) / 2.0)
    } else {
        Some(sorted[middle])
    }
}

#[derive(Clone, Debug, Default)]
pub struct SpeedRankingScores {
    scores: HashMap<String, f64>,
    history_covered: HashSet<String>,
    training_rows: usize,
    model_report: Value,
}

impl SpeedRankingScores {
    pub fn train_and_score(candidates: &[String]) -> Result<Self, String> {
        if candidates.is_empty() {
            return Ok(Self::default());
        }

        let observations = match load_speed_observations(DEFAULT_TRAINING_PATH) {
            Ok(rows) => rows,
            Err(error) => {
                eprintln!("Speed history unavailable; using neutral ranking: {error}");
                Vec::new()
            }
        };
        let speed_logs = observations
            .iter()
            .map(|row| row.speed_kbps.ln())
            .collect::<Vec<_>>();
        let median_log_speed = median(&speed_logs).unwrap_or_else(|| 10_000.0_f64.ln());
        let exact_history = speed_history_by_key(&observations, |row| row.fingerprint.clone());
        let family_history = speed_history_by_key(&observations, |row| row.family.clone());

        let mut scores = HashMap::with_capacity(candidates.len());
        let mut history_covered = HashSet::with_capacity(candidates.len());
        for config in candidates {
            let fingerprint = candidate_fingerprint(config);
            let family = feature_signature(&config_feature_vector(config));
            if exact_history
                .get(&fingerprint)
                .is_some_and(|history| history.count > 0)
                || family_history
                    .get(&family)
                    .is_some_and(|history| history.count >= 3)
            {
                history_covered.insert(config.clone());
            }
            let predicted = historical_speed_prediction(
                config,
                &exact_history,
                &family_history,
                median_log_speed,
            );
            let score = speed_ranking_score(predicted, median_log_speed);
            scores.insert(
                config.clone(),
                if score.is_finite() {
                    score.clamp(MIN_SCORE, MAX_SCORE)
                } else {
                    DEFAULT_SCORE
                },
            );
        }

        let candidate_count = candidates
            .iter()
            .map(String::as_str)
            .collect::<HashSet<_>>()
            .len();
        if scores.len() != candidate_count {
            return Err(format!(
                "incomplete speed-ranking coverage: expected {candidate_count}, scored {}",
                scores.len()
            ));
        }

        let strategy = if observations.is_empty() {
            "neutral_default"
        } else {
            "historical_speed_prior"
        };
        let model_report = serde_json::json!({
            "ranking_strategy": strategy,
            "target": "log(stream_throughput_kbps)",
            "target_unit": "kbps",
            "speed_samples": observations.len(),
            "history_covered_candidates": history_covered.len(),
            "unique_candidates": observations.iter().map(|row| row.fingerprint.as_str()).collect::<HashSet<_>>().len(),
            "unique_timestamps": observations.iter().map(|row| row.observed_at).collect::<HashSet<_>>().len(),
            "candidate_count": candidate_count,
            "scored_candidate_count": scores.len(),
            "method": "exact_candidate_and_family_history_with_recent_median_fallback"
        });

        let result = Self {
            scores,
            history_covered,
            training_rows: observations.len(),
            model_report,
        };
        result.save(DEFAULT_SCORE_PATH)?;
        Ok(result)
    }

    fn neutral_for_candidates_at_path(
        candidates: &[String],
        reason: &str,
        path: &str,
    ) -> Result<Self, String> {
        let scores = candidates
            .iter()
            .cloned()
            .map(|candidate| (candidate, DEFAULT_SCORE))
            .collect::<HashMap<_, _>>();
        let candidate_count = candidates
            .iter()
            .map(String::as_str)
            .collect::<HashSet<_>>()
            .len();
        if scores.len() != candidate_count {
            return Err(format!(
                "incomplete neutral speed-ranking coverage: expected {candidate_count}, scored {}",
                scores.len()
            ));
        }
        let result = Self {
            scores,
            history_covered: HashSet::new(),
            training_rows: 0,
            model_report: serde_json::json!({
                "ranking_strategy": "neutral_default",
                "reason": reason,
                "speed_samples": 0,
                "unique_candidates": 0,
                "unique_timestamps": 0,
                "candidate_count": candidate_count,
                "scored_candidate_count": candidate_count,
                "method": "neutral_fallback"
            }),
        };
        result.save(path)?;
        Ok(result)
    }

    pub fn neutral_for_candidates(candidates: &[String], reason: &str) -> Result<Self, String> {
        Self::neutral_for_candidates_at_path(candidates, reason, DEFAULT_SCORE_PATH)
    }

    fn save(&self, path: &str) -> Result<(), String> {
        if let Some(parent) = std::path::Path::new(path).parent() {
            fs::create_dir_all(parent).map_err(|error| {
                format!("failed to create speed-ranking report directory: {error}")
            })?;
        }
        let payload = serde_json::json!({
            "version": 1,
            "training_rows": self.training_rows,
            "feature_count": STRUCTURAL_FEATURE_COUNT,
            "model_report": self.model_report,
            "scores": self.scores,
            "history_covered_candidates": self.history_covered,
        });
        let body = serde_json::to_vec(&payload)
            .map_err(|error| format!("failed to serialize speed-ranking scores: {error}"))?;
        let temporary = format!("{path}.tmp");
        fs::write(&temporary, body)
            .map_err(|error| format!("failed to write speed-ranking scores: {error}"))?;
        if let Err(error) = fs::rename(&temporary, path) {
            let _ = fs::remove_file(&temporary);
            return Err(format!("failed to publish speed-ranking scores: {error}"));
        }
        Ok(())
    }

    pub fn from_file(path: &str) -> Result<Self, String> {
        let content = fs::read_to_string(path)
            .map_err(|error| format!("failed to read speed-ranking score file {path}: {error}"))?;
        let value: Value = serde_json::from_str(&content)
            .map_err(|error| format!("invalid speed-ranking score file: {error}"))?;
        if value.get("version").and_then(Value::as_u64) != Some(1)
            || value.get("feature_count").and_then(Value::as_u64)
                != Some(STRUCTURAL_FEATURE_COUNT as u64)
        {
            return Err("incompatible speed-ranking score schema".to_string());
        }

        let training_rows = value
            .get("training_rows")
            .and_then(Value::as_u64)
            .unwrap_or_default() as usize;
        let model_report = value.get("model_report").cloned().unwrap_or(Value::Null);
        let mut scores = HashMap::new();
        if let Some(entries) = value.get("scores").and_then(Value::as_object) {
            for (config, score) in entries {
                if let Some(score) = score.as_f64().filter(|score| score.is_finite()) {
                    scores.insert(config.clone(), score.clamp(MIN_SCORE, MAX_SCORE));
                }
            }
        }
        let expected = model_report
            .get("candidate_count")
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                "speed-ranking report is missing candidate coverage metadata".to_string()
            })?;
        let reported_scored = model_report
            .get("scored_candidate_count")
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                "speed-ranking report is missing scored-candidate metadata".to_string()
            })?;
        if expected as usize != scores.len() || reported_scored as usize != scores.len() {
            return Err(format!(
                "incomplete speed-ranking score coverage: expected {expected}, reported {reported_scored}, found {}",
                scores.len()
            ));
        }

        let history_covered = value
            .get("history_covered_candidates")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();

        Ok(Self {
            scores,
            history_covered,
            training_rows,
            model_report,
        })
    }

    pub fn score(&self, config: &str) -> f64 {
        self.scores
            .get(config)
            .copied()
            .unwrap_or(DEFAULT_SCORE)
            .clamp(MIN_SCORE, MAX_SCORE)
    }

    pub fn has_candidate_history(&self, config: &str) -> bool {
        self.history_covered.contains(config)
    }

    pub fn len(&self) -> usize {
        self.scores.len()
    }

    pub fn is_empty(&self) -> bool {
        self.scores.is_empty()
    }

    pub fn training_rows(&self) -> usize {
        self.training_rows
    }

    pub fn model_report(&self) -> &Value {
        &self.model_report
    }
}

fn current_epoch_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

fn finite_positive(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(Value::as_f64)
        .filter(|number| number.is_finite() && *number > 0.0)
}

fn load_speed_observations(path: &str) -> Result<Vec<SpeedObservation>, String> {
    let rows = crate::light_training::load_compatible_rows_for_training(path)?;
    let now = current_epoch_seconds();
    let mut observations = Vec::with_capacity(rows.len());
    for row in rows {
        if row
            .get("feature_extraction_version")
            .and_then(Value::as_u64)
            != Some(FEATURE_EXTRACTION_VERSION)
            || row.pointer("/label/strict_pass").and_then(Value::as_bool) != Some(true)
            || row.pointer("/label/transfer_pass").and_then(Value::as_bool) != Some(true)
            || row.pointer("/label/stream_pass").and_then(Value::as_bool) != Some(true)
        {
            continue;
        }
        let (Some(observed_at), Some(fingerprint), Some(speed_kbps), Some(duration_ms)) = (
            row.get("observed_at").and_then(Value::as_u64),
            row.get("candidate_fingerprint").and_then(Value::as_str),
            finite_positive(row.get("stream_throughput_kbps")),
            finite_positive(row.get("stream_duration_ms")),
        ) else {
            continue;
        };
        if observed_at > now
            || now.saturating_sub(observed_at) >= 3 * 24 * 60 * 60
            || duration_ms > 15_000.0
        {
            continue;
        }
        let Some(fields) = row.get("features").and_then(Value::as_object) else {
            continue;
        };
        let Some(structural) = training_feature_vector(fields) else {
            continue;
        };
        if structural.len() != STRUCTURAL_FEATURE_COUNT {
            continue;
        }
        let family = feature_signature(&structural);
        observations.push(SpeedObservation {
            observed_at,
            fingerprint: fingerprint.to_string(),
            family,
            speed_kbps,
        });
    }
    observations.sort_unstable_by(|a, b| {
        a.observed_at
            .cmp(&b.observed_at)
            .then_with(|| a.fingerprint.cmp(&b.fingerprint))
    });
    Ok(observations)
}

fn speed_history_by_key(
    observations: &[SpeedObservation],
    key: impl Fn(&SpeedObservation) -> String,
) -> HashMap<String, SpeedHistory> {
    let mut history = HashMap::new();
    for row in observations {
        history
            .entry(key(row))
            .or_insert_with(SpeedHistory::default)
            .record(row.speed_kbps.ln(), row.observed_at);
    }
    history
}

fn historical_speed_prediction(
    config: &str,
    exact_history: &HashMap<String, SpeedHistory>,
    family_history: &HashMap<String, SpeedHistory>,
    fallback: f64,
) -> f64 {
    let structural = config_feature_vector(config);
    let exact = exact_history.get(&candidate_fingerprint(config));
    let family = family_history.get(&feature_signature(&structural));
    match (exact, family) {
        (Some(exact), Some(family)) if exact.count > 0 && family.count > 0 => {
            let exact_weight = exact.count as f64 / (exact.count as f64 + 3.0);
            exact_weight * exact.average_log_speed(fallback)
                + (1.0 - exact_weight) * family.average_log_speed(fallback)
        }
        (Some(exact), _) if exact.count > 0 => exact.average_log_speed(fallback),
        (_, Some(family)) if family.count >= 3 => family.average_log_speed(fallback),
        _ => fallback,
    }
}

fn speed_ranking_score(predicted_log_speed: f64, baseline_log_speed: f64) -> f64 {
    let difference = (predicted_log_speed - baseline_log_speed).clamp(-12.0, 12.0);
    1.0 / (1.0 + (-difference).exp())
}

fn feature_signature(features: &[f64]) -> String {
    features
        .iter()
        .map(|value| format!("{:016x}", value.to_bits()))
        .collect::<Vec<_>>()
        .join("")
}

fn fnv64(input: &[u8], seed: u64) -> u64 {
    let mut hash = seed;
    for byte in input {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn candidate_fingerprint(config: &str) -> String {
    let cleaned = config.split('#').next().unwrap_or(config);
    let identity = if cleaned
        .split_once("://")
        .map(|(scheme, _)| scheme.eq_ignore_ascii_case("vmess"))
        .unwrap_or(false)
    {
        decode_vmess(cleaned)
            .and_then(|mut value| {
                if let Value::Object(object) = &mut value {
                    object.remove("ps");
                }
                serde_json::to_string(&value).ok()
            })
            .unwrap_or_else(|| cleaned.to_string())
    } else {
        cleaned.to_string()
    };
    let first = fnv64(identity.as_bytes(), 0xcbf29ce484222325);
    let second = fnv64(identity.as_bytes(), 0x9e3779b97f4a7c15);
    format!("{first:016x}{second:016x}")
}

fn training_feature_vector(fields: &serde_json::Map<String, Value>) -> Option<Vec<f64>> {
    let protocol = normalize_protocol(
        fields
            .get("protocol")?
            .as_str()?
            .to_ascii_lowercase()
            .as_str(),
    );
    let raw_backend = fields.get("backend")?.as_str()?.to_ascii_lowercase();
    let backend = if BACKENDS.contains(&raw_backend.as_str()) {
        raw_backend
    } else {
        "other".to_string()
    };
    let raw_transport = fields.get("transport")?.as_str()?.to_ascii_lowercase();
    let transport = normalize_transport(if raw_transport == "vmess-default" {
        "default"
    } else {
        raw_transport.as_str()
    });
    let security = normalize_security(
        fields
            .get("security")?
            .as_str()?
            .to_ascii_lowercase()
            .as_str(),
    );
    let port = fields.get("port")?.as_u64().unwrap_or_default();

    Some(structural_vector(
        &protocol,
        &backend,
        &transport,
        &security,
        port,
        fields
            .get("query_parameter_count")
            .and_then(Value::as_u64)
            .unwrap_or_default(),
        fields
            .get("has_sni")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        fields
            .get("has_host")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        fields
            .get("has_path")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        fields
            .get("tls_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        fields
            .get("reality_enabled")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    ))
}

fn config_feature_vector(config: &str) -> Vec<f64> {
    let fields = parse_config_features(config);
    structural_vector(
        &fields.protocol,
        &fields.backend,
        &fields.transport,
        &fields.security,
        fields.port,
        fields.query_parameter_count,
        fields.has_sni,
        fields.has_host,
        fields.has_path,
        fields.tls_enabled,
        fields.reality_enabled,
    )
}

#[derive(Debug, Default)]
struct ConfigFeatures {
    protocol: String,
    backend: String,
    transport: String,
    security: String,
    port: u64,
    query_parameter_count: u64,
    has_sni: bool,
    has_host: bool,
    has_path: bool,
    tls_enabled: bool,
    reality_enabled: bool,
}

fn parse_config_features(config: &str) -> ConfigFeatures {
    let cleaned = config.split('#').next().unwrap_or(config);
    let parsed = url::Url::parse(cleaned).ok();
    let scheme = parsed
        .as_ref()
        .map(|value| value.scheme().to_ascii_lowercase())
        .unwrap_or_else(|| "other".to_string());

    if scheme == "vmess" {
        if let Some(payload) = decode_vmess(config) {
            let transport = payload
                .get("net")
                .and_then(Value::as_str)
                .map(str::to_ascii_lowercase)
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| "default".to_string());
            let tls_enabled = payload.get("tls").map(value_boolish).unwrap_or(false);
            let security = if tls_enabled {
                "tls".to_string()
            } else {
                "none".to_string()
            };
            let port = payload
                .get("port")
                .and_then(Value::as_u64)
                .unwrap_or_default();
            let has_sni = ["sni", "serverName", "servername"].iter().any(|key| {
                payload
                    .get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.trim().is_empty())
            });
            let has_host = ["host", "Host"].iter().any(|key| {
                payload
                    .get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(|value| !value.trim().is_empty())
            });
            let has_path = payload
                .get("path")
                .and_then(Value::as_str)
                .is_some_and(|value| !value.trim().is_empty());

            return finish_features(
                "vmess".to_string(),
                transport,
                security,
                port,
                0,
                has_sni,
                has_host,
                has_path,
            );
        }
    }

    let protocol = normalize_protocol(&scheme);
    let query = parsed
        .as_ref()
        .map(|value| {
            value
                .query_pairs()
                .map(|(name, value)| (name.into_owned(), value.into_owned()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let transport = first_query_value(&query, &["type", "network", "transport", "net"])
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default_transport(&protocol));

    let security = first_query_value(&query, &["security", "tls"])
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| default_security(&protocol));

    let port = parsed
        .as_ref()
        .and_then(url::Url::port)
        .map(u64::from)
        .unwrap_or_else(|| known_port(&protocol));

    let query_parameter_count = query.len() as u64;

    let has_sni = has_query_key(&query, &["sni", "serverName", "servername"]);
    let has_host = has_query_key(&query, &["host", "authority"]);
    let has_path = parsed
        .as_ref()
        .is_some_and(|value| value.path() != "/" && !value.path().is_empty())
        || has_query_key(&query, &["path"]);

    finish_features(
        protocol,
        transport,
        security,
        port,
        query_parameter_count,
        has_sni,
        has_host,
        has_path,
    )
}

#[allow(clippy::too_many_arguments)]
fn finish_features(
    protocol: String,
    transport: String,
    security: String,
    port: u64,
    query_parameter_count: u64,
    has_sni: bool,
    has_host: bool,
    has_path: bool,
) -> ConfigFeatures {
    let protocol = normalize_protocol(&protocol);
    let transport = normalize_transport(&transport);
    let security = normalize_security(&security);

    let backend = if matches!(
        protocol.as_str(),
        "http" | "socks" | "socks4" | "socks4a" | "socks5" | "socks5h"
    ) {
        "xray"
    } else if security == "reality" {
        "fallback"
    } else if matches!(transport.as_str(), "xhttp" | "splithttp") {
        "xray"
    } else {
        "sing-box"
    };

    ConfigFeatures {
        protocol,
        backend: backend.to_string(),
        transport,
        tls_enabled: matches!(security.as_str(), "tls" | "reality" | "xtls"),
        reality_enabled: security == "reality",
        security,
        port,
        query_parameter_count,
        has_sni,
        has_host,
        has_path,
    }
}

fn value_boolish(value: &Value) -> bool {
    match value {
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_f64().is_some_and(|number| number != 0.0),
        Value::String(value) => matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on" | "tls"
        ),
        _ => false,
    }
}

fn first_query_value(query: &[(String, String)], names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| {
        query
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim().to_ascii_lowercase())
    })
}

fn has_query_key(query: &[(String, String)], names: &[&str]) -> bool {
    query.iter().any(|(key, value)| {
        names.iter().any(|name| key.eq_ignore_ascii_case(name)) && !value.trim().is_empty()
    })
}

fn normalize_protocol(protocol: &str) -> String {
    if PROTOCOLS.contains(&protocol) {
        protocol.to_string()
    } else {
        "other".to_string()
    }
}

fn normalize_transport(transport: &str) -> String {
    if TRANSPORTS.contains(&transport) {
        transport.to_string()
    } else {
        "other".to_string()
    }
}

fn normalize_security(security: &str) -> String {
    if SECURITIES.contains(&security) {
        security.to_string()
    } else {
        "other".to_string()
    }
}

fn default_transport(protocol: &str) -> String {
    match protocol {
        "hysteria" | "hysteria2" | "hy2" | "tuic" => "quic".to_string(),
        "wg" => "wireguard".to_string(),
        _ => "default".to_string(),
    }
}

fn default_security(protocol: &str) -> String {
    match protocol {
        "trojan" | "https" => "tls".to_string(),
        _ => "default".to_string(),
    }
}

fn known_port(protocol: &str) -> u64 {
    match protocol {
        "vless" | "vmess" | "trojan" | "ss" | "hysteria" | "hysteria2" | "hy2" | "tuic" => 443,
        "http" => 80,
        "https" => 443,
        _ => 0,
    }
}

fn port_bucket(port: u64) -> &'static str {
    match port {
        80 | 443 => "web",
        8080 | 8443 | 2053 | 2083 | 2087 | 2096 => "alt-web",
        0 => "unknown",
        _ => "other",
    }
}

fn one_hot(value: &str, vocabulary: &[&str]) -> Vec<f64> {
    let mut result = vocabulary
        .iter()
        .map(|item| f64::from(value == *item))
        .collect::<Vec<_>>();
    result.push(f64::from(!vocabulary.contains(&value)));
    result
}

#[allow(clippy::too_many_arguments)]
fn structural_vector(
    protocol: &str,
    backend: &str,
    transport: &str,
    security: &str,
    port: u64,
    query_parameter_count: u64,
    has_sni: bool,
    has_host: bool,
    has_path: bool,
    tls_enabled: bool,
    reality_enabled: bool,
) -> Vec<f64> {
    let mut vector = Vec::with_capacity(53);
    vector.extend(one_hot(protocol, PROTOCOLS));
    vector.extend(one_hot(backend, BACKENDS));
    vector.extend(one_hot(transport, TRANSPORTS));
    vector.extend(one_hot(security, SECURITIES));
    vector.extend(one_hot(port_bucket(port), PORT_BUCKETS));
    vector.push((query_parameter_count.min(32) as f64) / 32.0);
    vector.push(f64::from(has_sni));
    vector.push(f64::from(has_host));
    vector.push(f64::from(has_path));
    vector.push(f64::from(tls_enabled));
    vector.push(f64::from(reality_enabled));
    vector
}

#[cfg(test)]
mod tests {
    use super::{
        candidate_fingerprint, config_feature_vector, feature_signature,
        historical_speed_prediction, speed_ranking_score, SpeedHistory, SpeedRankingScores,
        STRUCTURAL_FEATURE_COUNT,
    };
    use serde_json::json;
    use std::collections::HashMap;

    #[test]
    fn ranking_score_is_bounded_and_monotonic() {
        let low = speed_ranking_score(5_000.0_f64.ln(), 10_000.0_f64.ln());
        let middle = speed_ranking_score(10_000.0_f64.ln(), 10_000.0_f64.ln());
        let high = speed_ranking_score(40_000.0_f64.ln(), 10_000.0_f64.ln());
        assert!(low > 0.0 && low < 0.5);
        assert_eq!(middle, 0.5);
        assert!(high > 0.5 && high < 1.0);
    }

    #[test]
    fn historical_prior_blends_exact_and_family_measurements() {
        let config = "vless://uuid@example.com:443?security=tls#node";
        let structural = config_feature_vector(config);
        let fingerprint = candidate_fingerprint(config);
        let family = feature_signature(&structural);

        let mut exact_history = HashMap::new();
        let mut exact = SpeedHistory::default();
        for _ in 0..3 {
            exact.record(4_000.0_f64.ln(), 10);
        }
        exact_history.insert(fingerprint, exact);

        let mut family_history = HashMap::new();
        let mut family_value = SpeedHistory::default();
        for _ in 0..3 {
            family_value.record(2_000.0_f64.ln(), 10);
        }
        family_history.insert(family, family_value);

        let predicted =
            historical_speed_prediction(config, &exact_history, &family_history, 8_000.0_f64.ln());
        let expected = (4_000.0_f64.ln() + 2_000.0_f64.ln()) / 2.0;
        assert!((predicted - expected).abs() < 1e-12);
    }

    #[test]
    fn family_history_requires_three_observations_before_it_replaces_median_fallback() {
        let config = "vless://uuid@example.com:443?security=tls#family";
        let family = feature_signature(&config_feature_vector(config));
        let mut family_history = HashMap::new();
        let mut history = SpeedHistory::default();
        history.record(2_000.0_f64.ln(), 10);
        history.record(3_000.0_f64.ln(), 11);
        family_history.insert(family.clone(), history);

        let fallback = 8_000.0_f64.ln();
        assert_eq!(
            historical_speed_prediction(config, &HashMap::new(), &family_history, fallback),
            fallback
        );

        let history = family_history.get_mut(&family).unwrap();
        history.record(4_000.0_f64.ln(), 12);
        let prediction =
            historical_speed_prediction(config, &HashMap::new(), &family_history, fallback);
        let expected = (2_000.0_f64.ln() + 3_000.0_f64.ln() + 4_000.0_f64.ln()) / 3.0;
        assert!((prediction - expected).abs() < 1e-12);
    }

    #[test]
    fn candidate_fingerprint_ignores_remarks() {
        assert_eq!(
            candidate_fingerprint("vless://uuid@example.com:443?security=tls#first"),
            candidate_fingerprint("vless://uuid@example.com:443?security=tls#second")
        );
    }

    #[test]
    fn structural_feature_contract_remains_stable() {
        let features = config_feature_vector("vless://uuid@example.com:443?security=tls");
        assert_eq!(features.len(), STRUCTURAL_FEATURE_COUNT);
        assert_eq!(
            feature_signature(&features).len(),
            STRUCTURAL_FEATURE_COUNT * 16
        );
    }

    #[test]
    fn score_document_round_trips_only_versioned_speed_history_scores() {
        let path = std::env::temp_dir().join(format!(
            "proxyrift-speed-ranking-{}-{}.json",
            std::process::id(),
            super::current_epoch_seconds()
        ));
        let score = SpeedRankingScores {
            scores: HashMap::from([("candidate".to_string(), 0.75)]),
            history_covered: std::collections::HashSet::from(["candidate".to_string()]),
            training_rows: 120,
            model_report: json!({
                "ranking_strategy": "historical_speed_prior",
                "candidate_count": 1,
                "scored_candidate_count": 1
            }),
        };
        score
            .save(path.to_str().unwrap())
            .expect("write speed report");
        let loaded =
            SpeedRankingScores::from_file(path.to_str().unwrap()).expect("read speed report");
        assert_eq!(loaded.training_rows(), 120);
        assert_eq!(loaded.score("candidate"), 0.75);
        assert!(loaded.has_candidate_history("candidate"));
        assert_eq!(loaded.len(), 1);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn score_reader_rejects_incomplete_candidate_coverage() {
        let path = std::env::temp_dir().join(format!(
            "proxyrift-speed-ranking-invalid-{}-{}.json",
            std::process::id(),
            super::current_epoch_seconds()
        ));
        std::fs::write(
            &path,
            serde_json::to_vec(&json!({
                "version": 1,
                "training_rows": 0,
                "feature_count": STRUCTURAL_FEATURE_COUNT,
                "model_report": {
                    "candidate_count": 2,
                    "scored_candidate_count": 1
                },
                "scores": {"one": 0.5}
            }))
            .unwrap(),
        )
        .expect("write malformed score document");
        assert!(SpeedRankingScores::from_file(path.to_str().unwrap()).is_err());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn missing_history_uses_neutral_candidate_scores() {
        let path = std::env::temp_dir().join(format!(
            "proxyrift-speed-ranking-neutral-{}-{}.json",
            std::process::id(),
            super::current_epoch_seconds()
        ));
        let configs = vec!["one".to_string(), "two".to_string()];
        SpeedRankingScores::neutral_for_candidates_at_path(
            &configs,
            "no_recent_speed_history",
            path.to_str().unwrap(),
        )
        .expect("create neutral ranking");
        let loaded =
            SpeedRankingScores::from_file(path.to_str().unwrap()).expect("read neutral ranking");
        assert_eq!(loaded.score("one"), 0.5);
        assert_eq!(loaded.score("two"), 0.5);
        assert_eq!(loaded.score("unknown"), 0.5);
        assert!(!loaded.has_candidate_history("one"));
        assert_eq!(
            loaded
                .model_report()
                .get("reason")
                .and_then(serde_json::Value::as_str),
            Some("no_recent_speed_history")
        );
        let _ = std::fs::remove_file(path);
    }
}

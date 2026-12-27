use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use ring::hmac;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const SCHEMA_VERSION: u8 = 2;
pub const VALIDATOR_VERSION: &str = "2.6.0";
pub const HMAC_KEY_ENV: &str = "PROXYRIFT_OBSERVATION_HMAC_KEY";
pub const RETENTION_SECONDS: u64 = 7 * 24 * 60 * 60;
pub const MAX_RECORDS: usize = 1_536_000;
pub const MAX_STORE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const SOURCE_DISCOVERY_CONFIG: &str = "source_discovery://feed";

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationStage {
    SourceDiscovery,
    Parse,
    ProtocolCompatibility,
    TransportReachability,
    CandidateEligibility,
    LightConsumerCompatibility,
    HttpHandshake,
    LightPrecheck,
    StrictValidation,
    Reconnect,
    PublicationEligibility,
    #[serde(rename = "stability_1_mib")]
    Stability1MiB,
    #[serde(rename = "sustained_stream_9_mib")]
    SustainedStream9MiB,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationOutcome {
    Pass,
    Fail,
    NotTested,
    Unknown,
    TargetUnavailable,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetHealth {
    Healthy,
    Unavailable,
    Unknown,
    NotEvaluated,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetProfile {
    None,
    HttpHandshakePrimary,
    HttpHandshakeFallback,
    LightPrecheckPrimary,
    LightPrecheckFallback,
    TransferStabilityPool,
    SustainedStreamTargetPool,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeProfile {
    #[serde(rename = "transport_tcp_connect")]
    TransportTcpConnect,
    #[serde(rename = "transport_quic_handshake")]
    TransportQuicHandshake,
    #[serde(rename = "transport_wireguard_handshake")]
    TransportWireGuardHandshake,
    #[serde(rename = "http_handshake_204")]
    HttpHandshake204,
    #[serde(rename = "http_fallback_204")]
    HttpFallback204,
    LightPrecheck,
    #[serde(rename = "stability_1_mib")]
    Stability1MiB,
    #[serde(rename = "sustained_stream_9_mib")]
    SustainedStream9MiB,
    Reconnect,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    SingBox,
    Xray,
    Fallback,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    Vless,
    Vmess,
    Trojan,
    Shadowsocks,
    Hysteria,
    Hysteria2,
    Tuic,
    Socks,
    Http,
    Wireguard,
    Unknown,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureCategory {
    MalformedConfig,
    UnsupportedProtocol,
    ConsumerIncompatible,
    SelectionPolicyRejected,
    HardValidationFailed,
    DnsFailure,
    ConnectionRefused,
    ConnectionTimeout,
    ProxyConnection,
    ProxyTimeout,
    TlsFailure,
    AuthenticationFailure,
    ProtocolMismatch,
    UpstreamBlocked,
    ProxyReset,
    MalformedResponse,
    TargetRateLimited,
    TargetUnavailable,
    CoreUnavailable,
    MeasurementIncomplete,
    MeasurementError,
    Unknown,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportProfile {
    Tcp,
    WebSocket,
    Grpc,
    Xhttp,
    HttpUpgrade,
    Http2,
    Quic,
    Wireguard,
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SecurityProfile {
    None,
    Tls,
    Reality,
    Xtls,
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PortBucket {
    Web,
    AlternateService,
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProbeNetworkType {
    Fixed,
    Mobile,
    Datacenter,
    Other,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    DirectProbe,
    ReusedPrecheck,
    DerivedSelection,
    Synthetic,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct ProbeVantage {
    pub country_code: Option<String>,
    pub region_code: Option<String>,
    pub asn: Option<String>,
    pub network_type: Option<ProbeNetworkType>,
    pub software_version: Option<String>,
}

impl ProbeVantage {
    pub fn validate(&self) -> Result<(), String> {
        if self.country_code.as_deref().is_some_and(|value| {
            value.len() != 2 || !value.bytes().all(|byte| byte.is_ascii_uppercase())
        }) {
            return Err("observation country must be an uppercase ISO alpha-2 code".to_string());
        }
        if self.region_code.as_deref().is_some_and(|value| {
            value.is_empty()
                || value.len() > 12
                || !value
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'-')
        }) {
            return Err("observation region must be a coarse uppercase region code".to_string());
        }
        if self.asn.as_deref().is_some_and(|value| {
            !value.starts_with("AS")
                || value.len() < 3
                || value.len() > 12
                || !value[2..].bytes().all(|byte| byte.is_ascii_digit())
        }) {
            return Err("observation ASN must use the coarse AS-number form".to_string());
        }
        if self
            .software_version
            .as_deref()
            .is_some_and(|value| !is_valid_version(value))
        {
            return Err("observation probe software version is invalid".to_string());
        }
        if self.country_code.is_none()
            && self.region_code.is_none()
            && self.asn.is_none()
            && self.network_type.is_none()
            && self.software_version.is_none()
        {
            return Err("observation vantage opt-in requires coarse metadata".to_string());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default)]
pub struct ObservationMetadata {
    pub probe_vantage: Option<ProbeVantage>,
    pub evidence_kind: Option<EvidenceKind>,
    pub target_count: Option<u32>,
    pub target_success_count: Option<u32>,
    pub speed_prior_score: Option<f64>,
    pub speed_prior_available: Option<bool>,
}

pub struct ObservationKey {
    key: hmac::Key,
    key_id: String,
}

impl ObservationKey {
    pub fn from_secret(secret: &str) -> Result<Self, String> {
        if secret.len() < 32
            || secret
                .chars()
                .any(|character| character.is_whitespace() || character.is_control())
        {
            return Err("Observation HMAC key must contain at least 32 bytes and no whitespace or control characters".to_string());
        }

        let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
        let key_id_signature = hmac::sign(&key, b"ProxyRift observation V2 key identifier");
        let key_id = hex_encode(&key_id_signature.as_ref()[..8]);

        Ok(Self { key, key_id })
    }

    pub fn from_env() -> Result<Option<Self>, String> {
        match std::env::var(HMAC_KEY_ENV) {
            Ok(secret) if secret.is_empty() => Ok(None),
            Ok(secret) => Self::from_secret(&secret).map(Some),
            Err(std::env::VarError::NotPresent) => Ok(None),
            Err(_) => Err(format!("{HMAC_KEY_ENV} is not valid UTF-8")),
        }
    }

    fn sign_hex(&self, domain: &[u8], payload: &[u8]) -> String {
        hex_encode(hmac::sign(&self.key, &signing_message(domain, payload)).as_ref())
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    pub fn verify_record(&self, record: &ObservationRecord) -> Result<(), String> {
        record.validate()?;
        if record.key_id != self.key_id {
            return Err(
                "Observation store key ID mismatch; use a separate store for each HMAC key ID"
                    .to_string(),
            );
        }
        let signature = hex_decode(&record.observation_id)?;
        let message = signing_message(b"observation-id", &record.identity_bytes());
        hmac::verify(&self.key, &message, &signature)
            .map_err(|_| "Observation record HMAC verification failed".to_string())
    }

    pub fn candidate_fingerprint(&self, config: &str) -> String {
        self.sign_hex(b"candidate-fingerprint", &candidate_identity(config))
    }

    pub fn source_fingerprint(&self, source_identity: &str) -> Result<String, String> {
        self.fingerprint_identifier(b"source-fingerprint", source_identity, "source")
    }

    pub fn target_fingerprint(&self, target_identity: &str) -> Result<String, String> {
        self.fingerprint_identifier(b"target-fingerprint", target_identity, "target")
    }

    pub fn endpoint_fingerprint(&self, config: &str) -> Option<String> {
        let endpoint = endpoint_identity(config)?;
        Some(self.sign_hex(b"endpoint-family-fingerprint", endpoint.as_bytes()))
    }

    fn fingerprint_identifier(
        &self,
        domain: &[u8],
        value: &str,
        label: &str,
    ) -> Result<String, String> {
        if value.is_empty()
            || value.len() > 1024
            || value.trim() != value
            || value.chars().any(char::is_control)
        {
            return Err(format!(
                "Observation {label} identity contains unsupported characters"
            ));
        }
        Ok(self.sign_hex(domain, value.as_bytes()))
    }

    pub fn create_record(&self, input: ObservationInput<'_>) -> Result<ObservationRecord, String> {
        self.create_record_internal(input, ObservationMetadata::default(), false)
    }

    pub fn create_record_with_metadata(
        &self,
        input: ObservationInput<'_>,
        metadata: ObservationMetadata,
    ) -> Result<ObservationRecord, String> {
        self.create_record_internal(input, metadata, true)
    }

    fn create_record_internal(
        &self,
        input: ObservationInput<'_>,
        metadata: ObservationMetadata,
        include_structural_profiles: bool,
    ) -> Result<ObservationRecord, String> {
        let candidate_fingerprint = self.candidate_fingerprint(input.config);
        let endpoint_fingerprint = self.endpoint_fingerprint(input.config);
        let source_fingerprint = input
            .source_identity
            .map(|value| self.source_fingerprint(value))
            .transpose()?;
        let target_fingerprint = input
            .target_identity
            .map(|value| self.target_fingerprint(value))
            .transpose()?;
        let pipeline_version = validate_version(input.pipeline_version, "pipeline")?;
        let validator_version = validate_version(input.validator_version, "validator")?;
        let model_version = validate_version(input.model_version, "model")?;
        let target_version = validate_version(input.target_version, "target")?;
        let run_id = input
            .run_id
            .filter(|value| !value.is_empty())
            .map(str::to_string);

        if run_id.as_deref().is_some_and(|value| {
            value.len() > 64
                || !value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        }) {
            return Err("Observation run ID contains unsupported characters".to_string());
        }

        let protocol = protocol_from_config(input.config);
        if let Some(vantage) = metadata.probe_vantage.as_ref() {
            vantage.validate()?;
        }
        let (transport_profile, security_profile, port_bucket) = if include_structural_profiles {
            structural_profile_from_config(input.config)
        } else {
            (None, None, None)
        };
        let mut record = ObservationRecord {
            schema_version: SCHEMA_VERSION,
            key_id: self.key_id.clone(),
            observation_id: String::new(),
            candidate_fingerprint,
            endpoint_fingerprint,
            source_fingerprint,
            target_fingerprint,
            pipeline_version,
            validator_version,
            model_version,
            target_version,
            probe_profile: input.probe_profile,
            probe_vantage: metadata.probe_vantage,
            evidence_kind: metadata.evidence_kind,
            transport_profile,
            security_profile,
            port_bucket,
            target_count: metadata.target_count,
            target_success_count: metadata.target_success_count,
            speed_prior_score: metadata.speed_prior_score,
            speed_prior_available: metadata.speed_prior_available,
            run_id,
            observed_at: input.observed_at,
            attempt_index: input.attempt_index,
            stage: input.stage,
            outcome: input.outcome,
            target_profile: input.target_profile,
            target_health: input.target_health,
            backend: input.backend,
            protocol,
            failure_category: input.failure_category,
            attempts: input.attempts,
            successes: input.successes,
            median_latency_ms: input.median_latency_ms,
            jitter_ms: input.jitter_ms,
            throughput_kbps: input.throughput_kbps,
            bytes_transferred: input.bytes_transferred,
            duration_ms: input.duration_ms,
        };
        record.observation_id = self.sign_hex(b"observation-id", &record.identity_bytes());
        record.validate()?;
        Ok(record)
    }
}

#[derive(Clone, Copy)]
pub struct ObservationInput<'a> {
    pub config: &'a str,
    pub source_identity: Option<&'a str>,
    pub target_identity: Option<&'a str>,
    pub pipeline_version: Option<&'a str>,
    pub validator_version: Option<&'a str>,
    pub model_version: Option<&'a str>,
    pub target_version: Option<&'a str>,
    pub probe_profile: Option<ProbeProfile>,
    pub run_id: Option<&'a str>,
    pub observed_at: u64,
    pub attempt_index: u32,
    pub stage: ObservationStage,
    pub outcome: ObservationOutcome,
    pub target_profile: TargetProfile,
    pub target_health: TargetHealth,
    pub backend: Option<Backend>,
    pub failure_category: Option<FailureCategory>,
    pub attempts: u32,
    pub successes: u32,
    pub median_latency_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub throughput_kbps: Option<f64>,
    pub bytes_transferred: Option<u64>,
    pub duration_ms: Option<f64>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ObservationRecord {
    pub schema_version: u8,
    pub key_id: String,
    pub observation_id: String,
    pub candidate_fingerprint: String,
    #[serde(default)]
    pub endpoint_fingerprint: Option<String>,
    pub source_fingerprint: Option<String>,
    pub target_fingerprint: Option<String>,
    pub pipeline_version: Option<String>,
    pub validator_version: Option<String>,
    pub model_version: Option<String>,
    pub target_version: Option<String>,
    pub probe_profile: Option<ProbeProfile>,
    #[serde(default)]
    pub probe_vantage: Option<ProbeVantage>,
    #[serde(default)]
    pub evidence_kind: Option<EvidenceKind>,
    #[serde(default)]
    pub transport_profile: Option<TransportProfile>,
    #[serde(default)]
    pub security_profile: Option<SecurityProfile>,
    #[serde(default)]
    pub port_bucket: Option<PortBucket>,
    #[serde(default)]
    pub target_count: Option<u32>,
    #[serde(default)]
    pub target_success_count: Option<u32>,
    #[serde(default)]
    pub speed_prior_score: Option<f64>,
    #[serde(default)]
    pub speed_prior_available: Option<bool>,
    pub run_id: Option<String>,
    pub observed_at: u64,
    pub attempt_index: u32,
    pub stage: ObservationStage,
    pub outcome: ObservationOutcome,
    pub target_profile: TargetProfile,
    pub target_health: TargetHealth,
    pub backend: Option<Backend>,
    pub protocol: Protocol,
    pub failure_category: Option<FailureCategory>,
    pub attempts: u32,
    pub successes: u32,
    pub median_latency_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub throughput_kbps: Option<f64>,
    pub bytes_transferred: Option<u64>,
    pub duration_ms: Option<f64>,
}

impl ObservationRecord {
    fn identity_bytes(&self) -> Vec<u8> {
        let mut identity = Vec::new();
        append_component(&mut identity, self.candidate_fingerprint.as_bytes());
        let has_provenance = self.source_fingerprint.is_some()
            || self.target_fingerprint.is_some()
            || self.pipeline_version.is_some()
            || self.validator_version.is_some()
            || self.model_version.is_some()
            || self.target_version.is_some()
            || self.probe_profile.is_some();
        if has_provenance {
            append_optional_str(&mut identity, self.source_fingerprint.as_deref());
            append_optional_str(&mut identity, self.target_fingerprint.as_deref());
            append_optional_str(&mut identity, self.pipeline_version.as_deref());
            append_optional_str(&mut identity, self.validator_version.as_deref());
            append_optional_str(&mut identity, self.model_version.as_deref());
            append_optional_str(&mut identity, self.target_version.as_deref());
            append_optional_str(&mut identity, self.probe_profile.map(ProbeProfile::as_str));
        }

        let has_extended_metadata = self.probe_vantage.is_some()
            || self.evidence_kind.is_some()
            || self.transport_profile.is_some()
            || self.security_profile.is_some()
            || self.port_bucket.is_some()
            || self.target_count.is_some()
            || self.target_success_count.is_some();
        if has_extended_metadata {
            append_component(&mut identity, b"observation_metadata_v1");
            append_optional_str(&mut identity, self.evidence_kind.map(EvidenceKind::as_str));
            append_optional_str(
                &mut identity,
                self.transport_profile.map(TransportProfile::as_str),
            );
            append_optional_str(
                &mut identity,
                self.security_profile.map(SecurityProfile::as_str),
            );
            append_optional_str(&mut identity, self.port_bucket.map(PortBucket::as_str));
            append_optional_u64(&mut identity, self.target_count.map(u64::from));
            append_optional_u64(&mut identity, self.target_success_count.map(u64::from));
            if let Some(vantage) = &self.probe_vantage {
                append_optional_str(&mut identity, vantage.country_code.as_deref());
                append_optional_str(&mut identity, vantage.region_code.as_deref());
                append_optional_str(&mut identity, vantage.asn.as_deref());
                append_optional_str(
                    &mut identity,
                    vantage.network_type.map(ProbeNetworkType::as_str),
                );
                append_optional_str(&mut identity, vantage.software_version.as_deref());
            }
        }
        if self.endpoint_fingerprint.is_some()
            || self.speed_prior_score.is_some()
            || self.speed_prior_available.is_some()
        {
            append_component(&mut identity, b"observation_metadata_v2");
            append_optional_str(&mut identity, self.endpoint_fingerprint.as_deref());
            append_optional_f64(&mut identity, self.speed_prior_score);
            append_optional_u64(&mut identity, self.speed_prior_available.map(u64::from));
        }
        append_component(
            &mut identity,
            self.run_id.as_deref().unwrap_or("").as_bytes(),
        );
        append_component(&mut identity, self.stage.as_str().as_bytes());
        append_component(&mut identity, self.outcome.as_str().as_bytes());
        append_component(&mut identity, self.target_profile.as_str().as_bytes());
        append_component(&mut identity, self.target_health.as_str().as_bytes());
        append_component(&mut identity, backend_as_str(self.backend).as_bytes());
        append_component(&mut identity, self.protocol.as_str().as_bytes());
        append_component(
            &mut identity,
            failure_category_as_str(self.failure_category).as_bytes(),
        );
        append_component(&mut identity, &self.observed_at.to_be_bytes());
        append_component(&mut identity, &self.attempt_index.to_be_bytes());
        append_component(&mut identity, &self.attempts.to_be_bytes());
        append_component(&mut identity, &self.successes.to_be_bytes());
        append_optional_f64(&mut identity, self.median_latency_ms);
        append_optional_f64(&mut identity, self.jitter_ms);
        append_optional_f64(&mut identity, self.throughput_kbps);
        append_optional_u64(&mut identity, self.bytes_transferred);
        append_optional_f64(&mut identity, self.duration_ms);
        identity
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != SCHEMA_VERSION {
            return Err(format!(
                "Unsupported observation schema version {}",
                self.schema_version
            ));
        }
        if !is_hex(&self.key_id, 16)
            || !is_hex(&self.observation_id, 64)
            || !is_hex(&self.candidate_fingerprint, 64)
            || self
                .endpoint_fingerprint
                .as_deref()
                .is_some_and(|value| !is_hex(value, 64))
            || self
                .source_fingerprint
                .as_deref()
                .is_some_and(|value| !is_hex(value, 64))
            || self
                .target_fingerprint
                .as_deref()
                .is_some_and(|value| !is_hex(value, 64))
        {
            return Err("Observation identifiers have an invalid format".to_string());
        }
        for (name, value) in [
            ("pipeline", self.pipeline_version.as_deref()),
            ("validator", self.validator_version.as_deref()),
            ("model", self.model_version.as_deref()),
            ("target", self.target_version.as_deref()),
        ] {
            if value.is_some_and(|version| !is_valid_version(version)) {
                return Err(format!("Observation {name} version is invalid"));
            }
        }
        if self.run_id.as_deref().is_some_and(|value| {
            value.is_empty()
                || value.len() > 64
                || !value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        }) {
            return Err("Observation run ID contains unsupported characters".to_string());
        }
        if self.successes > self.attempts {
            return Err("Observation successes exceed attempts".to_string());
        }
        if self.target_count == Some(0)
            || self.target_count.is_some() != self.target_success_count.is_some()
            || self
                .target_success_count
                .zip(self.target_count)
                .is_some_and(|(successes, targets)| successes > targets)
        {
            return Err("Observation target sample counts are inconsistent".to_string());
        }
        if self
            .probe_vantage
            .as_ref()
            .is_some_and(|vantage| vantage.validate().is_err())
        {
            return Err("Observation coarse probe vantage is invalid".to_string());
        }
        if self.evidence_kind == Some(EvidenceKind::DerivedSelection)
            && self.stage != ObservationStage::PublicationEligibility
        {
            return Err(
                "Derived selection evidence is only valid for publication eligibility".to_string(),
            );
        }
        if self.evidence_kind == Some(EvidenceKind::ReusedPrecheck)
            && (self.stage != ObservationStage::LightPrecheck
                || self.outcome != ObservationOutcome::Pass)
        {
            return Err(
                "Reused precheck evidence is only valid for a successful Light precheck"
                    .to_string(),
            );
        }
        if self
            .speed_prior_score
            .is_some_and(|score| !score.is_finite() || !(0.0..=1.0).contains(&score))
            || self.speed_prior_score.is_some() != self.speed_prior_available.is_some()
        {
            return Err(
                "Observation speed-prior score and availability metadata are inconsistent"
                    .to_string(),
            );
        }
        for (name, value) in [
            ("median latency", self.median_latency_ms),
            ("jitter", self.jitter_ms),
            ("throughput", self.throughput_kbps),
            ("duration", self.duration_ms),
        ] {
            if value.is_some_and(|number| !number.is_finite() || number < 0.0) {
                return Err(format!(
                    "Observation {name} must be finite and non-negative"
                ));
            }
        }
        if self.throughput_kbps.is_some_and(|value| value == 0.0)
            || self.duration_ms.is_some_and(|value| value == 0.0)
        {
            return Err(
                "Observation throughput and duration must be positive when present".to_string(),
            );
        }

        match self.outcome {
            ObservationOutcome::Pass => {
                let derived_selection = self.evidence_kind == Some(EvidenceKind::DerivedSelection);
                if (self.successes == 0 && !derived_selection)
                    || (derived_selection && (self.attempts != 0 || self.successes != 0))
                    || !matches!(
                        self.target_health,
                        TargetHealth::Healthy | TargetHealth::NotEvaluated
                    )
                    || self.failure_category.is_some()
                    || self.target_success_count == Some(0)
                {
                    return Err(
                        "Pass observations require probe success or zero-attempt derived selection evidence, and no failure category"
                            .to_string(),
                    );
                }
            }
            ObservationOutcome::Fail => {
                let Some(category) = self.failure_category else {
                    return Err(
                        "Fail observations require an explicit failure category".to_string()
                    );
                };
                let target_health_matches = match category {
                    FailureCategory::MalformedConfig
                    | FailureCategory::UnsupportedProtocol
                    | FailureCategory::ConsumerIncompatible
                    | FailureCategory::SelectionPolicyRejected => {
                        self.target_health == TargetHealth::NotEvaluated
                    }
                    FailureCategory::DnsFailure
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
                    | FailureCategory::HardValidationFailed => {
                        self.target_health == TargetHealth::Healthy
                    }
                    FailureCategory::ConnectionRefused => {
                        if self.stage == ObservationStage::TransportReachability {
                            self.target_health == TargetHealth::NotEvaluated
                        } else {
                            self.target_health == TargetHealth::Healthy
                        }
                    }
                    FailureCategory::TargetRateLimited
                    | FailureCategory::TargetUnavailable
                    | FailureCategory::CoreUnavailable
                    | FailureCategory::MeasurementError
                    | FailureCategory::Unknown => false,
                };
                let local_rejection = matches!(
                    category,
                    FailureCategory::MalformedConfig
                        | FailureCategory::UnsupportedProtocol
                        | FailureCategory::ConsumerIncompatible
                        | FailureCategory::SelectionPolicyRejected
                );
                if (self.attempts == 0 && !local_rejection)
                    || self.successes != 0
                    || !target_health_matches
                {
                    return Err(
                        "Fail observations require deterministic local rejection or proxy failure against a healthy target"
                            .to_string(),
                    );
                }
            }
            ObservationOutcome::NotTested => {
                if self.attempts != 0
                    || self.successes != 0
                    || self.target_health != TargetHealth::NotEvaluated
                    || self.failure_category.is_some()
                    || self.median_latency_ms.is_some()
                    || self.jitter_ms.is_some()
                    || self.throughput_kbps.is_some()
                    || self.bytes_transferred.is_some()
                    || self.duration_ms.is_some()
                    || self.target_count.is_some()
                    || self.target_success_count.is_some()
                {
                    return Err(
                        "Not-tested observations cannot carry attempts, measurements, or failure details"
                            .to_string(),
                    );
                }
            }
            ObservationOutcome::Unknown => {
                if self.target_health == TargetHealth::Unavailable {
                    return Err(
                        "Unknown observations cannot contradict known target unavailability"
                            .to_string(),
                    );
                }
            }
            ObservationOutcome::TargetUnavailable => {
                if self.target_health != TargetHealth::Unavailable
                    || self.target_count.is_none_or(|count| count == 0)
                    || self.target_success_count != Some(0)
                    || self.successes != 0
                    || self
                        .target_success_count
                        .is_some_and(|successes| successes > 0)
                    || !matches!(
                        self.failure_category,
                        Some(
                            FailureCategory::TargetRateLimited | FailureCategory::TargetUnavailable
                        )
                    )
                {
                    return Err(
                        "Target-unavailable observations require explicit outage evidence and no successful probes"
                            .to_string(),
                    );
                }
            }
        }

        Ok(())
    }
}

impl ObservationOutcome {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::NotTested => "not_tested",
            Self::Unknown => "unknown",
            Self::TargetUnavailable => "target_unavailable",
        }
    }
}

impl TargetHealth {
    fn as_str(self) -> &'static str {
        match self {
            Self::Healthy => "healthy",
            Self::Unavailable => "unavailable",
            Self::Unknown => "unknown",
            Self::NotEvaluated => "not_evaluated",
        }
    }
}

impl Protocol {
    fn as_str(self) -> &'static str {
        match self {
            Self::Vless => "vless",
            Self::Vmess => "vmess",
            Self::Trojan => "trojan",
            Self::Shadowsocks => "shadowsocks",
            Self::Hysteria => "hysteria",
            Self::Hysteria2 => "hysteria2",
            Self::Tuic => "tuic",
            Self::Socks => "socks",
            Self::Http => "http",
            Self::Wireguard => "wireguard",
            Self::Unknown => "unknown",
        }
    }
}

impl Backend {
    fn as_str(self) -> &'static str {
        match self {
            Self::SingBox => "sing_box",
            Self::Xray => "xray",
            Self::Fallback => "fallback",
        }
    }
}

impl FailureCategory {
    fn as_str(self) -> &'static str {
        match self {
            Self::MalformedConfig => "malformed_config",
            Self::UnsupportedProtocol => "unsupported_protocol",
            Self::ConsumerIncompatible => "consumer_incompatible",
            Self::SelectionPolicyRejected => "selection_policy_rejected",
            Self::HardValidationFailed => "hard_validation_failed",
            Self::DnsFailure => "dns_failure",
            Self::ConnectionRefused => "connection_refused",
            Self::ConnectionTimeout => "connection_timeout",
            Self::ProxyConnection => "proxy_connection",
            Self::ProxyTimeout => "proxy_timeout",
            Self::TlsFailure => "tls_failure",
            Self::AuthenticationFailure => "authentication_failure",
            Self::ProtocolMismatch => "protocol_mismatch",
            Self::UpstreamBlocked => "upstream_blocked",
            Self::ProxyReset => "proxy_reset",
            Self::MalformedResponse => "malformed_response",
            Self::TargetRateLimited => "target_rate_limited",
            Self::TargetUnavailable => "target_unavailable",
            Self::CoreUnavailable => "core_unavailable",
            Self::MeasurementIncomplete => "measurement_incomplete",
            Self::MeasurementError => "measurement_error",
            Self::Unknown => "unknown",
        }
    }
}

fn backend_as_str(value: Option<Backend>) -> &'static str {
    value.map(Backend::as_str).unwrap_or("not_recorded")
}

fn failure_category_as_str(value: Option<FailureCategory>) -> &'static str {
    value.map(FailureCategory::as_str).unwrap_or("none")
}

fn append_optional_f64(output: &mut Vec<u8>, value: Option<f64>) {
    match value {
        Some(number) => {
            output.push(1);
            output.extend_from_slice(&number.to_bits().to_be_bytes());
        }
        None => output.push(0),
    }
}

fn append_optional_u64(output: &mut Vec<u8>, value: Option<u64>) {
    match value {
        Some(number) => {
            output.push(1);
            output.extend_from_slice(&number.to_be_bytes());
        }
        None => output.push(0),
    }
}

fn append_optional_str(output: &mut Vec<u8>, value: Option<&str>) {
    match value {
        Some(value) => {
            output.push(1);
            append_component(output, value.as_bytes());
        }
        None => output.push(0),
    }
}

fn is_valid_version(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value.trim() == value
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'+'))
}

fn validate_version(value: Option<&str>, label: &str) -> Result<Option<String>, String> {
    match value {
        Some(value) if !is_valid_version(value) => Err(format!(
            "Observation {label} version contains unsupported characters"
        )),
        Some(value) => Ok(Some(value.to_string())),
        None => Ok(None),
    }
}

impl EvidenceKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::DirectProbe => "direct_probe",
            Self::ReusedPrecheck => "reused_precheck",
            Self::DerivedSelection => "derived_selection",
            Self::Synthetic => "synthetic",
        }
    }
}

impl TransportProfile {
    fn as_str(self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::WebSocket => "websocket",
            Self::Grpc => "grpc",
            Self::Xhttp => "xhttp",
            Self::HttpUpgrade => "http_upgrade",
            Self::Http2 => "http2",
            Self::Quic => "quic",
            Self::Wireguard => "wireguard",
            Self::Other => "other",
        }
    }
}

impl SecurityProfile {
    fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Tls => "tls",
            Self::Reality => "reality",
            Self::Xtls => "xtls",
            Self::Other => "other",
        }
    }
}

impl PortBucket {
    fn as_str(self) -> &'static str {
        match self {
            Self::Web => "web",
            Self::AlternateService => "alternate_service",
            Self::Other => "other",
        }
    }
}

impl ProbeNetworkType {
    fn as_str(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Mobile => "mobile",
            Self::Datacenter => "datacenter",
            Self::Other => "other",
        }
    }
}

impl ProbeProfile {
    fn as_str(self) -> &'static str {
        match self {
            Self::HttpHandshake204 => "http_handshake_204",
            Self::HttpFallback204 => "http_fallback_204",
            Self::LightPrecheck => "light_precheck",
            Self::Stability1MiB => "stability_1_mib",
            Self::SustainedStream9MiB => "sustained_stream_9_mib",
            Self::Reconnect => "reconnect",
            Self::TransportTcpConnect => "transport_tcp_connect",
            Self::TransportQuicHandshake => "transport_quic_handshake",
            Self::TransportWireGuardHandshake => "transport_wireguard_handshake",
        }
    }
}

impl ObservationStage {
    fn order(self) -> u8 {
        match self {
            Self::SourceDiscovery => 0,
            Self::Parse => 1,
            Self::ProtocolCompatibility => 2,
            Self::TransportReachability => 3,
            Self::CandidateEligibility => 4,
            Self::HttpHandshake => 5,
            Self::LightConsumerCompatibility => 6,
            Self::LightPrecheck => 7,
            Self::StrictValidation => 8,
            Self::Stability1MiB => 9,
            Self::SustainedStream9MiB => 10,
            Self::Reconnect => 11,
            Self::PublicationEligibility => 12,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::SourceDiscovery => "source_discovery",
            Self::Parse => "parse",
            Self::ProtocolCompatibility => "protocol_compatibility",
            Self::TransportReachability => "transport_reachability",
            Self::CandidateEligibility => "candidate_eligibility",
            Self::LightConsumerCompatibility => "light_consumer_compatibility",
            Self::HttpHandshake => "http_handshake",
            Self::LightPrecheck => "light_precheck",
            Self::StrictValidation => "strict_validation",
            Self::Reconnect => "reconnect",
            Self::PublicationEligibility => "publication_eligibility",
            Self::Stability1MiB => "stability_1_mib",
            Self::SustainedStream9MiB => "sustained_stream_9_mib",
        }
    }
}

impl TargetProfile {
    fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::HttpHandshakePrimary => "http_handshake_primary",
            Self::HttpHandshakeFallback => "http_handshake_fallback",
            Self::LightPrecheckPrimary => "light_precheck_primary",
            Self::LightPrecheckFallback => "light_precheck_fallback",
            Self::TransferStabilityPool => "transfer_stability_pool",
            Self::SustainedStreamTargetPool => "sustained_stream_target_pool",
        }
    }
}

fn endpoint_identity(config: &str) -> Option<String> {
    let cleaned = config.split('#').next()?.trim();
    let (scheme, rest) = cleaned.split_once("://")?;
    let host = if scheme.eq_ignore_ascii_case("vmess") {
        let encoded = rest.split('?').next()?.trim();
        let mut padded = encoded.to_string();
        while !padded.len().is_multiple_of(4) {
            padded.push('=');
        }
        let decoded = STANDARD
            .decode(encoded)
            .or_else(|_| URL_SAFE.decode(encoded))
            .or_else(|_| URL_SAFE_NO_PAD.decode(encoded))
            .or_else(|_| STANDARD.decode(&padded))
            .or_else(|_| URL_SAFE.decode(&padded))
            .or_else(|_| URL_SAFE_NO_PAD.decode(&padded))
            .ok()?;
        let value = serde_json::from_slice::<serde_json::Value>(&decoded).ok()?;
        ["add", "address", "server", "host"]
            .iter()
            .find_map(|key| value.get(*key).and_then(serde_json::Value::as_str))?
            .trim()
            .trim_end_matches('.')
            .to_ascii_lowercase()
    } else {
        let url = url::Url::parse(cleaned).ok()?;
        url.host_str()?.trim_end_matches('.').to_ascii_lowercase()
    };
    (!host.is_empty()).then_some(host)
}

pub fn structural_profile_from_config(
    config: &str,
) -> (
    Option<TransportProfile>,
    Option<SecurityProfile>,
    Option<PortBucket>,
) {
    let mut transport = None;
    let mut security = None;
    let mut port = None;

    if let Some((scheme, rest)) = config.split_once("://")
        && scheme.eq_ignore_ascii_case("vmess")
    {
        let encoded = rest.split('#').next().unwrap_or(rest);
        let decoded = STANDARD
            .decode(encoded)
            .or_else(|_| URL_SAFE.decode(encoded))
            .or_else(|_| URL_SAFE_NO_PAD.decode(encoded));
        if let Ok(decoded) = decoded
            && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&decoded)
        {
            transport = transport_profile(value.get("net").and_then(serde_json::Value::as_str));
            security = security_profile(value.get("tls").and_then(serde_json::Value::as_str));
            port = value
                .get("port")
                .and_then(|value| value.as_u64().or_else(|| value.as_str()?.parse().ok()))
                .and_then(|value| u16::try_from(value).ok());
        }
    }

    if let Ok(url) = url::Url::parse(config) {
        for (key, value) in url.query_pairs() {
            if key.eq_ignore_ascii_case("type") || key.eq_ignore_ascii_case("network") {
                transport = transport_profile(Some(value.as_ref()));
            } else if key.eq_ignore_ascii_case("security") || key.eq_ignore_ascii_case("tls") {
                security = security_profile(Some(value.as_ref()));
            }
        }
        port = url.port().or(port);
    }

    (transport, security, port_bucket(port))
}

fn transport_profile(value: Option<&str>) -> Option<TransportProfile> {
    match value?.trim().to_ascii_lowercase().as_str() {
        "tcp" | "raw" => Some(TransportProfile::Tcp),
        "ws" | "websocket" => Some(TransportProfile::WebSocket),
        "grpc" => Some(TransportProfile::Grpc),
        "xhttp" | "splithttp" => Some(TransportProfile::Xhttp),
        "httpupgrade" => Some(TransportProfile::HttpUpgrade),
        "h2" | "http2" => Some(TransportProfile::Http2),
        "quic" => Some(TransportProfile::Quic),
        "wireguard" | "wg" => Some(TransportProfile::Wireguard),
        "" => None,
        _ => Some(TransportProfile::Other),
    }
}

fn security_profile(value: Option<&str>) -> Option<SecurityProfile> {
    match value?.trim().to_ascii_lowercase().as_str() {
        "none" | "false" => Some(SecurityProfile::None),
        "tls" | "true" => Some(SecurityProfile::Tls),
        "reality" => Some(SecurityProfile::Reality),
        "xtls" => Some(SecurityProfile::Xtls),
        "" => None,
        _ => Some(SecurityProfile::Other),
    }
}

fn port_bucket(port: Option<u16>) -> Option<PortBucket> {
    match port? {
        80 | 443 | 8080 | 8443 | 2053 | 2083 | 2087 | 2096 => Some(PortBucket::Web),
        22 | 53 | 123 | 465 | 587 | 993 | 995 => Some(PortBucket::AlternateService),
        _ => Some(PortBucket::Other),
    }
}

pub fn validate_stage_transitions(records: &[ObservationRecord]) -> Result<(), String> {
    let mut groups =
        HashMap::<(String, Option<String>, Option<String>, u32), Vec<&ObservationRecord>>::new();
    for record in records {
        record.validate()?;
        if record.attempt_index == 0 {
            groups
                .entry((
                    record.candidate_fingerprint.clone(),
                    record.source_fingerprint.clone(),
                    record.run_id.clone(),
                    record.attempt_index,
                ))
                .or_default()
                .push(record);
        }
    }

    for observations in groups.values_mut() {
        observations.sort_by_key(|record| (record.observed_at, record.stage.order()));
        let mut previous_stage = None;
        let mut previous_stage_blocked = false;
        for record in observations.iter() {
            let stage = record.stage.order();
            if previous_stage.is_some_and(|previous| stage < previous) {
                return Err(
                    "observation stage order regressed within a candidate attempt".to_string(),
                );
            }
            let diagnostic_sidecar = record.evidence_kind == Some(EvidenceKind::ReusedPrecheck)
                || matches!(
                    record.stage,
                    ObservationStage::StrictValidation | ObservationStage::Reconnect
                );
            if previous_stage.is_some_and(|previous| stage > previous)
                && previous_stage_blocked
                && !diagnostic_sidecar
                && record.outcome != ObservationOutcome::NotTested
            {
                return Err("candidate advanced after a non-pass validation outcome".to_string());
            }
            if !diagnostic_sidecar {
                previous_stage_blocked |= matches!(
                    record.outcome,
                    ObservationOutcome::Fail
                        | ObservationOutcome::Unknown
                        | ObservationOutcome::TargetUnavailable
                );
            }
            previous_stage = Some(stage);
        }
    }
    Ok(())
}

pub fn protocol_from_config(config: &str) -> Protocol {
    let Some((scheme, _)) = config.split_once("://") else {
        return Protocol::Unknown;
    };
    match scheme.to_ascii_lowercase().as_str() {
        "vless" => Protocol::Vless,
        "vmess" => Protocol::Vmess,
        "trojan" => Protocol::Trojan,
        "ss" | "shadowsocks" => Protocol::Shadowsocks,
        "hysteria" => Protocol::Hysteria,
        "hysteria2" | "hy2" => Protocol::Hysteria2,
        "tuic" => Protocol::Tuic,
        "socks" | "socks4" | "socks4a" | "socks5" | "socks5h" => Protocol::Socks,
        "http" => Protocol::Http,
        "wireguard" => Protocol::Wireguard,
        _ => Protocol::Unknown,
    }
}

fn retain_latest_records(
    mut records: Vec<ObservationRecord>,
    maximum: usize,
) -> (Vec<ObservationRecord>, usize) {
    records.sort_by(|left, right| {
        left.observed_at
            .cmp(&right.observed_at)
            .then_with(|| left.observation_id.cmp(&right.observation_id))
    });
    let evicted = records.len().saturating_sub(maximum);
    if evicted > 0 {
        records.drain(..evicted);
    }
    (records, evicted)
}

pub fn append_jsonl(
    path: &Path,
    key: &ObservationKey,
    records: impl IntoIterator<Item = ObservationRecord>,
    now: u64,
) -> Result<usize, String> {
    let mut by_id = HashMap::<String, ObservationRecord>::new();
    let mut existing_ids = HashMap::<String, ObservationRecord>::new();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| {
            format!(
                "cannot create observation store directory {}: {error}",
                parent.display()
            )
        })?;
    }
    let _lock = StoreLock::acquire(path)?;
    if path.is_file() {
        let metadata = fs::metadata(path).map_err(|error| {
            format!(
                "cannot inspect observation store {}: {error}",
                path.display()
            )
        })?;
        if metadata.len() > MAX_STORE_BYTES {
            return Err(format!(
                "observation store {} exceeds the {} byte limit",
                path.display(),
                MAX_STORE_BYTES
            ));
        }

        let existing = fs::read_to_string(path).map_err(|error| {
            format!("cannot read observation store {}: {error}", path.display())
        })?;
        for (index, line) in existing.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let record = serde_json::from_str::<ObservationRecord>(line).map_err(|error| {
                format!("invalid observation record on line {}: {error}", index + 1)
            })?;
            key.verify_record(&record).map_err(|error| {
                format!("invalid observation record on line {}: {error}", index + 1)
            })?;
            if record.observed_at > now {
                return Err(format!(
                    "observation record on line {} has a future timestamp",
                    index + 1
                ));
            }
            if let Some(previous) = existing_ids.get(&record.observation_id) {
                if previous != &record {
                    return Err(
                        "Observation ID collision in existing store: identical IDs refer to different records"
                            .to_string(),
                    );
                }
            } else {
                existing_ids.insert(record.observation_id.clone(), record.clone());
            }
            if now.saturating_sub(record.observed_at) <= RETENTION_SECONDS {
                by_id.insert(record.observation_id.clone(), record);
            }
        }
    }

    let mut incoming_ids = std::collections::HashSet::new();
    for record in records {
        key.verify_record(&record)?;
        if record.observed_at > now {
            return Err("incoming observation has a future timestamp".to_string());
        }
        if let Some(existing) = existing_ids.get(&record.observation_id) {
            if existing != &record {
                return Err(
                    "Observation ID collision: identical IDs refer to different records"
                        .to_string(),
                );
            }
        } else {
            existing_ids.insert(record.observation_id.clone(), record.clone());
        }
        if now.saturating_sub(record.observed_at) > RETENTION_SECONDS {
            continue;
        }
        if let Some(existing) = by_id.get(&record.observation_id) {
            if existing != &record {
                return Err(
                    "Observation ID collision: identical IDs refer to different records"
                        .to_string(),
                );
            }
        } else {
            incoming_ids.insert(record.observation_id.clone());
            by_id.insert(record.observation_id.clone(), record);
        }
    }

    let (retained, evicted) = retain_latest_records(by_id.into_values().collect(), MAX_RECORDS);
    if evicted > 0 {
        eprintln!(
            "[WARN] [Observation V2] Record cap reached | retained: {} | oldest evicted: {}",
            retained.len(),
            evicted
        );
    }
    let retained_ids = retained
        .iter()
        .map(|record| record.observation_id.as_str())
        .collect::<std::collections::HashSet<_>>();
    let accepted = incoming_ids
        .iter()
        .filter(|observation_id| retained_ids.contains(observation_id.as_str()))
        .count();

    validate_stage_transitions(&retained)?;
    let mut body = Vec::new();
    for record in &retained {
        serde_json::to_writer(&mut body, record)
            .map_err(|error| format!("cannot serialize observation record: {error}"))?;
        body.push(b'\n');
    }
    if body.len() as u64 > MAX_STORE_BYTES {
        return Err(format!(
            "serialized observation store exceeds the {} byte limit",
            MAX_STORE_BYTES
        ));
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_nanos();
    let temporary = path.with_file_name(format!(
        "{}.tmp-{}-{nonce}",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("observations.jsonl"),
        std::process::id()
    ));
    if let Err(error) = fs::write(&temporary, body) {
        let _ = fs::remove_file(&temporary);
        return Err(format!(
            "cannot write temporary observation store {}: {error}",
            temporary.display()
        ));
    }
    fs::rename(&temporary, path).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        format!(
            "cannot replace observation store {}: {error}",
            path.display()
        )
    })?;

    Ok(accepted)
}

pub fn key_scoped_store_path(
    path: &Path,
    key: &ObservationKey,
) -> Result<std::path::PathBuf, String> {
    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| "Observation store path must have a valid file name".to_string())?;
    Ok(path.with_file_name(format!("{file_name}.{}", key.key_id())))
}

pub struct ObservationStore {
    key: ObservationKey,
    path: PathBuf,
    speed_prior_scores: HashMap<String, (f64, bool)>,
}

impl ObservationStore {
    pub fn from_env(base_path: &Path) -> Result<Option<Self>, String> {
        let Some(key) = ObservationKey::from_env()? else {
            return Ok(None);
        };
        Self::with_key(base_path, key).map(Some)
    }

    pub fn with_key(base_path: &Path, key: ObservationKey) -> Result<Self, String> {
        let path = key_scoped_store_path(base_path, &key)?;
        Ok(Self {
            key,
            path,
            speed_prior_scores: HashMap::new(),
        })
    }

    pub fn set_speed_prior_scores(
        &mut self,
        scores: HashMap<String, (f64, bool)>,
    ) -> Result<(), String> {
        if scores.iter().any(|(fingerprint, (score, _))| {
            !is_hex(fingerprint, 64) || !score.is_finite() || !(0.0..=1.0).contains(score)
        }) {
            return Err(
                "Speed-prior score map contains an invalid fingerprint or score".to_string(),
            );
        }
        self.speed_prior_scores = scores;
        Ok(())
    }

    fn metadata_for_candidate(
        &self,
        candidate_fingerprint: &str,
        mut metadata: ObservationMetadata,
    ) -> ObservationMetadata {
        if metadata.speed_prior_score.is_none() {
            if let Some((score, available)) = self.speed_prior_scores.get(candidate_fingerprint) {
                metadata.speed_prior_score = Some(*score);
                metadata.speed_prior_available = Some(*available);
            }
        } else if metadata.speed_prior_available.is_none() {
            metadata.speed_prior_available = Some(true);
        }
        metadata
    }

    pub fn create_record(&self, input: ObservationInput<'_>) -> Result<ObservationRecord, String> {
        let fingerprint = self.key.candidate_fingerprint(input.config);
        let metadata = self.metadata_for_candidate(&fingerprint, ObservationMetadata::default());
        self.key.create_record_internal(input, metadata, false)
    }

    pub fn create_record_with_metadata(
        &self,
        input: ObservationInput<'_>,
        metadata: ObservationMetadata,
    ) -> Result<ObservationRecord, String> {
        let fingerprint = self.key.candidate_fingerprint(input.config);
        let metadata = self.metadata_for_candidate(&fingerprint, metadata);
        self.key.create_record_internal(input, metadata, true)
    }

    pub fn append(
        &self,
        records: impl IntoIterator<Item = ObservationRecord>,
        now: u64,
    ) -> Result<usize, String> {
        append_jsonl(&self.path, &self.key, records, now)
    }


    fn inventory_checkpoint_path(&self) -> PathBuf {
        self.path.with_file_name(format!(
            "observations-v2.inventory.{}.json",
            self.key.key_id()
        ))
    }

    fn write_inventory_checkpoint(&self, now: u64) -> Result<(), String> {
        let run_id = std::env::var("GITHUB_RUN_ID")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .map(|value| {
                let attempt = std::env::var("GITHUB_RUN_ATTEMPT")
                    .unwrap_or_else(|_| "1".to_string());
                format!("{value}_{attempt}")
            })
            .unwrap_or_else(|| format!("local_{now}_{}", std::process::id()));
        if run_id.len() > 64
            || !run_id.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
            })
        {
            return Err("Observation inventory checkpoint run ID is invalid".to_string());
        }

        let mut payload = Vec::new();
        append_component(&mut payload, self.key.key_id().as_bytes());
        append_component(&mut payload, &now.to_be_bytes());
        append_component(&mut payload, run_id.as_bytes());
        let signature = self.key.sign_hex(b"inventory-checkpoint", &payload);
        let checkpoint = serde_json::json!({
            "schema_version": 1,
            "key_id": self.key.key_id(),
            "pruned_at": now,
            "run_id": run_id,
            "signature": signature,
        });
        let mut body = serde_json::to_vec(&checkpoint)
            .map_err(|error| format!("cannot serialize Observation V2 inventory checkpoint: {error}"))?;
        body.push(b'\n');

        let path = self.inventory_checkpoint_path();
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let temporary = path.with_file_name(format!(
            "{}.tmp-{}-{nonce}",
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("observations-v2.inventory.json"),
            std::process::id()
        ));
        if let Err(error) = fs::write(&temporary, body) {
            let _ = fs::remove_file(&temporary);
            return Err(format!(
                "cannot write temporary Observation V2 inventory checkpoint {}: {error}",
                temporary.display()
            ));
        }
        fs::rename(&temporary, &path).map_err(|error| {
            let _ = fs::remove_file(&temporary);
            format!(
                "cannot replace Observation V2 inventory checkpoint {}: {error}",
                path.display()
            )
        })?;
        Ok(())
    }

    pub fn prune_inventory(
        &self,
        active_candidate_sources: &HashMap<String, HashSet<String>>,
        active_sources: &HashSet<String>,
        now: u64,
    ) -> Result<(usize, usize, usize), String> {
        if active_candidate_sources.is_empty()
            || active_sources.is_empty()
            || active_candidate_sources.iter().any(|(candidate, sources)| {
                !is_hex(candidate, 64)
                    || sources.is_empty()
                    || sources.iter().any(|fingerprint| !is_hex(fingerprint, 64))
            })
            || active_sources.iter().any(|fingerprint| !is_hex(fingerprint, 64))
        {
            return Err("Observation inventory is empty or contains an invalid fingerprint".to_string());
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "cannot create observation store directory {}: {error}",
                    parent.display()
                )
            })?;
        }
        let _lock = StoreLock::acquire(&self.path)?;
        if !self.path.is_file() {
            self.write_inventory_checkpoint(now)?;
            return Ok((0, 0, 0));
        }

        let metadata = fs::metadata(&self.path).map_err(|error| {
            format!(
                "cannot inspect observation store {}: {error}",
                self.path.display()
            )
        })?;
        if metadata.len() > MAX_STORE_BYTES {
            return Err(format!(
                "observation store {} exceeds the {} byte limit",
                self.path.display(),
                MAX_STORE_BYTES
            ));
        }

        let contents = fs::read_to_string(&self.path).map_err(|error| {
            format!(
                "cannot read observation store {}: {error}",
                self.path.display()
            )
        })?;
        let source_discovery_fingerprint =
            self.key.candidate_fingerprint(SOURCE_DISCOVERY_CONFIG);
        let mut identities = HashMap::<String, ObservationRecord>::new();
        let mut records = HashMap::<String, ObservationRecord>::new();
        let mut inactive_removed = 0usize;
        let mut expired_removed = 0usize;

        for (index, line) in contents.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let record = serde_json::from_str::<ObservationRecord>(line).map_err(|error| {
                format!("invalid observation record on line {}: {error}", index + 1)
            })?;
            self.key.verify_record(&record).map_err(|error| {
                format!("invalid observation record on line {}: {error}", index + 1)
            })?;
            if record.observed_at > now {
                return Err(format!(
                    "observation record on line {} has a future timestamp",
                    index + 1
                ));
            }
            if let Some(previous) = identities.get(&record.observation_id) {
                if previous != &record {
                    return Err(
                        "Observation ID collision in store: identical IDs refer to different records"
                            .to_string(),
                    );
                }
            } else {
                identities.insert(record.observation_id.clone(), record.clone());
            }

            if now.saturating_sub(record.observed_at) > RETENTION_SECONDS {
                expired_removed += 1;
                continue;
            }

            let current_source_health = record.candidate_fingerprint
                == source_discovery_fingerprint
                && record
                    .source_fingerprint
                    .as_deref()
                    .is_some_and(|fingerprint| active_sources.contains(fingerprint));
            let current_candidate_source = record.source_fingerprint.as_deref().is_some_and(
                |source_fingerprint| {
                    active_candidate_sources
                        .get(&record.candidate_fingerprint)
                        .is_some_and(|fingerprints| fingerprints.contains(source_fingerprint))
                },
            );
            if current_candidate_source
                || record.source_fingerprint.is_none()
                || current_source_health
            {
                records.insert(record.observation_id.clone(), record);
            } else {
                inactive_removed += 1;
            }
        }

        let (retained, evicted) =
            retain_latest_records(records.into_values().collect(), MAX_RECORDS);
        validate_stage_transitions(&retained)?;
        if inactive_removed == 0 && expired_removed == 0 && evicted == 0 {
            self.write_inventory_checkpoint(now)?;
            return Ok((0, 0, 0));
        }

        let mut body = Vec::new();
        for record in &retained {
            serde_json::to_writer(&mut body, record)
                .map_err(|error| format!("cannot serialize observation record: {error}"))?;
            body.push(b'\n');
        }
        if body.len() as u64 > MAX_STORE_BYTES {
            return Err(format!(
                "serialized observation store exceeds the {} byte limit",
                MAX_STORE_BYTES
            ));
        }

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let temporary = self.path.with_file_name(format!(
            "{}.tmp-{}-{nonce}",
            self.path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("observations.jsonl"),
            std::process::id()
        ));
        if let Err(error) = fs::write(&temporary, body) {
            let _ = fs::remove_file(&temporary);
            return Err(format!(
                "cannot write temporary observation store {}: {error}",
                temporary.display()
            ));
        }
        fs::rename(&temporary, &self.path).map_err(|error| {
            let _ = fs::remove_file(&temporary);
            format!(
                "cannot replace observation store {}: {error}",
                self.path.display()
            )
        })?;
        self.write_inventory_checkpoint(now)?;

        Ok((inactive_removed, expired_removed, evicted))
    }

        &self,
        active_candidate_sources: &HashMap<String, HashSet<String>>,
        active_sources: &HashSet<String>,
        now: u64,
    ) -> Result<(usize, usize, usize), String> {
        if active_candidate_sources.iter().any(|(candidate, sources)| {
            !is_hex(candidate, 64) || sources.iter().any(|fingerprint| !is_hex(fingerprint, 64))
        }) || active_sources.iter().any(|fingerprint| !is_hex(fingerprint, 64))
        {
            return Err("Observation inventory contains an invalid fingerprint".to_string());
        }
        if !self.path.is_file() {
            return Ok((0, 0, 0));
        }

        let _lock = StoreLock::acquire(&self.path)?;
        let metadata = fs::metadata(&self.path).map_err(|error| {
            format!(
                "cannot inspect observation store {}: {error}",
                self.path.display()
            )
        })?;
        if metadata.len() > MAX_STORE_BYTES {
            return Err(format!(
                "observation store {} exceeds the {} byte limit",
                self.path.display(),
                MAX_STORE_BYTES
            ));
        }

        let contents = fs::read_to_string(&self.path).map_err(|error| {
            format!(
                "cannot read observation store {}: {error}",
                self.path.display()
            )
        })?;
        let source_discovery_fingerprint =
            self.key.candidate_fingerprint(SOURCE_DISCOVERY_CONFIG);
        let mut identities = HashMap::<String, ObservationRecord>::new();
        let mut records = HashMap::<String, ObservationRecord>::new();
        let mut inactive_removed = 0usize;
        let mut expired_removed = 0usize;

        for (index, line) in contents.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let record = serde_json::from_str::<ObservationRecord>(line).map_err(|error| {
                format!("invalid observation record on line {}: {error}", index + 1)
            })?;
            self.key.verify_record(&record).map_err(|error| {
                format!("invalid observation record on line {}: {error}", index + 1)
            })?;
            if record.observed_at > now {
                return Err(format!(
                    "observation record on line {} has a future timestamp",
                    index + 1
                ));
            }
            if let Some(previous) = identities.get(&record.observation_id) {
                if previous != &record {
                    return Err(
                        "Observation ID collision in store: identical IDs refer to different records"
                            .to_string(),
                    );
                }
            } else {
                identities.insert(record.observation_id.clone(), record.clone());
            }

            if now.saturating_sub(record.observed_at) > RETENTION_SECONDS {
                expired_removed += 1;
                continue;
            }

            let current_source_health = record.candidate_fingerprint
                == source_discovery_fingerprint
                && record
                    .source_fingerprint
                    .as_deref()
                    .is_some_and(|fingerprint| active_sources.contains(fingerprint));
            let current_candidate_source = record.source_fingerprint.as_deref().is_some_and(
                |source_fingerprint| {
                    active_candidate_sources
                        .get(&record.candidate_fingerprint)
                        .is_some_and(|fingerprints| fingerprints.contains(source_fingerprint))
                },
            );
            if current_candidate_source || record.source_fingerprint.is_none() || current_source_health {
                records.insert(record.observation_id.clone(), record);
            } else {
                inactive_removed += 1;
            }
        }

        let (retained, evicted) = retain_latest_records(records.into_values().collect(), MAX_RECORDS);
        validate_stage_transitions(&retained)?;
        if inactive_removed == 0 && expired_removed == 0 && evicted == 0 {
            return Ok((0, 0, 0));
        }

        let mut body = Vec::new();
        for record in &retained {
            serde_json::to_writer(&mut body, record)
                .map_err(|error| format!("cannot serialize observation record: {error}"))?;
            body.push(b'\n');
        }
        if body.len() as u64 > MAX_STORE_BYTES {
            return Err(format!(
                "serialized observation store exceeds the {} byte limit",
                MAX_STORE_BYTES
            ));
        }

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let temporary = self.path.with_file_name(format!(
            "{}.tmp-{}-{nonce}",
            self.path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("observations.jsonl"),
            std::process::id()
        ));
        if let Err(error) = fs::write(&temporary, body) {
            let _ = fs::remove_file(&temporary);
            return Err(format!(
                "cannot write temporary observation store {}: {error}",
                temporary.display()
            ));
        }
        fs::rename(&temporary, &self.path).map_err(|error| {
            let _ = fs::remove_file(&temporary);
            format!(
                "cannot replace observation store {}: {error}",
                self.path.display()
            )
        })?;

        Ok((inactive_removed, expired_removed, evicted))
    }

    pub fn read(&self, now: u64) -> Result<Vec<ObservationRecord>, String> {
        if !self.path.is_file() {
            return Ok(Vec::new());
        }

        let _lock = StoreLock::acquire(&self.path)?;
        let metadata = fs::metadata(&self.path).map_err(|error| {
            format!(
                "cannot inspect observation store {}: {error}",
                self.path.display()
            )
        })?;
        if metadata.len() > MAX_STORE_BYTES {
            return Err(format!(
                "observation store {} exceeds the {} byte limit",
                self.path.display(),
                MAX_STORE_BYTES
            ));
        }

        let contents = fs::read_to_string(&self.path).map_err(|error| {
            format!(
                "cannot read observation store {}: {error}",
                self.path.display()
            )
        })?;
        let mut identities = HashMap::<String, ObservationRecord>::new();
        let mut records = HashMap::<String, ObservationRecord>::new();
        for (index, line) in contents.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let record = serde_json::from_str::<ObservationRecord>(line).map_err(|error| {
                format!("invalid observation record on line {}: {error}", index + 1)
            })?;
            self.key.verify_record(&record).map_err(|error| {
                format!("invalid observation record on line {}: {error}", index + 1)
            })?;
            if record.observed_at > now {
                return Err(format!(
                    "observation record on line {} has a future timestamp",
                    index + 1
                ));
            }
            if let Some(previous) = identities.get(&record.observation_id) {
                if previous != &record {
                    return Err(
                        "Observation ID collision in store: identical IDs refer to different records"
                            .to_string(),
                    );
                }
            } else {
                identities.insert(record.observation_id.clone(), record.clone());
            }
            if now.saturating_sub(record.observed_at) <= RETENTION_SECONDS {
                records.insert(record.observation_id.clone(), record);
            }
        }

        let (retained, _) = retain_latest_records(records.into_values().collect(), MAX_RECORDS);
        validate_stage_transitions(&retained)?;
        Ok(retained)
    }

    pub fn key(&self) -> &ObservationKey {
        &self.key
    }

    pub fn key_id(&self) -> &str {
        self.key.key_id()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

const STORE_LOCK_TIMEOUT: Duration = Duration::from_secs(10);

struct StoreLock {
    _file: fs::File,
}

impl StoreLock {
    fn acquire(store_path: &Path) -> Result<Self, String> {
        let file_name = store_path
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| "Observation store path must have a valid file name".to_string())?;
        let path = store_path.with_file_name(format!("{file_name}.lock"));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|error| {
                format!(
                    "cannot open observation store lock {}: {error}",
                    path.display()
                )
            })?;
        let started = Instant::now();

        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { _file: file }),
                Err(TryLockError::WouldBlock) => {
                    if started.elapsed() >= STORE_LOCK_TIMEOUT {
                        return Err("timed out waiting for observation store lock".to_string());
                    }
                    thread::sleep(Duration::from_millis(20));
                }
                Err(TryLockError::Error(error)) => {
                    return Err(format!("cannot acquire observation store lock: {error}"));
                }
            }
        }
    }
}

pub fn now_unix_seconds() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(|error| format!("system clock is before Unix epoch: {error}"))
}

fn candidate_identity(config: &str) -> Vec<u8> {
    let cleaned = config.split('#').next().unwrap_or(config).trim();
    let Some((scheme, rest)) = cleaned.split_once("://") else {
        return cleaned.as_bytes().to_vec();
    };
    if scheme.eq_ignore_ascii_case("vmess") {
        let payload = rest.trim();
        let mut padded = payload.to_string();
        while !padded.len().is_multiple_of(4) {
            padded.push('=');
        }
        for candidate in [payload, padded.as_str()] {
            for decoded in [
                STANDARD.decode(candidate),
                URL_SAFE.decode(candidate),
                URL_SAFE_NO_PAD.decode(candidate),
            ]
            .into_iter()
            .flatten()
            {
                if let Ok(mut value) = serde_json::from_slice::<serde_json::Value>(&decoded) {
                    if let Some(object) = value.as_object_mut() {
                        object.remove("ps");
                    }
                    if let Ok(canonical) = serde_json::to_vec(&value) {
                        return canonical;
                    }
                }
            }
        }
    }
    format!("{}://{}", scheme.to_ascii_lowercase(), rest).into_bytes()
}

fn append_component(output: &mut Vec<u8>, value: &[u8]) {
    output.extend_from_slice(&(value.len() as u64).to_be_bytes());
    output.extend_from_slice(value);
}

fn is_hex(value: &str, expected_length: usize) -> bool {
    value.len() == expected_length && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn signing_message(domain: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut message = Vec::with_capacity(domain.len() + payload.len() + 2);
    message.extend_from_slice(b"ProxyRift Observation V2\0");
    append_component(&mut message, domain);
    append_component(&mut message, payload);
    message
}

fn hex_decode(value: &str) -> Result<Vec<u8>, String> {
    let (pairs, remainder) = value.as_bytes().as_chunks::<2>();
    if !remainder.is_empty() {
        return Err("Observation signature is not valid hexadecimal".to_string());
    }
    pairs
        .iter()
        .map(|pair| {
            let pair = std::str::from_utf8(pair)
                .map_err(|_| "Observation signature is not valid hexadecimal".to_string())?;
            u8::from_str_radix(pair, 16)
                .map_err(|_| "Observation signature is not valid hexadecimal".to_string())
        })
        .collect()
}

fn hex_encode(value: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(value.len() * 2);
    for byte in value {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::{
        FailureCategory, MAX_RECORDS, MAX_STORE_BYTES, ObservationInput, ObservationKey,
        ObservationMetadata, ObservationOutcome, ObservationStage, ProbeProfile, RETENTION_SECONDS,
        SCHEMA_VERSION, SOURCE_DISCOVERY_CONFIG, TargetHealth, TargetProfile, append_component,
        append_jsonl,
        append_optional_f64, append_optional_u64, backend_as_str, failure_category_as_str,
    };
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use serde_json::Value;
    use std::collections::{HashMap, HashSet};
    use std::fs;
    use std::path::PathBuf;
    use std::thread;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn test_key(secret: &str) -> ObservationKey {
        ObservationKey::from_secret(secret).unwrap()
    }

    fn test_input<'a>(config: &'a str, observed_at: u64) -> ObservationInput<'a> {
        ObservationInput {
            config,
            source_identity: None,
            target_identity: None,
            pipeline_version: None,
            validator_version: None,
            model_version: None,
            target_version: None,
            probe_profile: None,
            run_id: Some("123456789"),
            observed_at,
            attempt_index: 0,
            stage: ObservationStage::LightPrecheck,
            outcome: ObservationOutcome::Pass,
            target_profile: TargetProfile::LightPrecheckPrimary,
            target_health: TargetHealth::Healthy,
            backend: None,
            failure_category: None,
            attempts: 1,
            successes: 1,
            median_latency_ms: Some(50.0),
            jitter_ms: Some(2.0),
            throughput_kbps: None,
            bytes_transferred: None,
            duration_ms: None,
        }
    }

    fn temp_path(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "proxyrift-observation-v2-{label}-{}-{nonce}.jsonl",
            std::process::id()
        ))
    }

    fn cleanup_store(path: &std::path::Path) {
        let _ = fs::remove_file(path);
        if let Some(name) = path.file_name().and_then(|value| value.to_str()) {
            let _ = fs::remove_file(path.with_file_name(format!("{name}.lock")));
            if let Some(key_id) = name.rsplit('.').next()
                && key_id.len() == 16
                && key_id.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                let _ = fs::remove_file(
                    path.with_file_name(format!("observations-v2.inventory.{key_id}.json")),
                );
            }
        }
    }

    #[test]
    fn observation_store_scopes_paths_and_appends_verified_records() {
        let base_path = temp_path("store-wrapper");
        let key = test_key(&"w".repeat(48));
        let store = super::ObservationStore::with_key(&base_path, key).unwrap();
        assert!(store.path().to_string_lossy().contains(store.key_id()));
        let record = store
            .create_record(test_input("socks5://node.example:1080", 1_800_000_000))
            .unwrap();
        assert_eq!(store.append([record.clone()], 1_800_000_000).unwrap(), 1);
        assert_eq!(store.append([record], 1_800_000_000).unwrap(), 0);
        assert_eq!(fs::read_to_string(store.path()).unwrap().lines().count(), 1);
        let lock_path = store.path().with_file_name(format!(
            "{}.lock",
            store.path().file_name().unwrap().to_string_lossy()
        ));
        assert!(lock_path.is_file());
        drop(super::StoreLock::acquire(store.path()).unwrap());
        cleanup_store(store.path());
    }

    #[test]
    fn inventory_pruning_removes_inactive_candidate_sources_and_orphaned_source_health() {
        let base_path = temp_path("inventory-pruning");
        let key = test_key(&"i".repeat(48));
        let store = super::ObservationStore::with_key(&base_path, key).unwrap();
        let now = 1_800_000_000;

        let mut active_input = test_input("socks5://active.example:1080", now - 1);
        active_input.source_identity = Some("source-active");
        let active = store.create_record(active_input).unwrap();

        let mut inactive_input = test_input("socks5://active.example:1080", now - 1);
        inactive_input.source_identity = Some("source-retired");
        let inactive = store.create_record(inactive_input).unwrap();

        let mut active_source_input = test_input(SOURCE_DISCOVERY_CONFIG, now - 1);
        active_source_input.source_identity = Some("source-active");
        active_source_input.stage = ObservationStage::SourceDiscovery;
        active_source_input.target_profile = TargetProfile::None;
        let active_source = store.create_record(active_source_input).unwrap();

        let mut retired_source_input = test_input(SOURCE_DISCOVERY_CONFIG, now - 1);
        retired_source_input.source_identity = Some("source-retired");
        retired_source_input.stage = ObservationStage::SourceDiscovery;
        retired_source_input.target_profile = TargetProfile::None;
        let retired_source = store.create_record(retired_source_input).unwrap();

        let unscoped = store
            .create_record(test_input("socks5://unscoped.example:1080", now - 1))
            .unwrap();

        store
            .append(
                [
                    active.clone(),
                    inactive.clone(),
                    active_source.clone(),
                    retired_source.clone(),
                    unscoped.clone(),
                ],
                now,
            )
            .unwrap();

        let active_source_fingerprint = store
            .key()
            .source_fingerprint("source-active")
            .unwrap();
        let active_candidate_sources = HashMap::from([(
            active.candidate_fingerprint.clone(),
            HashSet::from([active_source_fingerprint.clone()]),
        )]);
        let (inactive_removed, expired_removed, evicted) = store
            .prune_inventory(
                &active_candidate_sources,
                &HashSet::from([active_source_fingerprint]),
                now,
            )
            .unwrap();

        assert_eq!(inactive_removed, 2);
        assert_eq!(expired_removed, 0);
        assert_eq!(evicted, 0);
        let retained = store.read(now).unwrap();
        let retained_ids = retained
            .iter()
            .map(|record| record.observation_id.as_str())
            .collect::<HashSet<_>>();
        assert_eq!(retained.len(), 3);
        assert!(retained_ids.contains(active.observation_id.as_str()));
        assert!(retained_ids.contains(active_source.observation_id.as_str()));
        assert!(retained_ids.contains(unscoped.observation_id.as_str()));
        assert!(!retained_ids.contains(inactive.observation_id.as_str()));
        assert!(!retained_ids.contains(retired_source.observation_id.as_str()));
        let checkpoint_path = store.path().with_file_name(format!(
            "observations-v2.inventory.{}.json",
            store.key_id()
        ));
        let checkpoint: Value = serde_json::from_slice(&fs::read(&checkpoint_path).unwrap()).unwrap();
        let pruned_at = checkpoint["pruned_at"].as_u64().unwrap();
        let run_id = checkpoint["run_id"].as_str().unwrap();
        let mut payload = Vec::new();
        super::append_component(&mut payload, store.key_id().as_bytes());
        super::append_component(&mut payload, &pruned_at.to_be_bytes());
        super::append_component(&mut payload, run_id.as_bytes());
        assert_eq!(
            checkpoint["signature"].as_str().unwrap(),
            store.key().sign_hex(b"inventory-checkpoint", &payload)
        );
        cleanup_store(store.path());
    }

    #[test]
    fn inventory_pruning_rejects_tampered_records_without_mutating_the_store() {
        let base_path = temp_path("inventory-pruning-tampered");
        let key = test_key(&"p".repeat(48));
        let store = super::ObservationStore::with_key(&base_path, key).unwrap();
        let now = 1_800_000_000;
        let mut tampered = store
            .create_record(test_input("socks5://node.example:1080", now - 1))
            .unwrap();
        tampered.target_profile = TargetProfile::None;
        let original = format!("{}\n", serde_json::to_string(&tampered).unwrap());
        fs::write(store.path(), &original).unwrap();
        let active_source = "b".repeat(64);
        let active_candidates = HashMap::from([(
            "a".repeat(64),
            HashSet::from([active_source.clone()]),
        )]);

        assert!(
            store
                .prune_inventory(
                    &active_candidates,
                    &HashSet::from([active_source]),
                    now,
                )
                .is_err()
        );
        assert_eq!(fs::read_to_string(store.path()).unwrap(), original);
        cleanup_store(store.path());
    }

    #[test]
    fn signed_float_metrics_survive_json_round_trip_and_subsequent_appends() {
        let path = temp_path("float-roundtrip");
        let key = test_key(&"f".repeat(48));
        let now = 1_800_000_000;

        let mut first_input = test_input("socks5://float-one.example:1080", now - 1);
        first_input.median_latency_ms = Some(504.76545600000003);
        first_input.jitter_ms = Some(0.1);
        first_input.duration_ms = Some(123.45678901234567);
        let first = key.create_record(first_input).unwrap();

        let serialized = serde_json::to_string(&first).unwrap();
        let restored = serde_json::from_str::<super::ObservationRecord>(&serialized).unwrap();
        assert_eq!(restored, first);
        key.verify_record(&restored).unwrap();

        assert_eq!(append_jsonl(&path, &key, [first.clone()], now).unwrap(), 1);

        let mut second_input = test_input("socks5://float-two.example:1080", now);
        second_input.median_latency_ms = Some(0.10000000000000002);
        second_input.jitter_ms = Some(0.30000000000000004);
        let second = key.create_record(second_input).unwrap();
        assert_eq!(append_jsonl(&path, &key, [second.clone()], now).unwrap(), 1);

        let stored = fs::read_to_string(&path).unwrap();
        let records = stored
            .lines()
            .map(serde_json::from_str::<super::ObservationRecord>)
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(records, vec![first, second]);
        for record in &records {
            key.verify_record(record).unwrap();
        }

        cleanup_store(&path);
    }

    #[test]
    fn observation_store_read_verifies_records_and_applies_retention() {
        let base_path = temp_path("store-read");
        let key = test_key(&"r".repeat(48));
        let store = super::ObservationStore::with_key(&base_path, key).unwrap();
        let now = 1_800_000_000;
        let old = store
            .create_record(test_input(
                "socks5://old.example:1080",
                now - RETENTION_SECONDS - 1,
            ))
            .unwrap();
        let recent = store
            .create_record(test_input("socks5://recent.example:1080", now - 1))
            .unwrap();
        let body = [old, recent.clone()]
            .iter()
            .map(serde_json::to_string)
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
            .join("\n");
        fs::write(store.path(), format!("{body}\n")).unwrap();

        let records = store.read(now).unwrap();
        assert_eq!(records, vec![recent]);
        cleanup_store(store.path());
    }

    #[test]
    fn observation_store_read_rejects_tampering_and_future_timestamps() {
        let base_path = temp_path("store-read-invalid");
        let key = test_key(&"t".repeat(48));
        let store = super::ObservationStore::with_key(&base_path, key).unwrap();
        let now = 1_800_000_000;
        let record = store
            .create_record(test_input("socks5://node.example:1080", now - 1))
            .unwrap();
        let original = serde_json::to_string(&record).unwrap();
        let mut tampered = record.clone();
        tampered.successes += 1;
        fs::write(
            store.path(),
            format!("{}\n", serde_json::to_string(&tampered).unwrap()),
        )
        .unwrap();
        assert!(store.read(now).is_err());
        assert_eq!(
            fs::read_to_string(store.path()).unwrap(),
            format!("{}\n", serde_json::to_string(&tampered).unwrap())
        );

        let future = store
            .create_record(test_input("socks5://future.example:1080", now + 1))
            .unwrap();
        fs::write(
            store.path(),
            format!("{}\n", serde_json::to_string(&future).unwrap()),
        )
        .unwrap();
        assert!(store.read(now).is_err());
        assert_ne!(original, serde_json::to_string(&future).unwrap());
        cleanup_store(store.path());
    }

    #[test]
    fn append_rejects_stage_regression_without_mutating_store() {
        let path = temp_path("stage-regression");
        let key = test_key(&"s".repeat(48));
        let now = 1_800_000_000;
        let config = "socks5://node.example:1080";

        let mut transport_input = test_input(config, now - 2);
        transport_input.stage = ObservationStage::TransportReachability;
        transport_input.target_profile = TargetProfile::None;
        let transport = key.create_record(transport_input).unwrap();

        let mut strict_input = test_input(config, now - 1);
        strict_input.stage = ObservationStage::StrictValidation;
        strict_input.target_profile = TargetProfile::HttpHandshakePrimary;
        let strict = key.create_record(strict_input).unwrap();

        assert_eq!(
            append_jsonl(&path, &key, [transport, strict], now).unwrap(),
            2
        );
        let original = fs::read_to_string(&path).unwrap();

        let mut regressed_input = test_input(config, now);
        regressed_input.stage = ObservationStage::HttpHandshake;
        regressed_input.target_profile = TargetProfile::HttpHandshakePrimary;
        let regressed = key.create_record(regressed_input).unwrap();

        assert!(append_jsonl(&path, &key, [regressed], now).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original);
        cleanup_store(&path);
    }

    #[test]
    fn concurrent_appenders_do_not_lose_observations() {
        let path = temp_path("concurrent");
        let secret = "q".repeat(48);
        let now = 1_800_000_000;
        let writers = 8;
        let mut handles = Vec::new();

        for index in 0..writers {
            let path = path.clone();
            let secret = secret.clone();
            handles.push(thread::spawn(move || {
                let key = test_key(&secret);
                let config = format!("socks5://node-{index}.example:1080");
                let record = key.create_record(test_input(&config, now - 1)).unwrap();
                append_jsonl(&path, &key, [record], now).unwrap()
            }));
        }

        for handle in handles {
            assert_eq!(handle.join().unwrap(), 1);
        }

        let key = test_key(&secret);
        let body = fs::read_to_string(&path).unwrap();
        let records = body
            .lines()
            .map(|line| serde_json::from_str::<super::ObservationRecord>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(records.len(), writers);
        for record in &records {
            key.verify_record(record).unwrap();
        }
        let lock_path = path.with_file_name(format!(
            "{}.lock",
            path.file_name().unwrap().to_string_lossy()
        ));
        assert!(lock_path.is_file());
        drop(super::StoreLock::acquire(&path).unwrap());
        cleanup_store(&path);
    }

    #[test]
    fn metadata_records_store_only_coarse_vantage_and_structural_fields() {
        let config = "vless://user:password@private-node.example:443?type=ws&security=reality&token=private-token#label";
        let key = test_key(&"v".repeat(48));
        let record = key
            .create_record_with_metadata(
                test_input(config, 1_800_000_000),
                super::ObservationMetadata {
                    probe_vantage: Some(super::ProbeVantage {
                        country_code: Some("NL".to_string()),
                        region_code: Some("NH".to_string()),
                        asn: Some("AS12345".to_string()),
                        network_type: Some(super::ProbeNetworkType::Fixed),
                        software_version: Some("probe-1.2".to_string()),
                    }),
                    evidence_kind: Some(super::EvidenceKind::DirectProbe),
                    target_count: Some(2),
                    target_success_count: Some(2),
                    speed_prior_score: None,
                    speed_prior_available: None,
                },
            )
            .unwrap();

        assert_eq!(
            record.transport_profile,
            Some(super::TransportProfile::WebSocket)
        );
        assert_eq!(
            record.security_profile,
            Some(super::SecurityProfile::Reality)
        );
        assert_eq!(record.port_bucket, Some(super::PortBucket::Web));
        assert_eq!(record.target_count, Some(2));
        assert_eq!(record.target_success_count, Some(2));
        let serialized = serde_json::to_string(&record).unwrap();
        for secret in [
            "user",
            "password",
            "private-node.example",
            "private-token",
            "label",
            "vless://",
            ":443",
            "token=",
        ] {
            assert!(!serialized.contains(secret));
        }
        assert!(serialized.contains("NL"));
        assert!(serialized.contains("AS12345"));
    }

    #[test]
    fn legacy_hmac_identity_remains_valid_with_old_provenance_fields() {
        let key = test_key(&"l".repeat(48));
        let config = "vless://user:password@node.example:443?security=tls";
        let mut input = test_input(config, 1_800_000_000);
        input.source_identity = Some("source-identity");
        input.target_identity = Some("https://target.example/check");
        input.pipeline_version = Some("pipeline-1");
        input.validator_version = Some("validator-1");
        let record = key.create_record(input).unwrap();
        key.verify_record(&record).unwrap();

        let mut legacy_json = serde_json::to_value(record).unwrap();
        let fields = legacy_json.as_object_mut().unwrap();
        for field in [
            "probe_vantage",
            "evidence_kind",
            "transport_profile",
            "security_profile",
            "port_bucket",
            "target_count",
            "target_success_count",
        ] {
            fields.remove(field);
        }
        let legacy: super::ObservationRecord = serde_json::from_value(legacy_json).unwrap();
        assert!(legacy.probe_vantage.is_none());
        assert!(legacy.transport_profile.is_none());
        key.verify_record(&legacy).unwrap();
    }

    #[test]
    fn coarse_probe_vantage_rejects_precise_or_malformed_values() {
        let valid = super::ProbeVantage {
            country_code: Some("NL".to_string()),
            region_code: Some("NH".to_string()),
            asn: Some("AS12345".to_string()),
            network_type: Some(super::ProbeNetworkType::Fixed),
            software_version: Some("runner-1.0".to_string()),
        };
        assert!(valid.validate().is_ok());

        let mut invalid = valid.clone();
        invalid.country_code = Some("Amsterdam".to_string());
        assert!(invalid.validate().is_err());

        let mut invalid = valid.clone();
        invalid.region_code = Some("52.37,4.90".to_string());
        assert!(invalid.validate().is_err());

        let mut invalid = valid;
        invalid.asn = Some("203.0.113.4".to_string());
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn target_sample_counts_match_outcome_evidence() {
        let key = test_key(&"c".repeat(48));
        let config = "socks5://node.example:1080";
        let pass = key
            .create_record_with_metadata(
                test_input(config, 1_800_000_000),
                super::ObservationMetadata {
                    target_count: Some(3),
                    target_success_count: Some(2),
                    ..super::ObservationMetadata::default()
                },
            )
            .unwrap();
        assert_eq!(pass.target_success_count, Some(2));

        let mut failed_input = test_input(config, 1_800_000_000);
        failed_input.outcome = ObservationOutcome::Fail;
        failed_input.successes = 0;
        failed_input.failure_category = Some(FailureCategory::ProxyTimeout);
        assert!(
            key.create_record_with_metadata(
                failed_input,
                super::ObservationMetadata {
                    target_count: Some(2),
                    target_success_count: Some(0),
                    ..super::ObservationMetadata::default()
                },
            )
            .is_ok()
        );

        let invalid_pass = test_input(config, 1_800_000_000);
        assert!(
            key.create_record_with_metadata(
                invalid_pass,
                super::ObservationMetadata {
                    target_count: Some(2),
                    target_success_count: Some(0),
                    ..super::ObservationMetadata::default()
                },
            )
            .is_err()
        );

        let invalid = key.create_record_with_metadata(
            test_input(config, 1_800_000_000),
            super::ObservationMetadata {
                target_count: Some(1),
                target_success_count: Some(2),
                ..super::ObservationMetadata::default()
            },
        );
        assert!(invalid.is_err());
    }

    #[test]
    fn stage_transitions_are_monotonic_and_failures_stop_progression() {
        let key = test_key(&"g".repeat(48));
        let config = "socks5://node.example:1080";
        let mut first = test_input(config, 1_800_000_000);
        first.stage = ObservationStage::TransportReachability;
        first.target_profile = TargetProfile::None;
        first.target_identity = Some("https://target-a.invalid/");
        let transport = key.create_record(first).unwrap();

        let mut second = test_input(config, 1_800_000_001);
        second.stage = ObservationStage::HttpHandshake;
        second.target_profile = TargetProfile::HttpHandshakePrimary;
        second.target_identity = Some("https://target-b.invalid/");
        let handshake = key.create_record(second).unwrap();
        assert!(super::validate_stage_transitions(&[transport.clone(), handshake.clone()]).is_ok());
        assert!(super::validate_stage_transitions(&[handshake.clone(), transport.clone()]).is_ok());

        let mut failure_input = test_input(config, 1_800_000_001);
        failure_input.stage = ObservationStage::HttpHandshake;
        failure_input.outcome = ObservationOutcome::Fail;
        failure_input.successes = 0;
        failure_input.target_health = TargetHealth::Healthy;
        failure_input.failure_category = Some(FailureCategory::ProxyTimeout);
        failure_input.target_identity = Some("https://target-b.invalid/");
        let failure = key.create_record(failure_input).unwrap();

        let mut later_input = test_input(config, 1_800_000_002);
        later_input.stage = ObservationStage::LightPrecheck;
        later_input.target_identity = Some("https://target-c.invalid/");
        let later = key.create_record(later_input).unwrap();
        assert!(super::validate_stage_transitions(&[transport, failure, later]).is_err());

        let mut skipped_input = test_input(config, 1_800_000_000);
        skipped_input.stage = ObservationStage::TransportReachability;
        skipped_input.outcome = ObservationOutcome::NotTested;
        skipped_input.target_profile = TargetProfile::None;
        skipped_input.target_health = TargetHealth::NotEvaluated;
        skipped_input.attempts = 0;
        skipped_input.successes = 0;
        skipped_input.median_latency_ms = None;
        skipped_input.jitter_ms = None;
        let skipped_transport = key.create_record(skipped_input).unwrap();

        let mut deferred_handshake_input = test_input(config, 1_800_000_001);
        deferred_handshake_input.stage = ObservationStage::HttpHandshake;
        deferred_handshake_input.target_profile = TargetProfile::HttpHandshakePrimary;
        deferred_handshake_input.target_health = TargetHealth::Healthy;
        deferred_handshake_input.target_identity = Some("https://target-deferred.invalid/");
        let deferred_handshake = key.create_record(deferred_handshake_input).unwrap();
        assert!(
            super::validate_stage_transitions(&[skipped_transport, deferred_handshake]).is_ok()
        );

        let mut unknown_transport_input = test_input(config, 1_800_000_002);
        unknown_transport_input.stage = ObservationStage::TransportReachability;
        unknown_transport_input.outcome = ObservationOutcome::Unknown;
        unknown_transport_input.target_profile = TargetProfile::None;
        unknown_transport_input.target_health = TargetHealth::Unknown;
        unknown_transport_input.failure_category = Some(FailureCategory::MeasurementError);
        unknown_transport_input.successes = 0;
        unknown_transport_input.median_latency_ms = None;
        unknown_transport_input.jitter_ms = None;
        let unknown_transport = key.create_record(unknown_transport_input).unwrap();

        let mut skipped_handshake_input = test_input(config, 1_800_000_003);
        skipped_handshake_input.stage = ObservationStage::HttpHandshake;
        skipped_handshake_input.outcome = ObservationOutcome::NotTested;
        skipped_handshake_input.target_health = TargetHealth::NotEvaluated;
        skipped_handshake_input.attempts = 0;
        skipped_handshake_input.successes = 0;
        skipped_handshake_input.median_latency_ms = None;
        skipped_handshake_input.jitter_ms = None;
        let skipped_handshake = key.create_record(skipped_handshake_input).unwrap();
        assert!(
            super::validate_stage_transitions(&[
                unknown_transport.clone(),
                skipped_handshake.clone()
            ])
            .is_ok()
        );

        let mut invalid_advance_input = test_input(config, 1_800_000_004);
        invalid_advance_input.stage = ObservationStage::HttpHandshake;
        invalid_advance_input.target_profile = TargetProfile::HttpHandshakePrimary;
        invalid_advance_input.target_health = TargetHealth::Healthy;
        invalid_advance_input.target_identity = Some("https://target-invalid-advance.invalid/");
        let invalid_advance = key.create_record(invalid_advance_input).unwrap();
        assert!(super::validate_stage_transitions(&[unknown_transport, invalid_advance]).is_err());

        let mut strict_unknown_input = test_input(config, 1_800_000_006);
        strict_unknown_input.stage = ObservationStage::StrictValidation;
        strict_unknown_input.target_profile = TargetProfile::None;
        strict_unknown_input.outcome = ObservationOutcome::Unknown;
        strict_unknown_input.failure_category = Some(FailureCategory::TlsFailure);
        strict_unknown_input.successes = 0;
        strict_unknown_input.median_latency_ms = None;
        strict_unknown_input.jitter_ms = None;
        let strict_unknown = key.create_record(strict_unknown_input).unwrap();

        let mut stability_pass_input = test_input(config, 1_800_000_007);
        stability_pass_input.stage = ObservationStage::Stability1MiB;
        stability_pass_input.target_profile = TargetProfile::TransferStabilityPool;
        stability_pass_input.probe_profile = Some(ProbeProfile::Stability1MiB);
        let stability_pass = key.create_record(stability_pass_input).unwrap();

        let mut stream_pass_input = test_input(config, 1_800_000_008);
        stream_pass_input.stage = ObservationStage::SustainedStream9MiB;
        stream_pass_input.target_profile = TargetProfile::SustainedStreamTargetPool;
        stream_pass_input.probe_profile = Some(ProbeProfile::SustainedStream9MiB);
        stream_pass_input.throughput_kbps = Some(42_000.0);
        stream_pass_input.bytes_transferred = Some(9 * 1_048_576);
        stream_pass_input.duration_ms = Some(1_800.0);
        let stream_pass = key.create_record(stream_pass_input).unwrap();

        let mut reconnect_failure_input = test_input(config, 1_800_000_009);
        reconnect_failure_input.stage = ObservationStage::Reconnect;
        reconnect_failure_input.target_profile = TargetProfile::None;
        reconnect_failure_input.probe_profile = Some(ProbeProfile::Reconnect);
        reconnect_failure_input.outcome = ObservationOutcome::Fail;
        reconnect_failure_input.failure_category = Some(FailureCategory::TlsFailure);
        reconnect_failure_input.successes = 0;
        reconnect_failure_input.median_latency_ms = None;
        reconnect_failure_input.jitter_ms = None;
        let reconnect_failure = key.create_record(reconnect_failure_input).unwrap();

        let mut publication_pass_input = test_input(config, 1_800_000_010);
        publication_pass_input.stage = ObservationStage::PublicationEligibility;
        publication_pass_input.target_profile = TargetProfile::None;
        publication_pass_input.target_health = TargetHealth::NotEvaluated;
        publication_pass_input.median_latency_ms = None;
        publication_pass_input.jitter_ms = None;
        let publication_pass = key.create_record(publication_pass_input).unwrap();

        assert!(
            super::validate_stage_transitions(&[
                strict_unknown.clone(),
                stability_pass.clone(),
                stream_pass.clone(),
                reconnect_failure.clone(),
                publication_pass.clone(),
            ])
            .is_ok()
        );

        let mut incompatible_input = test_input(config, 1_800_000_004);
        incompatible_input.stage = ObservationStage::LightConsumerCompatibility;
        incompatible_input.outcome = ObservationOutcome::Fail;
        incompatible_input.target_profile = TargetProfile::None;
        incompatible_input.target_health = TargetHealth::NotEvaluated;
        incompatible_input.failure_category = Some(FailureCategory::ConsumerIncompatible);
        incompatible_input.successes = 0;
        incompatible_input.median_latency_ms = None;
        incompatible_input.jitter_ms = None;
        let incompatible = key.create_record(incompatible_input).unwrap();

        let mut reused_precheck_input = test_input(config, 1_800_000_005);
        reused_precheck_input.stage = ObservationStage::LightPrecheck;
        let reused_precheck = key
            .create_record_with_metadata(
                reused_precheck_input,
                super::ObservationMetadata {
                    evidence_kind: Some(super::EvidenceKind::ReusedPrecheck),
                    ..super::ObservationMetadata::default()
                },
            )
            .unwrap();
        assert!(
            super::validate_stage_transitions(&[incompatible.clone(), reused_precheck]).is_ok()
        );

        let direct_precheck = key.create_record(reused_precheck_input).unwrap();
        assert!(super::validate_stage_transitions(&[incompatible, direct_precheck]).is_err());

        let mut invalid_reused_input = test_input(config, 1_800_000_006);
        invalid_reused_input.stage = ObservationStage::Stability1MiB;
        let invalid_reused = key.create_record_with_metadata(
            invalid_reused_input,
            super::ObservationMetadata {
                evidence_kind: Some(super::EvidenceKind::ReusedPrecheck),
                ..super::ObservationMetadata::default()
            },
        );
        assert!(invalid_reused.is_err());

        let mut blocking_precheck_input = test_input(config, 1_800_000_005);
        blocking_precheck_input.stage = ObservationStage::LightPrecheck;
        blocking_precheck_input.target_profile = TargetProfile::LightPrecheckPrimary;
        blocking_precheck_input.outcome = ObservationOutcome::Fail;
        blocking_precheck_input.failure_category = Some(FailureCategory::HardValidationFailed);
        blocking_precheck_input.successes = 0;
        let blocking_precheck = key.create_record(blocking_precheck_input).unwrap();
        assert!(
            super::validate_stage_transitions(
                &[blocking_precheck, strict_unknown, stability_pass,]
            )
            .is_err()
        );

        let mut regressed_input = test_input(config, 1_800_000_011);
        regressed_input.stage = ObservationStage::TransportReachability;
        regressed_input.target_profile = TargetProfile::None;
        let regressed = key.create_record(regressed_input).unwrap();
        assert!(super::validate_stage_transitions(&[handshake, regressed]).is_err());
    }

    #[test]
    fn stage_local_probe_attempts_do_not_share_transition_state() {
        let key = test_key(&"p".repeat(48));
        let config = "socks5://node.example:1080";
        let now = 1_800_000_000;

        let mut stability_attempt_input = test_input(config, now);
        stability_attempt_input.attempt_index = 1;
        stability_attempt_input.stage = ObservationStage::Stability1MiB;
        stability_attempt_input.target_profile = TargetProfile::TransferStabilityPool;
        stability_attempt_input.probe_profile = Some(ProbeProfile::Stability1MiB);
        stability_attempt_input.outcome = ObservationOutcome::Unknown;
        stability_attempt_input.target_health = TargetHealth::Unknown;
        stability_attempt_input.failure_category = Some(FailureCategory::MeasurementIncomplete);
        stability_attempt_input.successes = 0;
        stability_attempt_input.median_latency_ms = None;
        stability_attempt_input.jitter_ms = None;
        stability_attempt_input.target_identity = Some("https://stability-attempt.invalid/1MiB");
        let stability_attempt = key.create_record(stability_attempt_input).unwrap();

        let mut stream_attempt_input = test_input(config, now + 1);
        stream_attempt_input.attempt_index = 1;
        stream_attempt_input.stage = ObservationStage::SustainedStream9MiB;
        stream_attempt_input.target_profile = TargetProfile::SustainedStreamTargetPool;
        stream_attempt_input.probe_profile = Some(ProbeProfile::SustainedStream9MiB);
        stream_attempt_input.target_identity = Some("https://stream-attempt.invalid/9MiB");
        stream_attempt_input.throughput_kbps = Some(42_000.0);
        stream_attempt_input.bytes_transferred = Some(9 * 1_048_576);
        stream_attempt_input.duration_ms = Some(1_800.0);
        let stream_attempt = key.create_record(stream_attempt_input).unwrap();

        assert!(super::validate_stage_transitions(&[stability_attempt, stream_attempt]).is_ok());

        let mut blocked_summary_input = test_input(config, now + 2);
        blocked_summary_input.stage = ObservationStage::Stability1MiB;
        blocked_summary_input.target_profile = TargetProfile::TransferStabilityPool;
        blocked_summary_input.probe_profile = Some(ProbeProfile::Stability1MiB);
        blocked_summary_input.outcome = ObservationOutcome::Unknown;
        blocked_summary_input.target_health = TargetHealth::Unknown;
        blocked_summary_input.failure_category = Some(FailureCategory::MeasurementIncomplete);
        blocked_summary_input.successes = 0;
        blocked_summary_input.median_latency_ms = None;
        blocked_summary_input.jitter_ms = None;
        let blocked_summary = key.create_record(blocked_summary_input).unwrap();

        let mut later_summary_input = test_input(config, now + 3);
        later_summary_input.stage = ObservationStage::SustainedStream9MiB;
        later_summary_input.target_profile = TargetProfile::SustainedStreamTargetPool;
        later_summary_input.probe_profile = Some(ProbeProfile::SustainedStream9MiB);
        later_summary_input.throughput_kbps = Some(42_000.0);
        later_summary_input.bytes_transferred = Some(9 * 1_048_576);
        later_summary_input.duration_ms = Some(1_800.0);
        let later_summary = key.create_record(later_summary_input).unwrap();

        assert!(super::validate_stage_transitions(&[blocked_summary, later_summary]).is_err());
    }

    #[test]
    fn rejects_short_hmac_keys() {
        assert!(ObservationKey::from_secret("too-short").is_err());
        assert!(ObservationKey::from_secret(&"a".repeat(32)).is_ok());
        assert!(ObservationKey::from_secret(&format!("{}\n", "a".repeat(32))).is_err());
        assert!(
            ObservationKey::from_secret(&format!("{} {}", "a".repeat(16), "b".repeat(16))).is_err()
        );
    }

    #[test]
    fn keyed_store_paths_separate_hmac_key_rotations() {
        let path = std::path::Path::new("subscriptions/observations-v2.jsonl");
        let first = test_key(&"a".repeat(48));
        let second = test_key(&"b".repeat(48));
        let first_path = super::key_scoped_store_path(path, &first).unwrap();
        let second_path = super::key_scoped_store_path(path, &second).unwrap();

        assert_ne!(first_path, second_path);
        assert!(first_path.to_string_lossy().contains(first.key_id()));
        assert!(second_path.to_string_lossy().contains(second.key_id()));
        assert_eq!(first_path.parent(), path.parent());
        assert!(super::key_scoped_store_path(std::path::Path::new("/"), &first).is_err());
    }

    #[test]
    fn keyed_candidate_fingerprints_are_stable_and_secret_specific() {
        let config = "vless://user:password@node.example:443?security=tls#first-name";
        let first = test_key(&"a".repeat(32));
        let second = test_key(&"b".repeat(32));
        assert_eq!(
            first.candidate_fingerprint(config),
            first.candidate_fingerprint(config)
        );
        assert_ne!(
            first.candidate_fingerprint(config),
            second.candidate_fingerprint(config)
        );
        assert_eq!(first.candidate_fingerprint(config).len(), 64);
    }

    #[test]
    fn observation_stage_names_cover_pipeline_boundaries() {
        for (stage, expected) in [
            (ObservationStage::SourceDiscovery, "source_discovery"),
            (ObservationStage::Parse, "parse"),
            (
                ObservationStage::ProtocolCompatibility,
                "protocol_compatibility",
            ),
            (
                ObservationStage::TransportReachability,
                "transport_reachability",
            ),
            (
                ObservationStage::LightConsumerCompatibility,
                "light_consumer_compatibility",
            ),
            (ObservationStage::StrictValidation, "strict_validation"),
            (ObservationStage::Reconnect, "reconnect"),
            (
                ObservationStage::PublicationEligibility,
                "publication_eligibility",
            ),
        ] {
            assert_eq!(
                serde_json::to_string(&stage).unwrap(),
                format!("\"{expected}\"")
            );
        }
    }

    #[test]
    fn probe_profile_names_are_stable_in_json() {
        for (profile, expected) in [
            (ProbeProfile::HttpHandshake204, "\"http_handshake_204\""),
            (ProbeProfile::HttpFallback204, "\"http_fallback_204\""),
            (ProbeProfile::Stability1MiB, "\"stability_1_mib\""),
            (
                ProbeProfile::SustainedStream9MiB,
                "\"sustained_stream_9_mib\"",
            ),
        ] {
            assert_eq!(serde_json::to_string(&profile).unwrap(), expected);
        }
    }

    #[test]
    fn source_and_target_fingerprints_are_keyed_and_stable() {
        let first = test_key(&"a".repeat(48));
        let second = test_key(&"b".repeat(48));
        let source = "https://source.example/subscription?token=source-secret";
        let target = "https://target.example/probe?token=target-secret";

        assert_eq!(
            first.source_fingerprint(source).unwrap(),
            first.source_fingerprint(source).unwrap()
        );
        assert_ne!(
            first.source_fingerprint(source).unwrap(),
            second.source_fingerprint(source).unwrap()
        );
        assert_ne!(
            first.target_fingerprint(target).unwrap(),
            second.target_fingerprint(target).unwrap()
        );
        assert_ne!(
            first.source_fingerprint("same-identity").unwrap(),
            first.target_fingerprint("same-identity").unwrap()
        );
        assert!(first.source_fingerprint(" leading").is_err());
        assert!(first.target_fingerprint(&"x".repeat(1025)).is_err());
    }

    #[test]
    fn endpoint_fingerprint_is_keyed_and_never_serializes_the_host() {
        let first = test_key(&"e".repeat(48));
        let second = test_key(&"f".repeat(48));
        let config_a = "vless://user:password@NODE.example:443?security=tls";
        let config_b = "trojan://secret@node.example:8443";
        let config_c = "vless://user@other.example:443?security=tls";
        let fingerprint = first.endpoint_fingerprint(config_a).unwrap();
        assert_eq!(fingerprint, first.endpoint_fingerprint(config_b).unwrap());
        assert_ne!(fingerprint, first.endpoint_fingerprint(config_c).unwrap());
        assert_ne!(fingerprint, second.endpoint_fingerprint(config_a).unwrap());

        let record = first
            .create_record(test_input(config_a, 1_800_000_000))
            .unwrap();
        let serialized = serde_json::to_string(&record).unwrap();
        assert_eq!(
            record.endpoint_fingerprint.as_deref(),
            Some(fingerprint.as_str())
        );
        for private_value in ["NODE.example", "node.example", "user", "password"] {
            assert!(!serialized.contains(private_value));
        }
        first.verify_record(&record).unwrap();
    }

    #[test]
    fn observation_store_attaches_only_valid_candidate_speed_prior_scores() {
        use std::collections::HashMap;

        let base_path = temp_path("speed-prior-score");
        let key = test_key(&"s".repeat(48));
        let config = "socks5://private-user:private-password@private-node.example:1080";
        let candidate = key.candidate_fingerprint(config);
        let mut store = super::ObservationStore::with_key(&base_path, key).unwrap();
        store
            .set_speed_prior_scores(HashMap::from([(candidate, (0.73, true))]))
            .unwrap();

        let record = store
            .create_record(test_input(config, 1_800_000_000))
            .unwrap();
        assert_eq!(record.speed_prior_score, Some(0.73));
        assert_eq!(record.speed_prior_available, Some(true));
        store.key().verify_record(&record).unwrap();
        let serialized = serde_json::to_string(&record).unwrap();
        for private_value in ["private-user", "private-password", "private-node.example"] {
            assert!(!serialized.contains(private_value));
        }

        let mut invalid = record.clone();
        invalid.speed_prior_score = Some(1.01);
        assert!(invalid.validate().is_err());
        cleanup_store(store.path());
    }

    #[test]
    fn provenance_is_hashed_or_versioned_without_serializing_raw_identities() {
        let config = "socks5://node.example:1080";
        let source = "https://source.example/subscription?token=source-secret";
        let target = "https://target.example/probe?token=target-secret";
        let key = test_key(&"p".repeat(48));
        let mut input = test_input(config, 1_800_000_000);
        input.source_identity = Some(source);
        input.target_identity = Some(target);
        input.pipeline_version = Some("proxyrift-obs-v2.1");
        input.validator_version = Some("sing-box-1.14.10");
        input.model_version = Some("historical-speed-prior-v1");
        input.target_version = Some("http-204-v1");
        input.probe_profile = Some(ProbeProfile::HttpHandshake204);

        let record = key.create_record(input).unwrap();
        let serialized = serde_json::to_string(&record).unwrap();
        let expected_source = key.source_fingerprint(source).unwrap();
        let expected_target = key.target_fingerprint(target).unwrap();
        assert_eq!(
            record.source_fingerprint.as_deref(),
            Some(expected_source.as_str())
        );
        assert_eq!(
            record.target_fingerprint.as_deref(),
            Some(expected_target.as_str())
        );
        for raw in [source, target, "source-secret", "target-secret"] {
            assert!(!serialized.contains(raw));
        }
        for version in [
            "proxyrift-obs-v2.1",
            "sing-box-1.14.10",
            "historical-speed-prior-v1",
            "http-204-v1",
        ] {
            assert!(serialized.contains(version));
        }
        assert!(serialized.contains("\"http_handshake_204\""));
    }

    #[test]
    fn observation_ids_remain_compatible_when_provenance_is_absent() {
        let config = "unparseable-local-config";
        let key = test_key(&"l".repeat(48));
        let record = key
            .create_record(test_input(config, 1_800_000_000))
            .unwrap();

        let mut legacy_identity = Vec::new();
        append_component(
            &mut legacy_identity,
            record.candidate_fingerprint.as_bytes(),
        );
        append_component(
            &mut legacy_identity,
            record.run_id.as_deref().unwrap_or("").as_bytes(),
        );
        append_component(&mut legacy_identity, record.stage.as_str().as_bytes());
        append_component(&mut legacy_identity, record.outcome.as_str().as_bytes());
        append_component(
            &mut legacy_identity,
            record.target_profile.as_str().as_bytes(),
        );
        append_component(
            &mut legacy_identity,
            record.target_health.as_str().as_bytes(),
        );
        append_component(
            &mut legacy_identity,
            backend_as_str(record.backend).as_bytes(),
        );
        append_component(&mut legacy_identity, record.protocol.as_str().as_bytes());
        append_component(
            &mut legacy_identity,
            failure_category_as_str(record.failure_category).as_bytes(),
        );
        append_component(&mut legacy_identity, &record.observed_at.to_be_bytes());
        append_component(&mut legacy_identity, &record.attempt_index.to_be_bytes());
        append_component(&mut legacy_identity, &record.attempts.to_be_bytes());
        append_component(&mut legacy_identity, &record.successes.to_be_bytes());
        append_optional_f64(&mut legacy_identity, record.median_latency_ms);
        append_optional_f64(&mut legacy_identity, record.jitter_ms);
        append_optional_f64(&mut legacy_identity, record.throughput_kbps);
        append_optional_u64(&mut legacy_identity, record.bytes_transferred);
        append_optional_f64(&mut legacy_identity, record.duration_ms);

        assert_eq!(
            record.observation_id,
            key.sign_hex(b"observation-id", &legacy_identity)
        );
    }

    #[test]
    fn observation_ids_include_provenance_fingerprints_and_versions() {
        let config = "socks5://node.example:1080";
        let key = test_key(&"d".repeat(48));
        let baseline = key
            .create_record(test_input(config, 1_800_000_000))
            .unwrap();

        let mut source_input = test_input(config, 1_800_000_000);
        source_input.source_identity = Some("source-a");
        let source = key.create_record(source_input).unwrap();
        assert_ne!(baseline.observation_id, source.observation_id);

        let mut target_input = test_input(config, 1_800_000_000);
        target_input.target_identity = Some("target-a");
        let target = key.create_record(target_input).unwrap();
        assert_ne!(baseline.observation_id, target.observation_id);

        let mut version_input = test_input(config, 1_800_000_000);
        version_input.pipeline_version = Some("pipeline-2");
        let version = key.create_record(version_input).unwrap();
        assert_ne!(baseline.observation_id, version.observation_id);

        let mut probe_input = test_input(config, 1_800_000_000);
        probe_input.probe_profile = Some(ProbeProfile::Reconnect);
        let probe = key.create_record(probe_input).unwrap();
        assert_ne!(baseline.observation_id, probe.observation_id);
    }

    #[test]
    fn provenance_versions_reject_whitespace_and_oversized_values() {
        let key = test_key(&"z".repeat(48));
        let mut input = test_input("socks5://node.example:1080", 1_800_000_000);
        input.validator_version = Some("version with spaces");
        assert!(key.create_record(input).is_err());

        let long_version = "v".repeat(65);
        input.validator_version = Some(&long_version);
        assert!(key.create_record(input).is_err());
    }

    #[test]
    fn vmess_presentation_names_do_not_change_candidate_fingerprint() {
        let first = serde_json::json!({
            "v": "2",
            "ps": "first label",
            "add": "node.example",
            "port": "443",
            "id": "00000000-0000-0000-0000-000000000001"
        });
        let second = serde_json::json!({
            "v": "2",
            "ps": "different label",
            "add": "node.example",
            "port": "443",
            "id": "00000000-0000-0000-0000-000000000001"
        });
        let first = format!("vmess://{}", STANDARD.encode(first.to_string()));
        let second = format!("vmess://{}", STANDARD.encode(second.to_string()));
        let key = test_key(&"k".repeat(48));
        assert_eq!(
            key.candidate_fingerprint(&first),
            key.candidate_fingerprint(&second)
        );
    }

    #[test]
    fn serialized_records_never_include_source_uri_or_credentials() {
        let config = "vless://username:secret-password@private-node.example:443?security=tls&token=secret-token#private-label";
        let key = test_key(&"s".repeat(48));
        let record = key
            .create_record(test_input(config, 1_800_000_000))
            .unwrap();
        let serialized = serde_json::to_string(&record).unwrap();
        for secret in [
            "username",
            "secret-password",
            "private-node.example",
            "secret-token",
            "private-label",
            "vless://",
        ] {
            assert!(!serialized.contains(secret));
        }
        assert!(serialized.contains("\"candidate_fingerprint\""));
        assert!(serialized.contains("\"light_precheck\""));
    }

    #[test]
    fn outcome_states_keep_target_outages_separate_from_candidate_failures() {
        let key = test_key(&"f".repeat(48));
        let config = "socks5://node.example:1080";
        let mut input = test_input(config, 1_800_000_000);
        input.outcome = ObservationOutcome::Fail;
        input.successes = 0;
        input.failure_category = Some(FailureCategory::ProxyTimeout);

        input.target_health = TargetHealth::Unknown;
        assert!(key.create_record(input).is_err());
        input.target_health = TargetHealth::Unavailable;
        assert!(key.create_record(input).is_err());
        input.target_health = TargetHealth::NotEvaluated;
        assert!(key.create_record(input).is_err());
        input.target_health = TargetHealth::Healthy;
        assert!(key.create_record(input).is_ok());

        for category in [
            FailureCategory::MalformedConfig,
            FailureCategory::UnsupportedProtocol,
            FailureCategory::ConsumerIncompatible,
        ] {
            input.failure_category = Some(category);
            input.target_health = TargetHealth::NotEvaluated;
            assert!(key.create_record(input).is_ok());
            input.target_health = TargetHealth::Healthy;
            assert!(key.create_record(input).is_err());
        }

        input.target_health = TargetHealth::Healthy;
        input.successes = 1;
        input.failure_category = Some(FailureCategory::ProxyTimeout);
        assert!(key.create_record(input).is_err());
        input.successes = 0;

        input.target_health = TargetHealth::NotEvaluated;
        for category in [
            FailureCategory::TargetRateLimited,
            FailureCategory::TargetUnavailable,
            FailureCategory::CoreUnavailable,
            FailureCategory::Unknown,
        ] {
            input.failure_category = Some(category);
            assert!(key.create_record(input).is_err());
        }

        input.outcome = ObservationOutcome::TargetUnavailable;
        input.target_health = TargetHealth::Unavailable;
        input.failure_category = Some(FailureCategory::TargetRateLimited);
        input.attempts = 0;
        let outage_metadata = ObservationMetadata {
            target_count: Some(1),
            target_success_count: Some(0),
            ..ObservationMetadata::default()
        };
        assert!(key.create_record(input).is_err());
        assert!(
            key.create_record_with_metadata(input, outage_metadata.clone())
                .is_ok()
        );

        input.outcome = ObservationOutcome::NotTested;
        input.target_health = TargetHealth::NotEvaluated;
        input.failure_category = None;
        input.attempts = 0;
        input.successes = 0;
        input.median_latency_ms = None;
        input.jitter_ms = None;
        input.throughput_kbps = None;
        input.bytes_transferred = None;
        input.duration_ms = None;
        assert!(key.create_record(input).is_ok());
    }

    #[test]
    fn derived_publication_eligibility_pass_does_not_require_probe_successes() {
        let key = test_key(&"d".repeat(48));
        let mut input = test_input("socks5://node.example:1080", 1_800_000_000);
        input.stage = ObservationStage::PublicationEligibility;
        input.probe_profile = None;
        input.target_profile = TargetProfile::None;
        input.target_health = TargetHealth::NotEvaluated;
        input.attempts = 0;
        input.successes = 0;
        input.median_latency_ms = None;
        input.jitter_ms = None;
        input.throughput_kbps = None;
        input.bytes_transferred = None;
        input.duration_ms = None;

        let metadata = ObservationMetadata {
            evidence_kind: Some(super::EvidenceKind::DerivedSelection),
            ..ObservationMetadata::default()
        };
        let record = key
            .create_record_with_metadata(input, metadata)
            .expect("derived publication eligibility should not require a direct probe");

        assert_eq!(record.outcome, ObservationOutcome::Pass);
        assert_eq!(record.stage, ObservationStage::PublicationEligibility);
        assert_eq!(record.attempts, 0);
        assert_eq!(record.successes, 0);
        assert_eq!(
            record.evidence_kind,
            Some(super::EvidenceKind::DerivedSelection)
        );
        assert!(
            key.create_record(input).is_err(),
            "a direct-probe pass must still require successful probe evidence"
        );
    }

    #[test]
    fn not_tested_records_cannot_contain_measurements() {
        let key = test_key(&"n".repeat(48));
        let mut input = test_input("socks5://node.example:1080", 1_800_000_000);
        input.outcome = ObservationOutcome::NotTested;
        input.target_health = TargetHealth::NotEvaluated;
        input.attempts = 0;
        input.successes = 0;
        input.median_latency_ms = None;
        input.jitter_ms = None;
        input.throughput_kbps = None;
        input.bytes_transferred = None;
        input.duration_ms = None;
        assert!(key.create_record(input).is_ok());

        input.median_latency_ms = Some(25.0);
        assert!(key.create_record(input).is_err());
    }

    #[test]
    fn target_unavailable_records_cannot_contain_successes() {
        let key = test_key(&"u".repeat(48));
        let mut input = test_input("socks5://node.example:1080", 1_800_000_000);
        input.outcome = ObservationOutcome::TargetUnavailable;
        input.target_health = TargetHealth::Unavailable;
        input.failure_category = Some(FailureCategory::TargetUnavailable);
        input.attempts = 1;
        input.successes = 1;
        let outage_metadata = ObservationMetadata {
            target_count: Some(1),
            target_success_count: Some(0),
            ..ObservationMetadata::default()
        };
        assert!(
            key.create_record_with_metadata(input, outage_metadata.clone())
                .is_err()
        );

        input.successes = 0;
        assert!(
            key.create_record_with_metadata(input, outage_metadata)
                .is_ok()
        );
    }

    #[test]
    fn observation_ids_include_outcome_and_measurement_values() {
        let key = test_key(&"i".repeat(48));
        let config = "socks5://node.example:1080";
        let pass = key
            .create_record(test_input(config, 1_800_000_000))
            .unwrap();

        let mut failed_input = test_input(config, 1_800_000_000);
        failed_input.outcome = ObservationOutcome::Fail;
        failed_input.target_health = TargetHealth::Healthy;
        failed_input.failure_category = Some(FailureCategory::ProxyTimeout);
        failed_input.successes = 0;
        let failed = key.create_record(failed_input).unwrap();
        assert_ne!(pass.observation_id, failed.observation_id);

        let mut slower_input = test_input(config, 1_800_000_000);
        slower_input.median_latency_ms = Some(80.0);
        let slower = key.create_record(slower_input).unwrap();
        assert_ne!(pass.observation_id, slower.observation_id);
    }

    #[test]
    fn record_verification_rejects_tampering_and_wrong_keys() {
        let key = test_key(&"h".repeat(48));
        let other_key = test_key(&"j".repeat(48));
        let record = key
            .create_record(test_input("socks5://node.example:1080", 1_800_000_000))
            .unwrap();

        key.verify_record(&record).unwrap();
        assert!(other_key.verify_record(&record).is_err());

        let mut tampered_field = record.clone();
        tampered_field.target_profile = TargetProfile::None;
        assert!(key.verify_record(&tampered_field).is_err());

        let mut tampered_id = record;
        let replacement = if tampered_id.observation_id.starts_with('0') {
            '1'
        } else {
            '0'
        };
        let replacement = replacement.to_string();
        tampered_id.observation_id.replace_range(0..1, &replacement);
        assert!(key.verify_record(&tampered_id).is_err());
    }

    #[test]
    fn append_rejects_tampered_existing_records_without_mutating_store() {
        let path = temp_path("tampered-existing");
        let key = test_key(&"t".repeat(48));
        let mut tampered = key
            .create_record(test_input("socks5://node.example:1080", 1_800_000_000))
            .unwrap();
        tampered.target_profile = TargetProfile::None;
        let original_body = format!("{}\n", serde_json::to_string(&tampered).unwrap());
        fs::write(&path, &original_body).unwrap();

        assert!(append_jsonl(&path, &key, [], 1_800_000_000).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original_body);
        cleanup_store(&path);
    }

    #[test]
    fn append_rejects_mixed_hmac_key_ids_without_mutating_store() {
        let path = temp_path("key-rotation");
        let old_key = test_key(&"a".repeat(48));
        let new_key = test_key(&"b".repeat(48));
        let now = 1_800_000_000;
        let old_record = old_key
            .create_record(test_input("socks5://old.example:1080", now - 1))
            .unwrap();
        append_jsonl(&path, &old_key, [old_record], now).unwrap();
        let original_body = fs::read_to_string(&path).unwrap();
        let new_record = new_key
            .create_record(test_input("socks5://new.example:1080", now - 1))
            .unwrap();

        assert!(append_jsonl(&path, &new_key, [new_record], now).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original_body);
        cleanup_store(&path);
    }

    #[test]
    fn append_rejects_reused_ids_with_modified_payloads() {
        let path = temp_path("collision");
        let key = test_key(&"x".repeat(48));
        let now = 1_800_000_000;
        let original = key
            .create_record(test_input("socks5://node.example:1080", now - 1))
            .unwrap();
        assert_eq!(
            append_jsonl(&path, &key, [original.clone()], now).unwrap(),
            1
        );
        let original_body = fs::read_to_string(&path).unwrap();

        let mut modified = original;
        modified.median_latency_ms = Some(75.0);
        assert!(append_jsonl(&path, &key, [modified], now).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original_body);
        cleanup_store(&path);
    }

    #[test]
    fn append_rejects_conflicting_duplicate_ids_already_in_store() {
        let path = temp_path("existing-collision");
        let key = test_key(&"e".repeat(48));
        let now = 1_800_000_000;
        let original = key
            .create_record(test_input("socks5://node.example:1080", now - 1))
            .unwrap();
        let mut modified = original.clone();
        modified.median_latency_ms = Some(75.0);
        let existing = format!(
            "{}\n{}\n",
            serde_json::to_string(&original).unwrap(),
            serde_json::to_string(&modified).unwrap()
        );
        fs::write(&path, existing.clone()).unwrap();
        let new_record = key
            .create_record(test_input("socks5://other.example:1080", now - 1))
            .unwrap();

        assert!(append_jsonl(&path, &key, [new_record], now).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), existing);
        cleanup_store(&path);
    }

    #[test]
    fn append_rejects_conflicting_reuse_of_expired_observation_ids() {
        let path = temp_path("expired-collision");
        let key = test_key(&"x".repeat(48));
        let now = 1_800_000_000;
        let original = key
            .create_record(test_input(
                "socks5://expired.example:1080",
                now - RETENTION_SECONDS - 1,
            ))
            .unwrap();
        let mut modified = original.clone();
        modified.median_latency_ms = Some(75.0);
        let existing = format!("{}\n", serde_json::to_string(&original).unwrap());
        fs::write(&path, existing.clone()).unwrap();

        assert!(append_jsonl(&path, &key, [modified], now).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), existing);
        cleanup_store(&path);
    }

    #[test]
    fn append_rejects_future_timestamps_without_mutating_store() {
        let path = temp_path("future");
        let key = test_key(&"f".repeat(48));
        let now = 1_800_000_000;
        let current = key
            .create_record(test_input("socks5://current.example:1080", now - 1))
            .unwrap();
        assert_eq!(append_jsonl(&path, &key, [current], now).unwrap(), 1);
        let original_body = fs::read_to_string(&path).unwrap();

        let future = key
            .create_record(test_input("socks5://future.example:1080", now + 1))
            .unwrap();
        assert!(append_jsonl(&path, &key, [future], now).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), original_body);
        cleanup_store(&path);
    }

    #[test]
    fn append_rejects_oversized_existing_store_without_mutating_it() {
        let path = temp_path("oversized");
        let key = test_key(&"o".repeat(48));
        let file = fs::File::create(&path).unwrap();
        file.set_len(super::MAX_STORE_BYTES + 1).unwrap();
        assert!(append_jsonl(&path, &key, [], 1_800_000_000).is_err());
        assert_eq!(
            fs::metadata(&path).unwrap().len(),
            super::MAX_STORE_BYTES + 1
        );
        cleanup_store(&path);
    }

    #[test]
    fn append_deduplicates_and_applies_retention() {
        let path = temp_path("retention");
        let key = test_key(&"r".repeat(48));
        let now = 1_800_000_000;
        let current = key
            .create_record(test_input("socks5://one.example:1080", now - 60))
            .unwrap();
        let old = key
            .create_record(test_input(
                "socks5://old.example:1080",
                now - RETENTION_SECONDS - 1,
            ))
            .unwrap();
        assert_eq!(
            append_jsonl(&path, &key, [old, current.clone(), current.clone()], now).unwrap(),
            1
        );
        let body = fs::read_to_string(&path).unwrap();
        assert_eq!(body.lines().count(), 1);
        let stored: super::ObservationRecord = serde_json::from_str(body.trim()).unwrap();
        assert_eq!(stored.candidate_fingerprint, current.candidate_fingerprint);
        cleanup_store(&path);
    }

    const _: () = {
        assert!(MAX_RECORDS >= 1_000_000);
        assert!(MAX_STORE_BYTES >= 2 * 1024 * 1024 * 1024);
    };

    #[test]
    fn retention_keeps_newest_observations_and_reports_evictions() {
        let key = test_key(&"n".repeat(48));
        let now = 1_800_000_000;
        let oldest = key
            .create_record(test_input("socks5://old.example:1080", now - 3))
            .unwrap();
        let middle = key
            .create_record(test_input("socks5://middle.example:1080", now - 2))
            .unwrap();
        let latest = key
            .create_record(test_input("socks5://latest.example:1080", now - 1))
            .unwrap();
        let (retained, evicted) =
            super::retain_latest_records(vec![latest.clone(), oldest, middle.clone()], 2);

        assert_eq!(evicted, 1);
        assert_eq!(
            retained
                .iter()
                .map(|record| record.observation_id.as_str())
                .collect::<Vec<_>>(),
            vec![
                middle.observation_id.as_str(),
                latest.observation_id.as_str()
            ]
        );
    }

    #[test]
    fn append_preserves_run_history_within_configured_capacity() {
        let base_path = temp_path("cap");
        let key = test_key(&"m".repeat(48));
        let store = super::ObservationStore::with_key(&base_path, key).unwrap();
        let now = 1_800_000_000;
        let records = (0..18)
            .map(|index| {
                let config = format!("socks5://node-{index}.example:1080");
                let run_id = format!("run-{}", index / 3);
                let mut input = test_input(&config, now - 1);
                input.run_id = Some(&run_id);
                input.attempt_index = index as u32;
                store.create_record(input).unwrap()
            })
            .collect::<Vec<_>>();
        let accepted = store.append(records, now).unwrap();
        assert_eq!(accepted, 18);
        assert_eq!(
            fs::read_to_string(store.path()).unwrap().lines().count(),
            18
        );

        let retained = store.read(now).unwrap();
        assert_eq!(retained.len(), 18);
        assert_eq!(
            retained
                .iter()
                .filter_map(|record| record.run_id.as_deref())
                .collect::<std::collections::HashSet<_>>()
                .len(),
            6
        );
        cleanup_store(store.path());
    }

    #[test]
    fn invalid_existing_store_is_not_silently_overwritten() {
        let path = temp_path("corrupt");
        fs::write(&path, "{invalid json}\n").unwrap();
        let key = test_key(&"c".repeat(48));
        let record = key
            .create_record(test_input("socks5://node.example:1080", 1_800_000_000))
            .unwrap();
        assert!(append_jsonl(&path, &key, [record], 1_800_000_000).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{invalid json}\n");
        cleanup_store(&path);
    }

    #[test]
    fn record_schema_uses_explicit_version_and_outcome_spelling() {
        let key = test_key(&"v".repeat(48));
        let record = key
            .create_record(test_input("trojan://pass@node.example:443", 1_800_000_000))
            .unwrap();
        let value: Value = serde_json::to_value(record).unwrap();
        assert_eq!(value["schema_version"], SCHEMA_VERSION);
        let mut legacy_value = value.clone();
        let legacy_object = legacy_value.as_object_mut().unwrap();
        for field in [
            "source_fingerprint",
            "target_fingerprint",
            "endpoint_fingerprint",
            "speed_prior_score",
            "pipeline_version",
            "validator_version",
            "model_version",
            "target_version",
            "probe_profile",
        ] {
            legacy_object.remove(field);
        }
        let legacy_record: super::ObservationRecord = serde_json::from_value(legacy_value).unwrap();
        assert!(legacy_record.validate().is_ok());
        assert!(legacy_record.source_fingerprint.is_none());
        assert!(legacy_record.target_fingerprint.is_none());
        assert_eq!(value["outcome"], "pass");
        assert_eq!(value["stage"], "light_precheck");
        assert_eq!(value["protocol"], "trojan");

        let mut stability_input = test_input("socks5://node.example:1080", 1_800_000_000);
        stability_input.stage = ObservationStage::Stability1MiB;
        let stability = key.create_record(stability_input).unwrap();
        assert_eq!(
            serde_json::to_value(stability).unwrap()["stage"],
            "stability_1_mib"
        );

        let mut stream_input = test_input("socks5://node.example:1080", 1_800_000_000);
        stream_input.stage = ObservationStage::SustainedStream9MiB;
        let stream = key.create_record(stream_input).unwrap();
        assert_eq!(
            serde_json::to_value(stream).unwrap()["stage"],
            "sustained_stream_9_mib"
        );
    }
}

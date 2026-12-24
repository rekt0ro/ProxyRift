use base64::engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use blake2::{digest::consts::U32, Blake2b, Digest};
use proxyrift::backend::backend_for_config;
use proxyrift::light_training::{
    adapt_observation_v2_speed_row, persist as persist_light_training, write_readiness_report,
    DatasetStats, TrainingRow,
};
use proxyrift::observation_v2::{
    Backend as ObservationBackend, EvidenceKind, FailureCategory, ObservationInput,
    ObservationMetadata, ObservationOutcome, ObservationRecord, ObservationStage, ObservationStore,
    ProbeProfile, ProbeVantage, TargetHealth, TargetProfile, VALIDATOR_VERSION,
};
use proxyrift::singbox::{
    validate_candidates_with_target_once_detailed as validate_singbox_target_once_detailed,
    validate_candidates_with_target_pool_once_with_minimum_body_detailed as validate_singbox_target_pool_once_with_minimum_body_detailed,
    validate_candidates_with_target_pool_once_with_sustained_stream_detailed as validate_singbox_target_pool_once_with_sustained_stream_detailed,
    validate_candidates_with_targets_strict_detailed as validate_singbox_targets_strict_detailed,
};
use proxyrift::speed_ranking::SpeedRankingScores;
use proxyrift::validator::{
    endpoint, inspect_target_health, is_light_consumer_compatible, read_lines,
    target_is_rate_limited, target_rate_limit_events, target_unavailability_failure_category,
    validate_candidates_with_ordered_target_pool_once_with_minimum_body_detailed as validate_xray_target_pool_once_with_minimum_body_detailed,
    validate_candidates_with_target_once_detailed as validate_xray_target_once_detailed,
    validate_candidates_with_target_pool_once_with_sustained_stream_detailed as validate_xray_target_pool_once_with_sustained_stream_detailed,
    validate_candidates_with_targets_strict_detailed as validate_xray_targets_strict_detailed,
    write_lines, CandidateValidationEvidence, ProbeAttemptEvidence, ProxyMetrics,
    TargetHealthEvidence, GOOGLE_GENERATE_204_TARGET, LIGHT_TRANSFER_MINIMUM_TARGETS,
    LIGHT_TRANSFER_STABILITY_BYTES, LIGHT_TRANSFER_STABILITY_TARGETS, PRIMARY_TARGET,
};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::env;
use std::path::Path;
use std::process::Command;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use url::Url;

const DISCOVERY_BATCH_MIN: usize = 24;
const DISCOVERY_BATCH_MAX: usize = 300;
const DISCOVERY_BATCH_HARD_MAX: usize = 600;
const DISCOVERY_STALL_BATCH_SIZE: usize = DISCOVERY_BATCH_HARD_MAX;
const DISCOVERY_STAGNATION_WAVES: usize = 4;
const DISCOVERY_SAFETY_FACTOR: f64 = 1.15;
const TRANSFER_RESERVE_DEFAULT_PASS_RATE: f64 = 0.80;
const FINAL_RECHECK_LIMIT: usize = 350;
const DEFAULT_SELECTION_LIMIT: usize = 200;
const DEFAULT_MAX_PER_ENDPOINT: usize = 1;
const DEFAULT_MAX_PER_FAMILY: usize = 3;
const STRICT_VALIDATION_RESERVE_PERCENT: usize = 20;
const STRICT_VALIDATION_RESERVE_MAX: usize = 64;
const STRICT_ADAPTIVE_MIN_TRANSFER_SAMPLES: usize = 32;
const STRICT_ADAPTIVE_MIN_STREAM_SAMPLES: usize = 16;
const STRICT_ADAPTIVE_TARGET_GROWTH_MAX: usize = 64;
const RECHECK_FAMILY_DIVERSITY: usize = 3;
const RECHECK_MAX_PER_ENDPOINT: usize = 2;
const RECHECK_EXPLORATION_PERCENT: usize = 15;
const MAX_RECHECK_EXPLORATION: usize = 64;
const MAX_FINAL_RECHECK_ATTEMPTS: usize = 2;
const FINAL_TRANSFER_BATCH_SIZE: usize = 32;
const FINAL_TRANSFER_WORKERS: usize = 32;
const FINAL_TRANSFER_INITIAL_WORKERS: usize = 8;
const FINAL_TRANSFER_MIN_WORKERS: usize = 2;
const FINAL_TRANSFER_QUEUE_MULTIPLIER: usize = 3;
const FINAL_TRANSFER_CLEAN_BATCHES_TO_RAMP: usize = 2;
const FINAL_TRANSFER_TEST_LIMIT: usize = 450;
const STABILITY_TRANSFER_TEST_LIMIT: usize = 450;
const STABILITY_TRANSFER_BATCH_SIZE: usize = 32;
const STABILITY_TRANSFER_WORKERS: usize = 24;
const STABILITY_TEST_MAX_PER_ENDPOINT: usize = 2;
const STABILITY_TEST_MAX_PER_FAMILY: usize = 6;
const STABILITY_TRANSFER_MAX_LATENCY_MS: f64 = 15000.0;
const STABILITY_TARGET_SAFETY_FACTOR: f64 = 1.30;
const STABILITY_TARGET_MIN_RESERVE: usize = 24;
const STABILITY_TRANSFER_DEFAULT_PASS_RATE: f64 = 0.68;
const STABILITY_COMPLETION_GRACE_REMAINING: usize = 24;
const STABILITY_COMPLETION_BATCH_SIZE: usize = 8;
const STREAM_CONTINUITY_RESERVE_PERCENT: usize = 5;
const STREAM_CONTINUITY_RESERVE_MAX: usize = 16;
const STREAM_CONTINUITY_WORKERS: usize = 24;
const STREAM_CONTINUITY_SEGMENTS: usize = 9;
const STREAM_CONTINUITY_SEGMENT_BYTES: usize = 1_048_576;
const STREAM_CONTINUITY_MAX_IDLE_SECS: u64 = 4;
const FINAL_TRANSFER_TIMEOUT_SECS: f64 = 15.0;
const FINAL_TRANSFER_LATENCY_LIMIT_MS: f64 = 15000.0;
const HISTORY_MAX_ENTRIES: usize = 10000;
const HISTORY_RETENTION_SECS: u64 = 45 * 24 * 60 * 60;
const LIGHT_TRAINING_PATH: &str = "subscriptions/light-training.jsonl";
const LIGHT_TRAINING_STATS_PATH: &str = "subscriptions/light-training-stats.json";
const LIGHT_SUBSCRIPTION_PATH: &str = "subscriptions/light.txt";
const LIGHT_CANDIDATE_LEDGER_PATH: &str = "subscriptions/light-candidate-ledger.json";
const LIGHT_PRECHECK_FALLBACK_TARGET: &str = proxyrift::validator::GOOGLE_GENERATE_204_TARGET;
const REVALIDATION_WINDOW_SECS: u64 = 24 * 60 * 60;
const REVALIDATED_CANDIDATE_PERCENT: usize = 20;
const MAX_CANDIDATE_LEDGER_ENTRIES: usize = 10_000;
const HISTORICAL_LIGHT_COHORTS: usize = 7;
const FRESH_FAMILY_TARGET_PERCENT: usize = 70;
const MAX_OBSERVATION_CANDIDATES: usize = 1_000;
const STRICT_OBSERVATION_BUDGET: usize = 32;
const STABILITY_FOLLOWUP_BUDGET: usize = 24;
const STABILITY_FOLLOWUP_MIN_INITIAL_AGE_SECS: u64 = 20 * 60;
const STABILITY_FOLLOWUP_MIN_AGE_SECS: u64 = 25 * 60;
const STABILITY_FOLLOWUP_MAX_AGE_SECS: u64 = 24 * 60 * 60;
const STABILITY_FOLLOWUP_VALIDATION_GUARD_SECS: u64 = 5 * 60;
const STRICT_OBSERVATION_WORKERS_MAX: usize = 4;
const STRICT_OBSERVATION_TIMEOUT_SECS: f64 = 5.0;
const LIGHT_STRICT_VALIDATION_TARGETS: &[&str] = &[PRIMARY_TARGET, GOOGLE_GENERATE_204_TARGET];

fn final_publication_limit(selection_target: usize) -> usize {
    selection_target
}

fn transfer_validation_target(selection_limit: usize) -> usize {
    if selection_limit == 0 {
        return 0;
    }

    let reserve = selection_limit
        .saturating_mul(STREAM_CONTINUITY_RESERVE_PERCENT)
        .div_ceil(100)
        .clamp(1, STREAM_CONTINUITY_RESERVE_MAX);
    selection_limit.saturating_add(reserve)
}

fn strict_validation_target(selection_limit: usize) -> usize {
    if selection_limit == 0 {
        return 0;
    }

    let reserve = selection_limit
        .saturating_mul(STRICT_VALIDATION_RESERVE_PERCENT)
        .div_ceil(100)
        .clamp(1, STRICT_VALIDATION_RESERVE_MAX);

    selection_limit.saturating_add(reserve)
}

fn strict_validation_batch_limit(
    desired_target: usize,
    strict_verified: usize,
    adaptive_attempt_limit: usize,
) -> usize {
    desired_target
        .saturating_sub(strict_verified)
        .min(adaptive_attempt_limit)
}

fn adaptive_recheck_limit(
    remaining: usize,
    configured_limit: usize,
    checked_candidates: usize,
    strict_verified: usize,
) -> usize {
    if remaining == 0 || configured_limit == 0 {
        return 0;
    }

    let observed_rate = if checked_candidates < 20 {
        0.20
    } else {
        ((strict_verified as f64 + 2.0) / (checked_candidates as f64 + 4.0)).clamp(0.05, 1.0)
    };

    let estimated = ((remaining as f64 / observed_rate) * 1.25).ceil() as usize;
    let exploration_floor = if checked_candidates == 0 {
        remaining.saturating_mul(4).saturating_add(50)
    } else {
        remaining.saturating_mul(2).saturating_add(20)
    };

    estimated.max(exploration_floor).min(configured_limit)
}

#[derive(Clone, Copy, Debug, Default)]
struct AdaptiveStrictValidationInputs {
    selection_limit: usize,
    strict_verified: usize,
    strict_selectable: usize,
    transfer_tested: usize,
    transfer_passed: usize,
    stream_tested: usize,
    stream_passed: usize,
    reachable_candidates: usize,
}

fn adaptive_strict_validation_target(inputs: AdaptiveStrictValidationInputs) -> usize {
    let AdaptiveStrictValidationInputs {
        selection_limit,
        strict_verified,
        strict_selectable,
        transfer_tested,
        transfer_passed,
        stream_tested,
        stream_passed,
        reachable_candidates,
    } = inputs;

    if selection_limit == 0 {
        return 0;
    }

    let selection_rate = if strict_verified < 32 {
        1.0
    } else {
        (strict_selectable as f64 / strict_verified as f64).clamp(0.25, 1.0)
    };
    let minimum_target =
        ((strict_validation_target(selection_limit) as f64 / selection_rate).ceil() as usize)
            .max(strict_validation_target(selection_limit));
    let reachable_target = strict_verified
        .saturating_add(reachable_candidates)
        .max(strict_verified);

    if transfer_tested < STRICT_ADAPTIVE_MIN_TRANSFER_SAMPLES
        || stream_tested < STRICT_ADAPTIVE_MIN_STREAM_SAMPLES
    {
        return minimum_target.max(strict_verified).min(reachable_target);
    }

    let transfer_rate =
        ((transfer_passed as f64 + 2.0) / (transfer_tested as f64 + 4.0)).clamp(0.35, 0.95);
    let stream_rate =
        ((stream_passed as f64 + 2.0) / (stream_tested as f64 + 4.0)).clamp(0.50, 0.98);

    let downstream_rate = (transfer_rate * stream_rate).clamp(0.25, 0.95);
    let projected_selectable =
        ((selection_limit as f64 / downstream_rate) * DISCOVERY_SAFETY_FACTOR).ceil() as usize;
    let projected_target =
        ((projected_selectable as f64 / selection_rate).ceil() as usize).max(minimum_target);
    let growth_ceiling = strict_verified.saturating_add(STRICT_ADAPTIVE_TARGET_GROWTH_MAX);

    projected_target.min(growth_ceiling).min(reachable_target)
}

fn recheck_exploration_limit(total_limit: usize) -> usize {
    if total_limit == 0 {
        return 0;
    }

    total_limit
        .saturating_mul(RECHECK_EXPLORATION_PERCENT)
        .div_ceil(100)
        .clamp(1, MAX_RECHECK_EXPLORATION)
        .min(total_limit)
}

fn recheck_exploration_seed(wave: usize) -> u64 {
    let base = env::var("GITHUB_RUN_ID")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_secs())
                .unwrap_or_default()
        });

    base ^ (wave as u64).wrapping_mul(0x9e3779b97f4a7c15)
}

fn exploration_sort_key(config: &str, seed: u64) -> u64 {
    let mut hash = 0xcbf29ce484222325u64 ^ seed;

    for byte in config.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }

    hash
}

fn select_recheck_candidates(
    model_ranked: &[String],
    untested: &[String],
    limit: usize,
    max_family: usize,
    exploration_limit: usize,
    seed: u64,
) -> (Vec<String>, usize) {
    if limit == 0 || model_ranked.is_empty() {
        return (Vec::new(), 0);
    }

    let mut selected = Vec::with_capacity(limit.min(model_ranked.len()));
    let mut selected_set = HashSet::new();
    let mut endpoint_counts = HashMap::<(String, u16), usize>::new();
    let mut family_counts = HashMap::<String, usize>::new();

    let try_add = |config: &String,
                   selected: &mut Vec<String>,
                   selected_set: &mut HashSet<String>,
                   endpoint_counts: &mut HashMap<(String, u16), usize>,
                   family_counts: &mut HashMap<String, usize>|
     -> bool {
        if selected.len() >= limit || !selected_set.insert(config.clone()) {
            return false;
        }

        let family = family_key(config);
        if family_counts.get(&family).copied().unwrap_or(0) >= max_family {
            selected_set.remove(config);
            return false;
        }

        if let Some(ep) = endpoint(config) {
            if endpoint_counts.get(&ep).copied().unwrap_or(0) >= RECHECK_MAX_PER_ENDPOINT {
                selected_set.remove(config);
                return false;
            }
            *endpoint_counts.entry(ep).or_default() += 1;
        }

        *family_counts.entry(family).or_default() += 1;
        selected.push(config.clone());
        true
    };

    let mut exploration_ranked = untested.to_vec();
    exploration_ranked.sort_unstable_by_key(|config| exploration_sort_key(config, seed));

    let mut exploration_selected = 0usize;
    for config in exploration_ranked {
        if selected.len() >= limit || exploration_selected >= exploration_limit {
            break;
        }

        if try_add(
            &config,
            &mut selected,
            &mut selected_set,
            &mut endpoint_counts,
            &mut family_counts,
        ) {
            exploration_selected += 1;
        }
    }

    for config in model_ranked {
        if selected.len() >= limit {
            break;
        }

        let _ = try_add(
            config,
            &mut selected,
            &mut selected_set,
            &mut endpoint_counts,
            &mut family_counts,
        );
    }

    (selected, exploration_selected)
}

fn select_observation_sample(candidates: &[String], limit: usize, seed: u64) -> Vec<String> {
    let mut ranked = candidates.to_vec();
    ranked.sort_unstable_by_key(|config| exploration_sort_key(config, seed));
    select_recheck_candidates(&ranked, &ranked, limit, 2, limit, seed).0
}

fn stability_followup_candidates_by_age(
    candidates: &[String],
    source_identities: &HashMap<String, String>,
    store: &ObservationStore,
    records: &[ObservationRecord],
    now: u64,
    current_run_id: &str,
    age_window: std::ops::RangeInclusive<u64>,
) -> Vec<(String, u64)> {
    let mut seen = HashSet::new();
    let mut eligible = Vec::new();

    for config in candidates {
        if !seen.insert(config.clone()) {
            continue;
        }
        let Some(source_identity) = source_identities.get(config) else {
            continue;
        };
        let Ok(source_fingerprint) = store.key().source_fingerprint(source_identity) else {
            continue;
        };
        let candidate_fingerprint = store.key().candidate_fingerprint(config);

        let base = records
            .iter()
            .filter(|record| {
                record.stage == ObservationStage::SustainedStream9MiB
                    && record.evidence_kind == Some(EvidenceKind::DirectProbe)
                    && record.attempt_index == 0
                    && record.candidate_fingerprint == candidate_fingerprint
                    && record.source_fingerprint.as_deref() == Some(source_fingerprint.as_str())
                    && record
                        .run_id
                        .as_deref()
                        .is_some_and(|run_id| run_id != current_run_id)
                    && record.outcome == ObservationOutcome::Pass
                    && record.target_health == TargetHealth::Healthy
                    && record.successes > 0
                    && record
                        .bytes_transferred
                        .is_some_and(|bytes| bytes >= 9 * 1024 * 1024)
                    && age_window.contains(&now.saturating_sub(record.observed_at))
            })
            .filter(|base| {
                let Some(base_run_id) = base.run_id.as_deref() else {
                    return false;
                };
                let already_followed_up = records.iter().any(|record| {
                    record.stage == ObservationStage::Reconnect
                        && record.evidence_kind == Some(EvidenceKind::DirectProbe)
                        && record.attempt_index == 0
                        && record.candidate_fingerprint == base.candidate_fingerprint
                        && record.source_fingerprint == base.source_fingerprint
                        && record
                            .run_id
                            .as_deref()
                            .is_some_and(|run_id| run_id != base_run_id && run_id != current_run_id)
                        && record.observed_at > base.observed_at
                        && (STABILITY_FOLLOWUP_MIN_AGE_SECS..=STABILITY_FOLLOWUP_MAX_AGE_SECS)
                            .contains(&(record.observed_at - base.observed_at))
                });
                let intervening_disruption = records.iter().any(|record| {
                    record.candidate_fingerprint == base.candidate_fingerprint
                        && record.source_fingerprint == base.source_fingerprint
                        && record.observed_at > base.observed_at
                        && record.observed_at < now
                        && record.evidence_kind == Some(EvidenceKind::DirectProbe)
                        && record.attempt_index == 0
                        && record.run_id.is_some()
                        && record.outcome != ObservationOutcome::Pass
                });
                !already_followed_up && !intervening_disruption
            })
            .max_by_key(|record| record.observed_at);

        if let Some(base) = base {
            eligible.push((config.clone(), now.saturating_sub(base.observed_at)));
        }
    }

    eligible
}

fn observation_run_id(observed_at: u64) -> String {
    env::var("GITHUB_RUN_ID")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map(|value| {
            let attempt = env::var("GITHUB_RUN_ATTEMPT").unwrap_or_else(|_| "1".to_string());
            format!("{value}_{attempt}")
        })
        .unwrap_or_else(|| format!("local_{observed_at}_{}", std::process::id()))
}

fn append_observation_run_id_suffix(base: &str, suffix: &str) -> Result<String, String> {
    let run_id = format!("{base}_{suffix}");
    if base.is_empty()
        || suffix.is_empty()
        || run_id.len() > 64
        || !run_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err("Observation run ID suffix is invalid".to_string());
    }
    Ok(run_id)
}

fn select_stability_test_batch(
    ranked: &[String],
    stable_selected: &[String],
    limit: usize,
    selection_target: usize,
    max_per_endpoint: usize,
    max_per_family: usize,
) -> Vec<String> {
    if limit == 0 || selection_target == 0 || stable_selected.len() >= selection_target {
        return Vec::new();
    }

    let mut selected_for_capacity = stable_selected.to_vec();
    let mut batch = Vec::with_capacity(limit.min(ranked.len()));

    for config in ranked {
        if batch.len() >= limit {
            break;
        }

        if selection_additional_potential_count(
            &selected_for_capacity,
            std::slice::from_ref(config),
            selection_target,
            max_per_endpoint,
            max_per_family,
        ) == 0
        {
            continue;
        }

        selected_for_capacity.push(config.clone());
        batch.push(config.clone());
    }

    batch
}

#[cfg(test)]
fn selection_eligible_count(
    configs: &[String],
    max_per_endpoint: usize,
    max_per_family: usize,
) -> usize {
    select_verified_configs(configs, configs.len(), max_per_endpoint, max_per_family).len()
}

fn selection_rejection_counts(
    configs: &[String],
    limit: usize,
    max_per_endpoint: usize,
    max_per_family: usize,
) -> (usize, usize, usize) {
    let mut endpoint_counts = HashMap::<(String, u16), usize>::new();
    let mut family_counts = HashMap::<String, usize>::new();
    let mut selected = 0usize;
    let mut endpoint_rejected = 0usize;
    let mut family_rejected = 0usize;

    for config in configs {
        if selected >= limit {
            break;
        }

        if let Some(endpoint) = endpoint(config) {
            if endpoint_counts.get(&endpoint).copied().unwrap_or(0) >= max_per_endpoint {
                endpoint_rejected += 1;
                continue;
            }

            let family = family_key(config);
            if family_counts.get(&family).copied().unwrap_or(0) >= max_per_family {
                family_rejected += 1;
                continue;
            }

            *endpoint_counts.entry(endpoint).or_insert(0) += 1;
            *family_counts.entry(family).or_insert(0) += 1;
            selected += 1;
        } else {
            let family = family_key(config);
            if family_counts.get(&family).copied().unwrap_or(0) >= max_per_family {
                family_rejected += 1;
                continue;
            }

            *family_counts.entry(family).or_insert(0) += 1;
            selected += 1;
        }
    }

    (selected, endpoint_rejected, family_rejected)
}

#[cfg(test)]
fn selection_potential_count(
    transfer_ranked: &[String],
    untested_strict: &[String],
    max_per_endpoint: usize,
    max_per_family: usize,
) -> usize {
    let mut combined = Vec::with_capacity(transfer_ranked.len() + untested_strict.len());
    combined.extend_from_slice(transfer_ranked);
    combined.extend_from_slice(untested_strict);
    selection_eligible_count(&combined, max_per_endpoint, max_per_family)
}

fn selection_additional_potential_count(
    selected: &[String],
    candidates: &[String],
    selection_limit: usize,
    max_per_endpoint: usize,
    max_per_family: usize,
) -> usize {
    if selected.len() >= selection_limit {
        return 0;
    }

    let mut combined = Vec::with_capacity(selected.len() + candidates.len());
    combined.extend_from_slice(selected);
    combined.extend_from_slice(candidates);

    select_verified_configs(&combined, selection_limit, max_per_endpoint, max_per_family)
        .len()
        .saturating_sub(selected.len())
}

fn adaptive_transfer_test_limit(
    selection_limit: usize,
    selected_len: usize,
    transfer_tested: usize,
    transfer_passed: usize,
    eligible_remaining: usize,
) -> usize {
    if selected_len >= selection_limit || eligible_remaining == 0 {
        return transfer_tested;
    }

    let remaining = selection_limit.saturating_sub(selected_len);
    let observed_rate = if transfer_tested < 16 {
        TRANSFER_RESERVE_DEFAULT_PASS_RATE
    } else {
        ((transfer_passed as f64 + 2.0) / (transfer_tested as f64 + 4.0)).clamp(0.35, 0.95)
    };

    let estimated_additional = ((remaining as f64 / observed_rate) * 1.20).ceil() as usize;
    let exploration_floor = remaining.saturating_add(8);
    let additional_budget = estimated_additional
        .max(exploration_floor)
        .min(eligible_remaining);

    transfer_tested
        .saturating_add(additional_budget)
        .min(FINAL_TRANSFER_TEST_LIMIT)
}

fn discovery_downstream_progressed(
    transfer_selected_before: usize,
    transfer_selected: usize,
    publishable_selected_before: usize,
    publishable_selected: usize,
) -> bool {
    transfer_selected > transfer_selected_before
        || publishable_selected > publishable_selected_before
}

#[allow(clippy::too_many_arguments)]
fn write_light_stats(
    path: &str,
    input_candidates: usize,
    security_rejected: usize,
    consumer_rejected: usize,
    full_path_verified: usize,
    full_path_tested: usize,
    transfer_stability_tested: usize,
    transfer_stability_passed: usize,
    transfer_tested: usize,
    transfer_passed: usize,
    stream_continuity_tested: usize,
    stream_continuity_passed: usize,
    selection_target: usize,
    strict_selectable: usize,
    stability_selectable: usize,
    transfer_selectable: usize,
    stream_selectable: usize,
    published: usize,
    historical_subscription_revisions: usize,
    recent_family_keys: usize,
    fresh_family_target_percent: usize,
    score_independent_exploration_percent: usize,
    published_from_fresh_families: usize,
    published_new_candidates: usize,
    published_expired_candidates: usize,
    published_revalidated: usize,
) -> Result<(), String> {
    if path.is_empty() {
        return Ok(());
    }

    let stats = serde_json::json!({
        "input_candidates": input_candidates,
        "security_rejected": security_rejected,
        "consumer_rejected": consumer_rejected,
        "full_path_verified": full_path_verified,
        "full_path_tested": full_path_tested,
        "transfer_stability_tested": transfer_stability_tested,
        "transfer_stability_passed": transfer_stability_passed,
        "transfer_tested": transfer_tested,
        "transfer_passed": transfer_passed,
        "stream_continuity_tested": stream_continuity_tested,
        "stream_continuity_passed": stream_continuity_passed,
        "selection_target": selection_target,
        "strict_selectable": strict_selectable,
        "stability_selectable": stability_selectable,
        "transfer_selectable": transfer_selectable,
        "stream_selectable": stream_selectable,
        "selection_shortfall": selection_target.saturating_sub(published),
        "published": published,
        "historical_subscription_revisions": historical_subscription_revisions,
        "recent_family_keys": recent_family_keys,
        "fresh_family_target_percent": fresh_family_target_percent,
        "score_independent_exploration_percent": score_independent_exploration_percent,
        "published_from_fresh_families": published_from_fresh_families,
        "published_from_recent_families": published.saturating_sub(published_from_fresh_families),
        "published_new_candidates": published_new_candidates,
        "published_expired_candidates": published_expired_candidates,
        "published_revalidated": published_revalidated,
        "revalidated_candidate_max_percent": REVALIDATED_CANDIDATE_PERCENT,
        "revalidation_window_seconds": REVALIDATION_WINDOW_SECS,
    });
    let body = serde_json::to_vec_pretty(&stats).map_err(|error| error.to_string())?;
    std::fs::write(path, body).map_err(|error| error.to_string())
}

#[allow(clippy::too_many_arguments)]
fn observation_backend(config: &str) -> ObservationBackend {
    match light_backend(config) {
        LightBackend::SingBox => ObservationBackend::SingBox,
        LightBackend::Xray => ObservationBackend::Xray,
        LightBackend::Fallback => ObservationBackend::Fallback,
    }
}

fn load_light_source_identities(path: &Path) -> HashMap<String, String> {
    let Ok(contents) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    let Ok(Value::Object(source_map)) = serde_json::from_str::<Value>(&contents) else {
        return HashMap::new();
    };

    source_map
        .into_iter()
        .filter_map(|(config, value)| {
            let Value::Array(values) = value else {
                return None;
            };
            let mut sources = values
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|source| !source.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>();
            sources.sort_unstable();
            sources.dedup();
            if sources.is_empty() {
                return None;
            }

            let mut hasher = Blake2b::<U32>::new();
            for source in sources {
                hasher.update((source.len() as u64).to_be_bytes());
                hasher.update(source.as_bytes());
            }
            let identity = hasher
                .finalize()
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            Some((config, identity))
        })
        .collect()
}

fn observation_metric_count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn create_light_observation_record(
    store: &ObservationStore,
    config: &str,
    run_id: &str,
    observed_at: u64,
    backend: ObservationBackend,
    stage: ObservationStage,
    target_profile: TargetProfile,
    probe_profile: Option<ProbeProfile>,
    outcome: ObservationOutcome,
    evidence_kind: Option<EvidenceKind>,
    metrics: Option<&ProxyMetrics>,
    target_health_evidence: Option<&TargetHealthEvidence>,
    failure_category: Option<FailureCategory>,
    probe_vantage: Option<&ProbeVantage>,
) -> Result<ObservationRecord, String> {
    create_light_observation_record_with_source(
        store,
        config,
        None,
        run_id,
        observed_at,
        backend,
        stage,
        target_profile,
        probe_profile,
        outcome,
        evidence_kind,
        metrics,
        target_health_evidence,
        failure_category,
        probe_vantage,
    )
}

#[allow(clippy::too_many_arguments)]
fn create_light_observation_record_with_source(
    store: &ObservationStore,
    config: &str,
    source_identity: Option<&str>,
    run_id: &str,
    observed_at: u64,
    backend: ObservationBackend,
    stage: ObservationStage,
    target_profile: TargetProfile,
    probe_profile: Option<ProbeProfile>,
    outcome: ObservationOutcome,
    evidence_kind: Option<EvidenceKind>,
    metrics: Option<&ProxyMetrics>,
    target_health_evidence: Option<&TargetHealthEvidence>,
    failure_category: Option<FailureCategory>,
    probe_vantage: Option<&ProbeVantage>,
) -> Result<ObservationRecord, String> {
    create_light_observation_record_with_source_and_override(
        store,
        config,
        source_identity,
        run_id,
        observed_at,
        backend,
        stage,
        target_profile,
        probe_profile,
        outcome,
        evidence_kind,
        metrics,
        target_health_evidence,
        failure_category,
        probe_vantage,
        None,
    )
}

#[derive(Clone, Copy, Debug, Default)]
struct ObservationMeasurementOverride {
    attempts: Option<usize>,
    successes: Option<usize>,
    bytes_transferred: Option<u64>,
    duration_ms: Option<f64>,
}

#[allow(clippy::too_many_arguments)]
fn create_light_observation_record_with_source_and_override(
    store: &ObservationStore,
    config: &str,
    source_identity: Option<&str>,
    run_id: &str,
    observed_at: u64,
    backend: ObservationBackend,
    stage: ObservationStage,
    target_profile: TargetProfile,
    probe_profile: Option<ProbeProfile>,
    outcome: ObservationOutcome,
    evidence_kind: Option<EvidenceKind>,
    metrics: Option<&ProxyMetrics>,
    target_health_evidence: Option<&TargetHealthEvidence>,
    failure_category: Option<FailureCategory>,
    probe_vantage: Option<&ProbeVantage>,
    measurement_override: Option<ObservationMeasurementOverride>,
) -> Result<ObservationRecord, String> {
    let (
        target_health,
        mut attempts,
        mut successes,
        target_count,
        target_success_count,
        median_latency_ms,
        jitter_ms,
        throughput_kbps,
        mut bytes_transferred,
        mut duration_ms,
    ) = match (outcome, metrics) {
        (ObservationOutcome::Pass, Some(metrics)) => {
            if metrics.attempts == 0 || metrics.successes == 0 {
                return Err("successful Light probe is missing attempt evidence".to_string());
            }
            if metrics.successful_targets.is_empty() {
                return Err("successful Light probe is missing target sample evidence".to_string());
            }
            let target_count = observation_metric_count(metrics.attempts);
            let target_success_count = observation_metric_count(metrics.successes);
            let bytes = match stage {
                ObservationStage::Stability1MiB => Some(LIGHT_TRANSFER_STABILITY_BYTES as u64),
                ObservationStage::SustainedStream9MiB => {
                    Some((STREAM_CONTINUITY_SEGMENTS * STREAM_CONTINUITY_SEGMENT_BYTES) as u64)
                }
                _ => None,
            };
            let throughput = (stage == ObservationStage::SustainedStream9MiB)
                .then_some(metrics.throughput_kbps)
                .filter(|value| value.is_finite() && *value > 0.0);
            let duration = (stage == ObservationStage::SustainedStream9MiB)
                .then_some(metrics.median_ms)
                .filter(|value| value.is_finite() && *value > 0.0);
            (
                TargetHealth::Healthy,
                observation_metric_count(metrics.attempts),
                observation_metric_count(metrics.successes),
                Some(target_count),
                Some(target_success_count),
                (metrics.median_ms.is_finite() && metrics.median_ms >= 0.0)
                    .then_some(metrics.median_ms),
                (metrics.jitter_ms.is_finite() && metrics.jitter_ms >= 0.0)
                    .then_some(metrics.jitter_ms),
                throughput,
                bytes,
                duration,
            )
        }
        (ObservationOutcome::Pass, None) => (
            TargetHealth::NotEvaluated,
            1,
            1,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ),
        (ObservationOutcome::Fail, Some(metrics)) => {
            let category = failure_category.ok_or_else(|| {
                "Fail observation requires an explicit failure category".to_string()
            })?;
            if is_local_rejection_category(category) {
                (
                    TargetHealth::NotEvaluated,
                    0,
                    0,
                    None,
                    None,
                    (metrics.median_ms.is_finite() && metrics.median_ms >= 0.0)
                        .then_some(metrics.median_ms),
                    (metrics.jitter_ms.is_finite() && metrics.jitter_ms >= 0.0)
                        .then_some(metrics.jitter_ms),
                    None,
                    None,
                    None,
                )
            } else {
                let evidence = target_health_evidence
                    .filter(|value| value.health == TargetHealth::Healthy)
                    .ok_or_else(|| {
                        "proxy failure requires independent healthy target evidence".to_string()
                    })?;
                if metrics.attempts == 0
                    || evidence.target_success_count == 0
                    || evidence.target_count == 0
                {
                    return Err(
                        "proxy failure is missing attempts or independent healthy target samples"
                            .to_string(),
                    );
                }
                (
                    TargetHealth::Healthy,
                    observation_metric_count(metrics.attempts),
                    0,
                    Some(observation_metric_count(evidence.target_count)),
                    Some(observation_metric_count(evidence.target_success_count)),
                    (metrics.median_ms.is_finite() && metrics.median_ms >= 0.0)
                        .then_some(metrics.median_ms),
                    (metrics.jitter_ms.is_finite() && metrics.jitter_ms >= 0.0)
                        .then_some(metrics.jitter_ms),
                    (metrics.throughput_kbps.is_finite() && metrics.throughput_kbps > 0.0)
                        .then_some(metrics.throughput_kbps),
                    None,
                    None,
                )
            }
        }
        (ObservationOutcome::Fail, None) => {
            let category = failure_category.ok_or_else(|| {
                "Fail observation requires an explicit failure category".to_string()
            })?;
            let local_rejection = matches!(
                category,
                FailureCategory::MalformedConfig
                    | FailureCategory::UnsupportedProtocol
                    | FailureCategory::ConsumerIncompatible
                    | FailureCategory::SelectionPolicyRejected
            );
            if local_rejection {
                (
                    TargetHealth::NotEvaluated,
                    0,
                    0,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
            } else {
                let evidence = target_health_evidence
                    .filter(|value| value.health == TargetHealth::Healthy)
                    .ok_or_else(|| {
                        "proxy failure requires independent healthy target evidence".to_string()
                    })?;
                if evidence.target_success_count == 0 || evidence.target_count == 0 {
                    return Err(
                        "proxy failure is missing successful target-health samples".to_string()
                    );
                }
                (
                    TargetHealth::Healthy,
                    1,
                    0,
                    Some(observation_metric_count(evidence.target_count)),
                    Some(observation_metric_count(evidence.target_success_count)),
                    None,
                    None,
                    None,
                    None,
                    None,
                )
            }
        }
        (ObservationOutcome::TargetUnavailable, None) => {
            let evidence = target_health_evidence
                .filter(|value| value.health == TargetHealth::Unavailable)
                .ok_or_else(|| {
                    "target-unavailable outcome requires independent outage evidence".to_string()
                })?;
            if evidence.target_count == 0 || evidence.target_success_count != 0 {
                return Err(
                    "target-unavailable outcome has inconsistent target samples".to_string()
                );
            }
            (
                TargetHealth::Unavailable,
                0,
                0,
                Some(observation_metric_count(evidence.target_count)),
                Some(0),
                None,
                None,
                None,
                None,
                None,
            )
        }
        (ObservationOutcome::Unknown, Some(metrics)) => {
            if metrics.attempts == 0
                || metrics.successes == 0
                || metrics.successes > metrics.attempts
            {
                return Err(
                    "partial Light observation requires consistent attempt and success evidence"
                        .to_string(),
                );
            }
            let evidence = target_health_evidence
                .filter(|value| value.health != TargetHealth::Unavailable)
                .ok_or_else(|| {
                    "partial success cannot be recorded during known target outage".to_string()
                })?;
            (
                evidence.health,
                observation_metric_count(metrics.attempts),
                observation_metric_count(metrics.successes),
                (evidence.target_count > 0)
                    .then(|| observation_metric_count(evidence.target_count)),
                (evidence.target_count > 0)
                    .then(|| observation_metric_count(evidence.target_success_count)),
                (metrics.median_ms.is_finite() && metrics.median_ms >= 0.0)
                    .then_some(metrics.median_ms),
                (metrics.jitter_ms.is_finite() && metrics.jitter_ms >= 0.0)
                    .then_some(metrics.jitter_ms),
                (metrics.throughput_kbps.is_finite() && metrics.throughput_kbps > 0.0)
                    .then_some(metrics.throughput_kbps),
                None,
                None,
            )
        }
        (ObservationOutcome::Unknown, None)
            if failure_category == Some(FailureCategory::MeasurementError) =>
        {
            let evidence = target_health_evidence.filter(|value| {
                matches!(
                    value.health,
                    TargetHealth::Unknown | TargetHealth::NotEvaluated
                )
            });
            (
                evidence.map_or(TargetHealth::Unknown, |value| value.health),
                1,
                0,
                evidence
                    .filter(|value| value.target_count > 0)
                    .map(|value| observation_metric_count(value.target_count)),
                evidence
                    .filter(|value| value.target_count > 0)
                    .map(|value| observation_metric_count(value.target_success_count)),
                None,
                None,
                None,
                None,
                None,
            )
        }
        (ObservationOutcome::Unknown, None) => {
            let evidence =
                target_health_evidence.filter(|value| value.health != TargetHealth::Unavailable);
            (
                evidence.map_or(TargetHealth::Unknown, |value| value.health),
                0,
                0,
                evidence
                    .filter(|value| value.target_count > 0)
                    .map(|value| observation_metric_count(value.target_count)),
                evidence
                    .filter(|value| value.target_count > 0)
                    .map(|value| observation_metric_count(value.target_success_count)),
                None,
                None,
                None,
                None,
                None,
            )
        }
        (ObservationOutcome::NotTested, None) => (
            TargetHealth::NotEvaluated,
            0,
            0,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        ),
        _ => return Err("Light observation outcome and metrics are inconsistent".to_string()),
    };

    if let Some(measurement) = measurement_override {
        if let Some(value) = measurement.attempts {
            attempts = observation_metric_count(value);
        }
        if outcome != ObservationOutcome::Fail {
            if let Some(value) = measurement.successes {
                successes = observation_metric_count(value);
            }
        } else {
            successes = 0;
        }
        if let Some(value) = measurement.bytes_transferred {
            bytes_transferred = (value > 0).then_some(value);
        }
        if let Some(value) = measurement.duration_ms {
            duration_ms = (value.is_finite() && value > 0.0).then_some(value);
        }
    }

    let probe_vantage = if stage == ObservationStage::PublicationEligibility {
        None
    } else {
        probe_vantage.cloned()
    };

    let target_identity = target_health_evidence
        .and_then(|value| value.target_identity)
        .map(|identity| {
            identity
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        });
    let target_identity = target_identity.as_deref().or_else(|| {
        metrics
            .and_then(|value| value.successful_targets.first())
            .map(String::as_str)
    });

    store.create_record_with_metadata(
        ObservationInput {
            config,
            source_identity,
            target_identity,
            pipeline_version: Some("2"),
            validator_version: Some(VALIDATOR_VERSION),
            model_version: None,
            target_version: None,
            probe_profile,
            run_id: Some(run_id),
            observed_at,
            attempt_index: 0,
            stage,
            outcome,
            target_profile,
            target_health,
            backend: Some(backend),
            failure_category,
            attempts,
            successes,
            median_latency_ms,
            jitter_ms,
            throughput_kbps,
            bytes_transferred,
            duration_ms,
        },
        ObservationMetadata {
            probe_vantage,
            evidence_kind,
            target_count,
            target_success_count,
            speed_prior_score: None,
            speed_prior_available: None,
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn create_light_probe_attempt_observation_record(
    store: &ObservationStore,
    config: &str,
    source_identity: Option<&str>,
    run_id: &str,
    observed_at: u64,
    backend: ObservationBackend,
    attempt_stage: ObservationStage,
    attempt_probe_profile: Option<ProbeProfile>,
    attempt: &ProbeAttemptEvidence,
    probe_vantage: Option<&ProbeVantage>,
) -> Result<ObservationRecord, String> {
    if attempt.attempt_index == 0 {
        return Err("Probe attempt index must be greater than zero".to_string());
    }
    if attempt.target.is_empty() || attempt.target.trim() != attempt.target {
        return Err("Probe attempt target identity is invalid".to_string());
    }
    if attempt.passed == attempt.failure_category.is_some() {
        return Err("Probe attempt outcome and failure category are inconsistent".to_string());
    }
    if attempt
        .latency_ms
        .is_some_and(|value| !value.is_finite() || value < 0.0)
        || !attempt.duration_ms.is_finite()
        || attempt.duration_ms < 0.0
    {
        return Err("Probe attempt measurements must be finite and non-negative".to_string());
    }
    if attempt.passed && attempt.latency_ms.is_none() {
        return Err("Successful probe attempt is missing latency evidence".to_string());
    }

    let stage = if attempt.reconnect {
        ObservationStage::Reconnect
    } else {
        attempt_stage
    };
    let probe_profile = if attempt.reconnect {
        Some(ProbeProfile::Reconnect)
    } else {
        attempt_probe_profile
    };
    let duration_ms = (attempt.duration_ms > 0.0).then_some(attempt.duration_ms);
    let throughput_kbps = duration_ms
        .filter(|_| attempt.bytes_transferred > 0)
        .map(|duration| attempt.bytes_transferred as f64 * 8.0 / duration)
        .filter(|value| value.is_finite() && *value > 0.0);

    store.create_record_with_metadata(
        ObservationInput {
            config,
            source_identity,
            target_identity: Some(&attempt.target),
            pipeline_version: Some("2"),
            validator_version: Some(VALIDATOR_VERSION),
            model_version: None,
            target_version: None,
            probe_profile,
            run_id: Some(run_id),
            observed_at,
            attempt_index: attempt.attempt_index,
            stage,
            outcome: if attempt.passed {
                ObservationOutcome::Pass
            } else {
                ObservationOutcome::Unknown
            },
            target_profile: TargetProfile::None,
            target_health: if attempt.passed {
                TargetHealth::NotEvaluated
            } else {
                TargetHealth::Unknown
            },
            backend: Some(backend),
            failure_category: attempt.failure_category,
            attempts: 1,
            successes: u32::from(attempt.passed),
            median_latency_ms: attempt.latency_ms,
            jitter_ms: None,
            throughput_kbps,
            bytes_transferred: Some(attempt.bytes_transferred),
            duration_ms,
        },
        ObservationMetadata {
            probe_vantage: probe_vantage.cloned(),
            evidence_kind: Some(EvidenceKind::DirectProbe),
            target_count: None,
            target_success_count: None,
            speed_prior_score: None,
            speed_prior_available: None,
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn append_light_probe_attempt_observations(
    store: &ObservationStore,
    records: &mut Vec<ObservationRecord>,
    config: &str,
    source_identity: Option<&str>,
    run_id: &str,
    observed_at: u64,
    backend: ObservationBackend,
    evidence: &CandidateValidationEvidence,
    attempt_stage: ObservationStage,
    attempt_probe_profile: Option<ProbeProfile>,
    probe_vantage: Option<&ProbeVantage>,
) -> Result<(), String> {
    for attempt in &evidence.probe_attempts {
        records.push(create_light_probe_attempt_observation_record(
            store,
            config,
            source_identity,
            run_id,
            observed_at,
            backend,
            attempt_stage,
            attempt_probe_profile,
            attempt,
            probe_vantage,
        )?);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct LightStageOutcome {
    outcome: ObservationOutcome,
    failure_category: Option<FailureCategory>,
    evidence_kind: Option<EvidenceKind>,
}

fn classify_light_stage(
    tested: bool,
    passed: bool,
    target_health: &TargetHealthEvidence,
) -> LightStageOutcome {
    if passed {
        return LightStageOutcome {
            outcome: ObservationOutcome::Pass,
            failure_category: None,
            evidence_kind: Some(EvidenceKind::DirectProbe),
        };
    }
    if !tested {
        return LightStageOutcome {
            outcome: ObservationOutcome::NotTested,
            failure_category: None,
            evidence_kind: None,
        };
    }
    match target_health.health {
        TargetHealth::Healthy => LightStageOutcome {
            outcome: ObservationOutcome::Fail,
            failure_category: Some(FailureCategory::HardValidationFailed),
            evidence_kind: Some(EvidenceKind::DirectProbe),
        },
        TargetHealth::Unavailable => LightStageOutcome {
            outcome: ObservationOutcome::TargetUnavailable,
            failure_category: Some(target_unavailability_failure_category(target_health)),
            evidence_kind: Some(EvidenceKind::DirectProbe),
        },
        TargetHealth::Unknown | TargetHealth::NotEvaluated => LightStageOutcome {
            outcome: ObservationOutcome::Unknown,
            failure_category: Some(FailureCategory::MeasurementError),
            evidence_kind: Some(EvidenceKind::DirectProbe),
        },
    }
}

fn is_local_rejection_category(category: FailureCategory) -> bool {
    matches!(
        category,
        FailureCategory::MalformedConfig
            | FailureCategory::UnsupportedProtocol
            | FailureCategory::ConsumerIncompatible
            | FailureCategory::SelectionPolicyRejected
    )
}

fn is_deterministic_candidate_failure_category(category: FailureCategory) -> bool {
    is_local_rejection_category(category)
        || matches!(
            category,
            FailureCategory::HardValidationFailed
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

fn is_deterministic_reconnect_failure_category(category: FailureCategory) -> bool {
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
    )
}

fn classify_candidate_validation_stage(
    evidence: Option<&CandidateValidationEvidence>,
    target_health: &TargetHealthEvidence,
    reconnect: bool,
) -> LightStageOutcome {
    let Some(evidence) = evidence else {
        return LightStageOutcome {
            outcome: ObservationOutcome::NotTested,
            failure_category: None,
            evidence_kind: None,
        };
    };
    let failure_category = if reconnect {
        evidence.reconnect_failure_category
    } else {
        evidence.failure_category
    };
    let attempted = if reconnect {
        evidence.reconnect_attempted
    } else {
        evidence.attempts > 0 || failure_category.is_some() || evidence.passed
    };
    if !attempted {
        return LightStageOutcome {
            outcome: ObservationOutcome::NotTested,
            failure_category: None,
            evidence_kind: None,
        };
    }
    let successes = if reconnect {
        evidence
            .reconnect_metrics
            .as_ref()
            .map_or(0, |metrics| metrics.successes)
    } else {
        evidence.successes
    };
    let passed = if reconnect {
        evidence
            .reconnect_metrics
            .as_ref()
            .is_some_and(|metrics| metrics.successes > 0)
    } else {
        evidence.passed
    };
    if passed && target_health.health != TargetHealth::Unavailable {
        return LightStageOutcome {
            outcome: ObservationOutcome::Pass,
            failure_category: None,
            evidence_kind: Some(EvidenceKind::DirectProbe),
        };
    }
    if !reconnect && failure_category.is_some_and(is_local_rejection_category) {
        return LightStageOutcome {
            outcome: ObservationOutcome::Fail,
            failure_category,
            evidence_kind: Some(EvidenceKind::DirectProbe),
        };
    }
    let deterministic_failure = failure_category.is_some_and(|category| {
        if reconnect {
            is_deterministic_reconnect_failure_category(category)
        } else {
            is_deterministic_candidate_failure_category(category)
        }
    });
    if target_health.health == TargetHealth::Healthy && deterministic_failure {
        return LightStageOutcome {
            outcome: ObservationOutcome::Fail,
            failure_category,
            evidence_kind: Some(EvidenceKind::DirectProbe),
        };
    }
    if target_health.health == TargetHealth::Unavailable && successes == 0 {
        return LightStageOutcome {
            outcome: ObservationOutcome::TargetUnavailable,
            failure_category: Some(target_unavailability_failure_category(target_health)),
            evidence_kind: Some(EvidenceKind::DirectProbe),
        };
    }
    LightStageOutcome {
        outcome: ObservationOutcome::Unknown,
        failure_category: Some(failure_category.unwrap_or(FailureCategory::Unknown)),
        evidence_kind: Some(EvidenceKind::DirectProbe),
    }
}

fn log_observation_v2_fallback(stage: &str, error: &str) {
    println!(
        "[ERROR] [Observation V2] {stage} | retaining legacy Light training path | reason: {error}"
    );
}

#[allow(clippy::too_many_arguments)]
async fn write_observation_v2_and_adapt_rows(
    consumer_compatibility_results: &[(String, bool)],
    discovery_candidates: &[String],
    run_id: &str,
    selected: &[String],
    history: &HashMap<String, HistoryEntry>,
    final_attempts: &HashMap<String, usize>,
    global_metadata: &HashMap<String, ProxyMetrics>,
    precheck_observation_evidence: &HashMap<String, CandidateValidationEvidence>,
    stability_observation_evidence: &HashMap<String, CandidateValidationEvidence>,
    stream_observation_evidence: &HashMap<String, CandidateValidationEvidence>,
    strict_observation_evidence: &HashMap<String, CandidateValidationEvidence>,
    stability_followup_evidence: &HashMap<String, CandidateValidationEvidence>,
    precheck_tested: &HashSet<String>,
    precheck_reused: &HashSet<String>,
    stability_tested: &HashSet<String>,
    stability_verified: &HashMap<String, ProxyMetrics>,
    stream_tested: &HashSet<String>,
    stream_verified: &HashMap<String, ProxyMetrics>,
    speed_ranking_scores: &SpeedRankingScores,
) -> Option<Vec<TrainingRow>> {
    let base_path =
        Path::new(&env::var("PROXYRIFT_TMP_DIR").unwrap_or_else(|_| "/tmp/proxyrift".to_string()))
            .join("observations-v2.jsonl");
    let mut store = match ObservationStore::from_env(&base_path) {
        Ok(Some(store)) => store,
        Ok(None) => return None,
        Err(error) => {
            log_observation_v2_fallback("Observation store initialization failed", &error);
            return None;
        }
    };

    let probe_vantage = match ProbeVantage::from_env() {
        Ok(vantage) => vantage,
        Err(error) => {
            log_observation_v2_fallback("Optional probe-vantage metadata omitted", &error);
            None
        }
    };
    let observed_at = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(value) => value.as_secs(),
        Err(error) => {
            log_observation_v2_fallback(
                "Observation capture disabled because the system clock is unavailable",
                &error.to_string(),
            );
            return None;
        }
    };
    let precheck_targets = [PRIMARY_TARGET, GOOGLE_GENERATE_204_TARGET];
    let (precheck_target_health, transfer_target_health, strict_target_health) = tokio::join!(
        inspect_target_health(&precheck_targets),
        inspect_target_health(LIGHT_TRANSFER_STABILITY_TARGETS),
        inspect_target_health(LIGHT_STRICT_VALIDATION_TARGETS),
    );
    let stability_target_health = transfer_target_health;
    let stream_target_health = transfer_target_health;
    let source_identities =
        load_light_source_identities(Path::new("subscriptions/.source-config-map.json"));

    let mut candidate_order = Vec::new();
    let mut seen_candidates = HashSet::new();
    for config in discovery_candidates
        .iter()
        .chain(final_attempts.keys())
        .chain(stability_tested.iter())
        .chain(stream_tested.iter())
        .chain(strict_observation_evidence.keys())
        .chain(stability_followup_evidence.keys())
        .chain(
            consumer_compatibility_results
                .iter()
                .map(|(config, _)| config),
        )
    {
        if seen_candidates.insert(config.clone()) {
            candidate_order.push(config.clone());
            if candidate_order.len() >= MAX_OBSERVATION_CANDIDATES {
                break;
            }
        }
    }

    let speed_prior_scores = candidate_order
        .iter()
        .map(|config| {
            (
                store.key().candidate_fingerprint(config),
                (
                    speed_ranking_scores.score(config),
                    speed_ranking_scores.has_candidate_history(config),
                ),
            )
        })
        .collect::<HashMap<_, _>>();
    if let Err(error) = store.set_speed_prior_scores(speed_prior_scores) {
        println!("[WARN] [Observation V2] Could not attach historical speed-prior scores: {error}");
        return None;
    }

    let selected = selected.iter().cloned().collect::<HashSet<_>>();
    let mut records = Vec::with_capacity(
        candidate_order.len().saturating_mul(6).saturating_add(
            consumer_compatibility_results
                .len()
                .min(MAX_OBSERVATION_CANDIDATES),
        ),
    );
    for (config, compatible) in consumer_compatibility_results
        .iter()
        .take(MAX_OBSERVATION_CANDIDATES)
    {
        let failure_category = (!compatible).then_some(FailureCategory::ConsumerIncompatible);
        let record = match create_light_observation_record_with_source(
            &store,
            config,
            source_identities.get(config).map(String::as_str),
            run_id,
            observed_at,
            observation_backend(config),
            ObservationStage::LightConsumerCompatibility,
            TargetProfile::None,
            None,
            if *compatible {
                ObservationOutcome::Pass
            } else {
                ObservationOutcome::Fail
            },
            None,
            None,
            None,
            failure_category,
            None,
        ) {
            Ok(record) => record,
            Err(error) => {
                log_observation_v2_fallback(
                    "Light consumer compatibility evidence could not be normalized",
                    &error,
                );
                return None;
            }
        };
        records.push(record);
    }
    for config in &candidate_order {
        let backend = observation_backend(config);
        let source_identity = source_identities.get(config).map(String::as_str);
        let precheck_metrics = global_metadata.get(config);
        let precheck_was_tested = precheck_tested.contains(config) || precheck_metrics.is_some();
        let precheck_stage = classify_light_stage(
            precheck_was_tested,
            precheck_metrics.is_some(),
            &precheck_target_health,
        );
        let precheck_outcome = precheck_stage.outcome;
        let precheck_failure_category = precheck_stage.failure_category;
        let precheck_evidence =
            if precheck_reused.contains(config) && precheck_outcome == ObservationOutcome::Pass {
                Some(EvidenceKind::ReusedPrecheck)
            } else {
                precheck_stage.evidence_kind
            };
        let precheck_target_profile = match precheck_metrics {
            Some(metrics)
                if metrics
                    .successful_targets
                    .iter()
                    .any(|target| target == LIGHT_PRECHECK_FALLBACK_TARGET) =>
            {
                TargetProfile::LightPrecheckFallback
            }
            Some(_) => TargetProfile::LightPrecheckPrimary,
            None => TargetProfile::None,
        };
        let precheck_vantage = (precheck_outcome != ObservationOutcome::NotTested)
            .then_some(probe_vantage.as_ref())
            .flatten();
        let precheck_record = match create_light_observation_record_with_source(
            &store,
            config,
            source_identity,
            run_id,
            observed_at,
            backend,
            ObservationStage::LightPrecheck,
            precheck_target_profile,
            Some(ProbeProfile::LightPrecheck),
            precheck_outcome,
            precheck_evidence,
            precheck_metrics,
            Some(&precheck_target_health),
            precheck_failure_category,
            precheck_vantage,
        ) {
            Ok(record) => record,
            Err(error) => {
                log_observation_v2_fallback(
                    "Light precheck evidence could not be normalized",
                    &error,
                );
                return None;
            }
        };
        records.push(precheck_record);

        if let Some(evidence) = precheck_observation_evidence.get(config) {
            if let Err(error) = append_light_probe_attempt_observations(
                &store,
                &mut records,
                config,
                source_identity,
                run_id,
                observed_at,
                backend,
                evidence,
                ObservationStage::LightPrecheck,
                Some(ProbeProfile::LightPrecheck),
                probe_vantage.as_ref(),
            ) {
                log_observation_v2_fallback(
                    "Per-attempt Light precheck evidence could not be normalized",
                    &error,
                );
                return None;
            }
        }

        let strict_evidence = strict_observation_evidence.get(config);
        let strict_metrics = strict_evidence.and_then(|evidence| evidence.metrics.as_ref());
        let strict_stage =
            classify_candidate_validation_stage(strict_evidence, &strict_target_health, false);
        let strict_measurement = strict_evidence.map(|evidence| ObservationMeasurementOverride {
            attempts: Some(evidence.attempts),
            successes: Some(evidence.successes),
            bytes_transferred: Some(evidence.bytes_transferred),
            duration_ms: Some(evidence.duration_ms),
        });
        let strict_vantage = (strict_stage.outcome != ObservationOutcome::NotTested)
            .then_some(probe_vantage.as_ref())
            .flatten();
        let strict_record = match create_light_observation_record_with_source_and_override(
            &store,
            config,
            source_identity,
            run_id,
            observed_at,
            backend,
            ObservationStage::StrictValidation,
            TargetProfile::None,
            None,
            strict_stage.outcome,
            strict_stage.evidence_kind,
            strict_metrics,
            Some(&strict_target_health),
            strict_stage.failure_category,
            strict_vantage,
            strict_measurement,
        ) {
            Ok(record) => record,
            Err(error) => {
                log_observation_v2_fallback(
                    "Strict-validation state could not be normalized",
                    &error,
                );
                return None;
            }
        };
        records.push(strict_record);

        let stability_metrics = stability_verified.get(config);
        let stability_was_tested = stability_tested.contains(config);
        let stability_stage = classify_light_stage(
            stability_was_tested,
            stability_metrics.is_some(),
            &stability_target_health,
        );
        let stability_outcome = stability_stage.outcome;
        let stability_failure_category = stability_stage.failure_category;
        let stability_evidence = stability_stage.evidence_kind;
        let stability_vantage = (stability_outcome != ObservationOutcome::NotTested)
            .then_some(probe_vantage.as_ref())
            .flatten();
        let stability_record = match create_light_observation_record_with_source(
            &store,
            config,
            source_identity,
            run_id,
            observed_at,
            backend,
            ObservationStage::Stability1MiB,
            TargetProfile::TransferStabilityPool,
            Some(ProbeProfile::Stability1MiB),
            stability_outcome,
            stability_evidence,
            stability_metrics,
            Some(&stability_target_health),
            stability_failure_category,
            stability_vantage,
        ) {
            Ok(record) => record,
            Err(error) => {
                log_observation_v2_fallback(
                    "Light stability evidence could not be normalized",
                    &error,
                );
                return None;
            }
        };
        records.push(stability_record);

        if let Some(evidence) = stability_observation_evidence.get(config) {
            if let Err(error) = append_light_probe_attempt_observations(
                &store,
                &mut records,
                config,
                source_identity,
                run_id,
                observed_at,
                backend,
                evidence,
                ObservationStage::Stability1MiB,
                Some(ProbeProfile::Stability1MiB),
                probe_vantage.as_ref(),
            ) {
                log_observation_v2_fallback(
                    "Per-attempt Light stability evidence could not be normalized",
                    &error,
                );
                return None;
            }
        }

        let stream_metrics = stream_verified.get(config);
        let stream_was_tested = stream_tested.contains(config);
        let stream_stage = classify_light_stage(
            stream_was_tested,
            stream_metrics.is_some(),
            &stream_target_health,
        );
        let stream_outcome = stream_stage.outcome;
        let stream_failure_category = stream_stage.failure_category;
        let stream_evidence = stream_stage.evidence_kind;
        let stream_vantage = (stream_outcome != ObservationOutcome::NotTested)
            .then_some(probe_vantage.as_ref())
            .flatten();
        let stream_record = match create_light_observation_record_with_source(
            &store,
            config,
            source_identity,
            run_id,
            observed_at,
            backend,
            ObservationStage::SustainedStream9MiB,
            TargetProfile::SustainedStreamTargetPool,
            Some(ProbeProfile::SustainedStream9MiB),
            stream_outcome,
            stream_evidence,
            stream_metrics,
            Some(&stream_target_health),
            stream_failure_category,
            stream_vantage,
        ) {
            Ok(record) => record,
            Err(error) => {
                log_observation_v2_fallback(
                    "Light sustained-stream evidence could not be normalized",
                    &error,
                );
                return None;
            }
        };
        records.push(stream_record);

        if let Some(evidence) = stream_observation_evidence.get(config) {
            if let Err(error) = append_light_probe_attempt_observations(
                &store,
                &mut records,
                config,
                source_identity,
                run_id,
                observed_at,
                backend,
                evidence,
                ObservationStage::SustainedStream9MiB,
                Some(ProbeProfile::SustainedStream9MiB),
                probe_vantage.as_ref(),
            ) {
                log_observation_v2_fallback(
                    "Per-attempt sustained-stream evidence could not be normalized",
                    &error,
                );
                return None;
            }
        }

        let reconnect_evidence = stability_followup_evidence.get(config);
        let reconnect_stage =
            classify_candidate_validation_stage(reconnect_evidence, &strict_target_health, false);
        let reconnect_metrics = reconnect_evidence.and_then(|evidence| evidence.metrics.as_ref());
        let reconnect_probe_profile = reconnect_evidence
            .is_some_and(|evidence| {
                evidence.attempts > 0 || evidence.failure_category.is_some() || evidence.passed
            })
            .then_some(ProbeProfile::Reconnect);
        let reconnect_measurement =
            reconnect_evidence.map(|evidence| ObservationMeasurementOverride {
                attempts: Some(evidence.attempts),
                successes: Some(evidence.successes),
                bytes_transferred: Some(evidence.bytes_transferred),
                duration_ms: Some(evidence.duration_ms),
            });
        let reconnect_vantage = reconnect_probe_profile
            .is_some()
            .then_some(probe_vantage.as_ref())
            .flatten();
        let reconnect_record = match create_light_observation_record_with_source_and_override(
            &store,
            config,
            source_identity,
            run_id,
            observed_at,
            backend,
            ObservationStage::Reconnect,
            TargetProfile::None,
            reconnect_probe_profile,
            reconnect_stage.outcome,
            reconnect_stage.evidence_kind,
            reconnect_metrics,
            Some(&strict_target_health),
            reconnect_stage.failure_category,
            reconnect_vantage,
            reconnect_measurement,
        ) {
            Ok(record) => record,
            Err(error) => {
                log_observation_v2_fallback("Reconnect state could not be normalized", &error);
                return None;
            }
        };
        records.push(reconnect_record);

        if let Some(evidence) = strict_evidence {
            if let Err(error) = append_light_probe_attempt_observations(
                &store,
                &mut records,
                config,
                source_identity,
                run_id,
                observed_at,
                backend,
                evidence,
                ObservationStage::StrictValidation,
                None,
                probe_vantage.as_ref(),
            ) {
                log_observation_v2_fallback(
                    "Per-attempt strict-validation evidence could not be normalized",
                    &error,
                );
                return None;
            }
        }

        let publication_tested = precheck_outcome == ObservationOutcome::Pass
            && stability_outcome == ObservationOutcome::Pass
            && stream_outcome == ObservationOutcome::Pass;
        let publication_decision = if publication_tested {
            if selected.contains(config) {
                (
                    ObservationOutcome::Pass,
                    None,
                    Some(EvidenceKind::DerivedSelection),
                )
            } else {
                (
                    ObservationOutcome::Fail,
                    Some(FailureCategory::SelectionPolicyRejected),
                    Some(EvidenceKind::DerivedSelection),
                )
            }
        } else {
            (ObservationOutcome::NotTested, None, None)
        };
        let (publication_outcome, publication_failure, publication_evidence) = publication_decision;
        let publication_record = match create_light_observation_record_with_source(
            &store,
            config,
            source_identity,
            run_id,
            observed_at,
            backend,
            ObservationStage::PublicationEligibility,
            TargetProfile::None,
            None,
            publication_outcome,
            publication_evidence,
            None,
            None,
            publication_failure,
            None,
        ) {
            Ok(record) => record,
            Err(error) => {
                log_observation_v2_fallback(
                    "Publication eligibility evidence could not be normalized",
                    &error,
                );
                return None;
            }
        };
        records.push(publication_record);
    }

    if records.is_empty() {
        return Some(Vec::new());
    }
    if let Err(error) = store.append(records, observed_at) {
        log_observation_v2_fallback("Observation store append failed", &error);
        return None;
    }
    let stored_records = match store.read(observed_at) {
        Ok(records) => records,
        Err(error) => {
            log_observation_v2_fallback(
                "Stored observations failed integrity verification",
                &error,
            );
            return None;
        }
    };
    let mut run_records = HashMap::<String, Vec<ObservationRecord>>::new();
    for record in stored_records {
        if record.run_id.as_deref() == Some(run_id) {
            run_records
                .entry(record.candidate_fingerprint.clone())
                .or_default()
                .push(record);
        }
    }

    let mut rows = Vec::with_capacity(final_attempts.len());
    for config in final_attempts.keys() {
        let fingerprint = store.key().candidate_fingerprint(config);
        let Some(observations) = run_records.get(&fingerprint) else {
            continue;
        };
        let (history_rate, history_checks) = historical_score(config, history);
        let features = light_training_features(
            config,
            global_metadata.get(config),
            history_rate,
            history_checks,
        );
        let legacy_candidate_fingerprint = history_fingerprint(config);
        let legacy_strict_checks = final_attempts.get(config).copied().unwrap_or_default() as u64;
        match adapt_observation_v2_speed_row(
            store.key(),
            observations,
            features,
            &legacy_candidate_fingerprint,
            legacy_strict_checks,
        ) {
            Ok(Some(row)) => rows.push(row),
            Ok(None) => {}
            Err(error) => {
                log_observation_v2_fallback(
                    "Observation V2 training adapter rejected a row",
                    &error,
                );
                return None;
            }
        }
    }

    println!(
        "[INFO] [Observation V2] Verified current-run observations: {} | Adapted Light speed rows: {}",
        run_records.values().map(Vec::len).sum::<usize>(),
        rows.len()
    );
    Some(rows)
}

#[allow(clippy::too_many_arguments)]
async fn persist_light_result(
    output: &str,
    consumer_compatibility_results: &[(String, bool)],
    selected: &[String],
    discovery_candidates: &[String],
    xray: &str,
    singbox: &str,
    workers: usize,
    history_path: &str,
    history: &HashMap<String, HistoryEntry>,
    final_attempts: &HashMap<String, usize>,
    final_metadata: &HashMap<String, ProxyMetrics>,
    global_metadata: &HashMap<String, ProxyMetrics>,
    precheck_observation_evidence: &HashMap<String, CandidateValidationEvidence>,
    stability_observation_evidence: &HashMap<String, CandidateValidationEvidence>,
    stream_observation_evidence: &HashMap<String, CandidateValidationEvidence>,
    precheck_tested: &HashSet<String>,
    precheck_reused: &HashSet<String>,
    stability_tested: &HashSet<String>,
    stability_verified: &HashMap<String, ProxyMetrics>,
    transfer_tested: &HashSet<String>,
    transfer_verified: &HashMap<String, ProxyMetrics>,
    stream_tested: &HashSet<String>,
    stream_verified: &HashMap<String, ProxyMetrics>,
    speed_ranking_scores: &SpeedRankingScores,
) -> Result<(), String> {
    write_light_lines(output, selected)?;
    let run_started_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs())
        .unwrap_or_default();
    let run_id = observation_run_id(run_started_at);
    let mut strict_observation_evidence = HashMap::new();
    let mut stability_followup_evidence = HashMap::new();
    let base_path =
        Path::new(&env::var("PROXYRIFT_TMP_DIR").unwrap_or_else(|_| "/tmp/proxyrift".to_string()))
            .join("observations-v2.jsonl");
    let observation_store = match ObservationStore::from_env(&base_path) {
        Ok(Some(store)) => Some(store),
        Ok(None) => None,
        Err(error) => {
            log_observation_v2_fallback("Observation store initialization failed", &error);
            None
        }
    };

    if let Some(store) = observation_store.as_ref() {
        let strict_candidates = select_observation_sample(
            discovery_candidates,
            STRICT_OBSERVATION_BUDGET,
            recheck_exploration_seed(0),
        );
        if !strict_candidates.is_empty() {
            match validate_light_strict_batch(xray, singbox, &strict_candidates, workers).await {
                Ok(evidence) => {
                    let tested = evidence.len();
                    let passed = evidence.values().filter(|value| value.passed).count();
                    let failed = evidence
                        .values()
                        .filter(|value| {
                            !value.passed
                                && value.successes == 0
                                && value.failure_category.is_some()
                        })
                        .count();
                    strict_observation_evidence = evidence;
                    println!(
                        "[INFO] [Light Validation V2] Unbiased shadow strict sample | Candidates: {} | Tested: {} | Passed: {} | Candidate failures: {} | Population: {}",
                        strict_candidates.len(),
                        tested,
                        passed,
                        failed,
                        discovery_candidates.len()
                    );
                }
                Err(error) => println!(
                    "[WARN] [Light Validation V2] Shadow strict sample unavailable; labels left unobserved: {error}"
                ),
            }
        }

        let source_identities =
            load_light_source_identities(Path::new("subscriptions/.source-config-map.json"));
        let stability_preflight_completed = Path::new(
            &env::var("PROXYRIFT_TMP_DIR").unwrap_or_else(|_| "/tmp/proxyrift".to_string()),
        )
        .join("stability-followups-preflight-completed")
        .is_file();
        if !stability_preflight_completed
            && !source_identities.is_empty()
            && !discovery_candidates.is_empty()
        {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_secs())
                .unwrap_or_default();
            match store.read(now) {
                Ok(records) => {
                    let eligible = stability_followup_candidates_by_age(
                        discovery_candidates,
                        &source_identities,
                        store,
                        &records,
                        now,
                        &run_id,
                        STABILITY_FOLLOWUP_MIN_INITIAL_AGE_SECS..=STABILITY_FOLLOWUP_MAX_AGE_SECS,
                    );
                    let eligible_candidates = eligible
                        .iter()
                        .map(|(config, _)| config.clone())
                        .collect::<Vec<_>>();
                    let mut selected_followups = select_observation_sample(
                        &eligible_candidates,
                        STABILITY_FOLLOWUP_BUDGET,
                        recheck_exploration_seed(1),
                    );
                    let ages = eligible.into_iter().collect::<HashMap<_, _>>();
                    let minimum_age = selected_followups
                        .iter()
                        .filter_map(|config| ages.get(config).copied())
                        .min();
                    let wait_seconds = minimum_age
                        .map(|age| STABILITY_FOLLOWUP_MIN_AGE_SECS.saturating_sub(age))
                        .unwrap_or_default();
                    let maximum_age_before_wait = STABILITY_FOLLOWUP_MAX_AGE_SECS
                        .saturating_sub(wait_seconds)
                        .saturating_sub(STABILITY_FOLLOWUP_VALIDATION_GUARD_SECS);
                    selected_followups.retain(|config| {
                        ages.get(config)
                            .is_some_and(|age| *age <= maximum_age_before_wait)
                    });

                    if wait_seconds > 0 && !selected_followups.is_empty() {
                        println!(
                            "[INFO] [ML Stability] Waiting {}s so follow-up probes meet the minimum elapsed delay",
                            wait_seconds
                        );
                        tokio::time::sleep(Duration::from_secs(wait_seconds)).await;
                    }

                    if !selected_followups.is_empty() {
                        let after_wait = SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .map(|value| value.as_secs())
                            .unwrap_or_default();
                        match store.read(after_wait) {
                            Ok(updated_records) => {
                                selected_followups = stability_followup_candidates_by_age(
                                    &selected_followups,
                                    &source_identities,
                                    store,
                                    &updated_records,
                                    after_wait,
                                    &run_id,
                                    STABILITY_FOLLOWUP_MIN_AGE_SECS
                                        ..=STABILITY_FOLLOWUP_MAX_AGE_SECS.saturating_sub(
                                            STABILITY_FOLLOWUP_VALIDATION_GUARD_SECS,
                                        ),
                                )
                                .into_iter()
                                .map(|(config, _)| config)
                                .collect();
                            }
                            Err(error) => {
                                println!(
                                    "[WARN] [ML Stability] Could not refresh due follow-ups: {error}"
                                );
                                selected_followups.clear();
                            }
                        }
                    }

                    if !selected_followups.is_empty() {
                        match validate_light_strict_batch(
                            xray,
                            singbox,
                            &selected_followups,
                            workers,
                        )
                        .await
                        {
                            Ok(evidence) => {
                                let tested = evidence.len();
                                let passed =
                                    evidence.values().filter(|value| value.passed).count();
                                let other = tested.saturating_sub(passed);
                                stability_followup_evidence = evidence;
                                println!(
                                    "[INFO] [ML Stability] Delayed cross-run follow-up | Selected: {} | Tested: {} | Passed: {} | Other outcomes: {}",
                                    selected_followups.len(),
                                    tested,
                                    passed,
                                    other
                                );
                            }
                            Err(error) => println!(
                                "[WARN] [ML Stability] Follow-up validation unavailable; stability labels left unobserved: {error}"
                            ),
                        }
                    } else {
                        println!(
                            "[INFO] [ML Stability] No candidates remained inside the guarded elapsed-time follow-up window"
                        );
                    }
                }
                Err(error) => println!(
                    "[WARN] [ML Stability] Could not read prior observations for delayed follow-ups: {error}"
                ),
            }
        }
    }

    let v2_training_rows = write_observation_v2_and_adapt_rows(
        consumer_compatibility_results,
        discovery_candidates,
        &run_id,
        selected,
        history,
        final_attempts,
        global_metadata,
        precheck_observation_evidence,
        stability_observation_evidence,
        stream_observation_evidence,
        &strict_observation_evidence,
        &stability_followup_evidence,
        precheck_tested,
        precheck_reused,
        stability_tested,
        stability_verified,
        stream_tested,
        stream_verified,
        speed_ranking_scores,
    )
    .await;
    persist_light_training_data(
        history,
        final_attempts,
        final_metadata,
        global_metadata,
        transfer_tested,
        transfer_verified,
        stream_tested,
        stream_verified,
        v2_training_rows.as_deref(),
    )?;

    let strict_tested = transfer_tested.clone();
    let strict_passed = transfer_verified.keys().cloned().collect::<HashSet<_>>();
    let stream_passed = stream_verified.keys().cloned().collect::<HashSet<_>>();
    if let Err(error) = proxyrift::source_discovery::record_light_results(
        &strict_tested,
        &strict_passed,
        stream_tested,
        &stream_passed,
        selected,
    ) {
        println!("[WARN] [Source quality] Failed to persist Light feedback: {error}");
    }

    persist_history(history_path, history, transfer_tested, transfer_verified)
}

fn value(args: &[String], name: &str, default: &str) -> String {
    args.windows(2)
        .find(|pair| pair[0] == name)
        .map(|pair| pair[1].clone())
        .unwrap_or_else(|| default.to_string())
}

fn required(args: &[String], name: &str) -> Result<String, String> {
    let result = value(args, name, "");
    if result.is_empty() {
        Err(format!("missing required argument {name}"))
    } else {
        Ok(result)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct HistoryEntry {
    checks: u64,
    passes: u64,
    last_seen: u64,
}

fn history_identity(config: &str) -> String {
    let cleaned = config.split('#').next().unwrap_or(config);

    if cleaned
        .split_once("://")
        .map(|(scheme, _)| scheme.eq_ignore_ascii_case("vmess"))
        .unwrap_or(false)
    {
        if let Some(payload) = cleaned.split_once("://").map(|(_, rest)| rest) {
            let payload = payload.split('#').next().unwrap_or("").trim();
            let mut padded = payload.to_string();
            while !padded.len().is_multiple_of(4) {
                padded.push('=');
            }

            for candidate in [payload, padded.as_str()] {
                for bytes in [
                    STANDARD.decode(candidate),
                    URL_SAFE.decode(candidate),
                    URL_SAFE_NO_PAD.decode(candidate),
                ]
                .into_iter()
                .flatten()
                {
                    if let Ok(mut value) = serde_json::from_slice::<Value>(&bytes) {
                        if let Value::Object(object) = &mut value {
                            object.remove("ps");
                        }
                        if let Ok(canonical) = serde_json::to_string(&value) {
                            return canonical;
                        }
                    }
                }
            }
        }
    }

    cleaned.to_string()
}

fn fnv64(input: &[u8], seed: u64) -> u64 {
    let mut hash = seed;
    for byte in input {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn history_fingerprint(config: &str) -> String {
    let identity = history_identity(config);
    let first = fnv64(identity.as_bytes(), 0xcbf29ce484222325);
    let second = fnv64(identity.as_bytes(), 0x9e3779b97f4a7c15);
    format!("{first:016x}{second:016x}")
}

fn observation_fingerprint(config: &str) -> String {
    let first = fnv64(config.as_bytes(), 0xcbf29ce484222325);
    let second = fnv64(config.as_bytes(), 0x9e3779b97f4a7c15);
    format!("{first:016x}{second:016x}")
}

fn load_candidate_ledger(path: &str, now: u64) -> HashMap<String, u64> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    let Ok(document) = serde_json::from_str::<Value>(&content) else {
        println!("[WARN] [Light reuse] Candidate ledger is invalid; all candidates will be treated as new");
        return HashMap::new();
    };
    if document.get("version").and_then(Value::as_u64) != Some(1) {
        println!("[WARN] [Light reuse] Candidate ledger version is unsupported; all candidates will be treated as new");
        return HashMap::new();
    }

    document
        .get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let fingerprint = entry.get("config_id")?.as_str()?;
            let validated_at = entry.get("validated_at")?.as_u64()?;
            if fingerprint.len() != 32
                || validated_at > now
                || now.saturating_sub(validated_at) >= REVALIDATION_WINDOW_SECS
            {
                return None;
            }
            Some((fingerprint.to_string(), validated_at))
        })
        .collect()
}

fn active_revalidated_fingerprints(
    ledger: &HashMap<String, u64>,
    active_fingerprints: &HashSet<String>,
    now: u64,
) -> HashSet<String> {
    ledger
        .iter()
        .filter_map(|(fingerprint, validated_at)| {
            (active_fingerprints.contains(fingerprint)
                && *validated_at <= now
                && now.saturating_sub(*validated_at) < REVALIDATION_WINDOW_SECS)
                .then_some(fingerprint.clone())
        })
        .collect()
}

fn interleave_repeat_candidates(
    candidates: &[String],
    repeat_fingerprints: &HashSet<String>,
) -> (Vec<String>, usize) {
    let mut fresh = VecDeque::new();
    let mut repeats = VecDeque::new();
    for candidate in candidates {
        if repeat_fingerprints.contains(&history_fingerprint(candidate)) {
            repeats.push_back(candidate.clone());
        } else {
            fresh.push_back(candidate.clone());
        }
    }

    let repeat_budget = fresh.len() / 4;
    let mut ordered = Vec::with_capacity(candidates.len());
    let mut used_repeats = 0usize;
    while !fresh.is_empty() {
        for _ in 0..4 {
            if let Some(candidate) = fresh.pop_front() {
                ordered.push(candidate);
            } else {
                break;
            }
        }
        if used_repeats < repeat_budget {
            if let Some(candidate) = repeats.pop_front() {
                ordered.push(candidate);
                used_repeats += 1;
            }
        }
    }
    (ordered, used_repeats)
}

fn persist_candidate_ledger(
    path: &str,
    ledger: &mut HashMap<String, u64>,
    fully_validated: &HashSet<String>,
    now: u64,
) -> Result<(), String> {
    ledger.retain(|_, validated_at| {
        *validated_at <= now && now.saturating_sub(*validated_at) < REVALIDATION_WINDOW_SECS
    });
    for config in fully_validated {
        ledger.insert(history_fingerprint(config), now);
    }

    if ledger.len() > MAX_CANDIDATE_LEDGER_ENTRIES {
        let mut entries = ledger
            .iter()
            .map(|(key, value)| (key.clone(), *value))
            .collect::<Vec<_>>();
        entries.sort_unstable_by_key(|entry| std::cmp::Reverse(entry.1));
        entries.truncate(MAX_CANDIDATE_LEDGER_ENTRIES);
        ledger.clear();
        ledger.extend(entries);
    }

    let entries = ledger
        .iter()
        .map(|(config_id, validated_at)| {
            serde_json::json!({"config_id": config_id, "validated_at": validated_at})
        })
        .collect::<Vec<_>>();
    let document = serde_json::json!({
        "version": 1,
        "retention_seconds": REVALIDATION_WINDOW_SECS,
        "updated_at": now,
        "entries": entries,
    });
    let body = serde_json::to_vec_pretty(&document).map_err(|error| error.to_string())?;
    if let Some(parent) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temporary = format!("{path}.tmp");
    std::fs::write(&temporary, body).map_err(|error| error.to_string())?;
    if let Err(error) = std::fs::rename(&temporary, path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error.to_string());
    }
    Ok(())
}

fn load_light_cohorts(path: &str) -> Result<Vec<Vec<String>>, String> {
    let current = read_lines(path)
        .unwrap_or_default()
        .into_iter()
        .filter(|line| !line.starts_with('#'))
        .collect::<Vec<_>>();

    let mut cohorts = vec![current];
    let history_commits = Command::new("git")
        .args(["log", "--format=%H", "--", path])
        .output();

    let Ok(history_commits) = history_commits else {
        return Ok(cohorts);
    };
    if !history_commits.status.success() {
        return Ok(cohorts);
    }

    for commit in String::from_utf8_lossy(&history_commits.stdout)
        .lines()
        .skip(1)
        .take(HISTORICAL_LIGHT_COHORTS)
    {
        let output = Command::new("git")
            .args(["show", &format!("{commit}:{path}")])
            .output();

        let Ok(output) = output else {
            continue;
        };
        if !output.status.success() {
            continue;
        }

        let values = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(ToOwned::to_owned)
            .collect::<Vec<_>>();
        if !values.is_empty() {
            cohorts.push(values);
        }
    }

    Ok(cohorts)
}

fn load_history(path: &str) -> Result<HashMap<String, HistoryEntry>, String> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return Ok(HashMap::new());
    };

    let value = match serde_json::from_str::<Value>(&content) {
        Ok(value) => value,
        Err(error) => {
            println!("[WARN] Ignoring invalid Light history: {error}");
            return Ok(HashMap::new());
        }
    };

    if value.get("version").and_then(Value::as_u64) != Some(2) {
        return Ok(HashMap::new());
    }

    let Some(entries) = value.get("entries").and_then(Value::as_object) else {
        return Ok(HashMap::new());
    };

    let mut history = HashMap::new();
    for (fingerprint, entry) in entries {
        let checks = entry.get("checks").and_then(Value::as_u64).unwrap_or(0);
        let passes = entry.get("passes").and_then(Value::as_u64).unwrap_or(0);
        let last_seen = entry.get("last_seen").and_then(Value::as_u64).unwrap_or(0);
        if checks == 0 && last_seen == 0 {
            continue;
        }
        history.insert(
            fingerprint.clone(),
            HistoryEntry {
                checks,
                passes: passes.min(checks),
                last_seen,
            },
        );
    }

    Ok(history)
}

fn persist_history(
    path: &str,
    history: &HashMap<String, HistoryEntry>,
    full_path_tested: &HashSet<String>,
    full_path_passed: &HashMap<String, ProxyMetrics>,
) -> Result<(), String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs();

    let mut updated = history.clone();
    for config in full_path_tested {
        let fingerprint = history_fingerprint(config);
        let entry = updated.entry(fingerprint).or_default();
        entry.checks = entry.checks.saturating_add(1);
        entry.passes = entry
            .passes
            .saturating_add(u64::from(full_path_passed.contains_key(config)));
        entry.last_seen = now;
    }

    updated.retain(|_, entry| entry.last_seen.saturating_add(HISTORY_RETENTION_SECS) >= now);

    if updated.len() > HISTORY_MAX_ENTRIES {
        let mut entries = updated.into_iter().collect::<Vec<_>>();
        entries.sort_unstable_by_key(|(_, entry)| std::cmp::Reverse(entry.last_seen));
        entries.truncate(HISTORY_MAX_ENTRIES);
        updated = entries.into_iter().collect();
    }

    let mut entries = BTreeMap::new();
    for (fingerprint, entry) in updated {
        entries.insert(
            fingerprint,
            serde_json::json!({
                "checks": entry.checks,
                "passes": entry.passes.min(entry.checks),
                "last_seen": entry.last_seen,
            }),
        );
    }

    let document = serde_json::json!({
        "version": 2,
        "entries": entries,
    });
    let body = serde_json::to_vec_pretty(&document).map_err(|error| error.to_string())?;
    let temporary = format!("{path}.tmp");
    std::fs::write(&temporary, body).map_err(|error| error.to_string())?;
    if let Err(error) = std::fs::rename(&temporary, path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error.to_string());
    }
    Ok(())
}

fn historical_score(config: &str, history: &HashMap<String, HistoryEntry>) -> (f64, u64) {
    history
        .get(&history_fingerprint(config))
        .map(|entry| {
            (
                (entry.passes as f64 + 2.0) / (entry.checks as f64 + 4.0),
                entry.checks,
            )
        })
        .unwrap_or((0.5, 0))
}

fn sort_ranked(
    configs: &mut [String],
    metadata: &HashMap<String, ProxyMetrics>,
    positions: &HashMap<String, usize>,
    history: &HashMap<String, HistoryEntry>,
) {
    configs.sort_unstable_by(|a, b| {
        let ma = metadata.get(a);
        let mb = metadata.get(b);

        let a_successes = ma.map(|m| m.successes).unwrap_or(0);
        let b_successes = mb.map(|m| m.successes).unwrap_or(0);
        let a_attempts = ma.map(|m| m.attempts.max(1)).unwrap_or(1);
        let b_attempts = mb.map(|m| m.attempts.max(1)).unwrap_or(1);
        let a_success_rate = a_successes as f64 / a_attempts as f64;
        let b_success_rate = b_successes as f64 / b_attempts as f64;
        let a_median = ma.map(|m| m.median_ms).unwrap_or(f64::INFINITY);
        let b_median = mb.map(|m| m.median_ms).unwrap_or(f64::INFINITY);
        let a_jitter = ma.map(|m| m.jitter_ms).unwrap_or(f64::INFINITY);
        let b_jitter = mb.map(|m| m.jitter_ms).unwrap_or(f64::INFINITY);
        let a_throughput = ma.map(|m| m.throughput_kbps).unwrap_or(0.0);
        let b_throughput = mb.map(|m| m.throughput_kbps).unwrap_or(0.0);
        let a_min = ma.map(|m| m.min_ms).unwrap_or(f64::INFINITY);
        let b_min = mb.map(|m| m.min_ms).unwrap_or(f64::INFINITY);
        let (a_history_rate, a_history_checks) = historical_score(a, history);
        let (b_history_rate, b_history_checks) = historical_score(b, history);

        b_success_rate
            .total_cmp(&a_success_rate)
            .then_with(|| b_successes.cmp(&a_successes))
            .then_with(|| a_median.total_cmp(&b_median))
            .then_with(|| a_jitter.total_cmp(&b_jitter))
            .then_with(|| b_throughput.total_cmp(&a_throughput))
            .then_with(|| a_history_rate.total_cmp(&b_history_rate))
            .then_with(|| b_history_checks.cmp(&a_history_checks))
            .then_with(|| a_min.total_cmp(&b_min))
            .then_with(|| {
                positions
                    .get(a)
                    .copied()
                    .unwrap_or(usize::MAX)
                    .cmp(&positions.get(b).copied().unwrap_or(usize::MAX))
            })
            .then_with(|| a.cmp(b))
    });
}

fn sort_by_measured_stream_speed(configs: &mut [String], metrics: &HashMap<String, ProxyMetrics>) {
    configs.sort_unstable_by(|left, right| {
        let left_metrics = metrics.get(left);
        let right_metrics = metrics.get(right);
        let left_speed = left_metrics
            .map(|value| value.throughput_kbps)
            .unwrap_or(0.0);
        let right_speed = right_metrics
            .map(|value| value.throughput_kbps)
            .unwrap_or(0.0);
        let left_duration = left_metrics
            .map(|value| value.median_ms)
            .unwrap_or(f64::INFINITY);
        let right_duration = right_metrics
            .map(|value| value.median_ms)
            .unwrap_or(f64::INFINITY);
        let left_jitter = left_metrics
            .map(|value| value.jitter_ms)
            .unwrap_or(f64::INFINITY);
        let right_jitter = right_metrics
            .map(|value| value.jitter_ms)
            .unwrap_or(f64::INFINITY);
        right_speed
            .total_cmp(&left_speed)
            .then_with(|| left_duration.total_cmp(&right_duration))
            .then_with(|| left_jitter.total_cmp(&right_jitter))
            .then_with(|| left.cmp(right))
    });
}

fn rank_discovery_candidates(
    candidates: &[String],
    speed_ranking_scores: &SpeedRankingScores,
    seed: u64,
    recent_families: &HashSet<String>,
) -> Vec<String> {
    if candidates.is_empty() {
        return Vec::new();
    }

    let mut fresh_candidates = Vec::new();
    let mut recent_candidates = Vec::new();
    for config in candidates {
        if recent_families.contains(&family_key(config)) {
            recent_candidates.push(config.clone());
        } else {
            fresh_candidates.push(config.clone());
        }
    }
    if fresh_candidates.is_empty() {
        fresh_candidates = std::mem::take(&mut recent_candidates);
    }

    let mut ranked = fresh_candidates.clone();
    ranked.sort_unstable_by(|a, b| {
        speed_ranking_scores
            .score(b)
            .total_cmp(&speed_ranking_scores.score(a))
            .then_with(|| a.cmp(b))
    });

    let mut exploration = fresh_candidates;
    exploration.sort_unstable_by_key(|config| exploration_sort_key(config, seed));

    let mut ordered = Vec::with_capacity(candidates.len());
    if !ranked.is_empty() {
        let exploration_target = ranked
            .len()
            .saturating_mul(RECHECK_EXPLORATION_PERCENT)
            .div_ceil(100)
            .clamp(1, ranked.len());

        let mut selected = HashSet::with_capacity(ranked.len());
        let mut ranked_index = 0usize;
        let mut exploration_index = 0usize;
        let mut exploration_selected = 0usize;

        for position in 0..ranked.len() {
            let exploration_due = ((position + 1) * exploration_target) / ranked.len()
                > (position * exploration_target) / ranked.len();

            if exploration_due && exploration_selected < exploration_target {
                while exploration_index < exploration.len()
                    && selected.contains(&exploration[exploration_index])
                {
                    exploration_index += 1;
                }

                if let Some(config) = exploration.get(exploration_index) {
                    selected.insert(config.clone());
                    ordered.push(config.clone());
                    exploration_selected += 1;
                    exploration_index += 1;
                    continue;
                }
            }

            while ranked_index < ranked.len() && selected.contains(&ranked[ranked_index]) {
                ranked_index += 1;
            }

            if let Some(config) = ranked.get(ranked_index) {
                selected.insert(config.clone());
                ordered.push(config.clone());
                ranked_index += 1;
            }
        }
    }

    recent_candidates.sort_unstable_by(|a, b| {
        speed_ranking_scores
            .score(b)
            .total_cmp(&speed_ranking_scores.score(a))
            .then_with(|| a.cmp(b))
    });
    ordered.extend(recent_candidates);
    ordered
}

fn rank_strict_recheck_candidates(
    candidates: &[String],
    speed_ranking_scores: &SpeedRankingScores,
    positions: &HashMap<String, usize>,
) -> Vec<String> {
    let mut ranked = candidates.to_vec();
    ranked.sort_unstable_by(|a, b| {
        speed_ranking_scores
            .score(b)
            .total_cmp(&speed_ranking_scores.score(a))
            .then_with(|| {
                positions
                    .get(a)
                    .copied()
                    .unwrap_or(usize::MAX)
                    .cmp(&positions.get(b).copied().unwrap_or(usize::MAX))
            })
            .then_with(|| a.cmp(b))
    });
    ranked
}

#[allow(clippy::too_many_arguments)]
fn adaptive_discovery_batch_size(
    selection_limit: usize,
    publishable_selected: usize,
    stability_tested: usize,
    stability_passed: usize,
    transfer_tested: usize,
    transfer_passed: usize,
    stream_tested: usize,
    stream_passed: usize,
    available_candidates: usize,
) -> usize {
    if selection_limit == 0 || available_candidates == 0 {
        return 0;
    }

    let remaining = selection_limit.saturating_sub(publishable_selected);
    if remaining == 0 {
        return 0;
    }

    let stability_rate = if stability_tested < 16 {
        0.75
    } else {
        ((stability_passed as f64 + 2.0) / (stability_tested as f64 + 4.0)).clamp(0.50, 0.95)
    };
    let transfer_rate = if transfer_tested < 16 {
        0.80
    } else {
        ((transfer_passed as f64 + 2.0) / (transfer_tested as f64 + 4.0)).clamp(0.35, 0.95)
    };
    let stream_rate = if stream_tested < 16 {
        1.0
    } else {
        ((stream_passed as f64 + 2.0) / (stream_tested as f64 + 4.0)).clamp(0.50, 0.98)
    };

    let observed_funnel_rate = (stability_rate * transfer_rate * stream_rate).clamp(0.08, 0.95);
    let estimated =
        ((remaining as f64 / observed_funnel_rate) * DISCOVERY_SAFETY_FACTOR).ceil() as usize;

    estimated
        .clamp(DISCOVERY_BATCH_MIN, DISCOVERY_BATCH_MAX)
        .min(available_candidates)
}

fn adjust_discovery_batch_for_yield(
    suggested: usize,
    current_batch: usize,
    newly_selectable: usize,
    tested_candidates: usize,
    available_candidates: usize,
) -> usize {
    if available_candidates == 0 {
        return 0;
    }

    let suggested = suggested.clamp(1, DISCOVERY_BATCH_MAX);
    let low_yield =
        tested_candidates > 0 && newly_selectable.saturating_mul(100) < tested_candidates;
    if !low_yield {
        return suggested.min(available_candidates);
    }

    suggested
        .max(
            current_batch
                .saturating_mul(2)
                .min(DISCOVERY_BATCH_HARD_MAX),
        )
        .min(DISCOVERY_BATCH_HARD_MAX)
        .min(available_candidates)
}

fn family_key(config: &str) -> String {
    let cleaned = config.split('#').next().unwrap_or(config);
    let Ok(url) = Url::parse(cleaned) else {
        return cleaned.to_string();
    };
    let scheme = url.scheme().to_ascii_lowercase();

    if scheme == "vmess" {
        if let Some(payload) = cleaned.split_once("://").map(|(_, value)| value) {
            let mut padded = payload.to_string();
            while !padded.len().is_multiple_of(4) {
                padded.push('=');
            }
            for encoded in [payload, padded.as_str()] {
                for bytes in [
                    STANDARD.decode(encoded),
                    URL_SAFE.decode(encoded),
                    URL_SAFE_NO_PAD.decode(encoded),
                ]
                .into_iter()
                .flatten()
                {
                    if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
                        let fields = [
                            "id", "aid", "scy", "net", "tls", "sni", "host", "path", "type",
                        ];
                        let mut key = String::from("vmess|");
                        for field in fields {
                            if let Some(value) = value.get(field) {
                                key.push_str(field);
                                key.push('=');
                                key.push_str(&value.to_string());
                                key.push('|');
                            }
                        }
                        return key;
                    }
                }
            }
        }
    }

    let mut pairs = url
        .query_pairs()
        .map(|(key, value)| (key.to_ascii_lowercase(), value.into_owned()))
        .filter(|(key, _)| {
            !matches!(
                key.as_str(),
                "ps" | "name" | "remark" | "remarks" | "test_name" | "telegram"
            )
        })
        .collect::<Vec<_>>();
    pairs.sort_unstable();

    let mut key = format!(
        "{}|{}|{}",
        scheme,
        url.username(),
        url.password().unwrap_or("")
    );
    for (name, value) in pairs {
        key.push('|');
        key.push_str(&name);
        key.push('=');
        key.push_str(&value);
    }
    key
}

fn diversify_recheck_candidates(
    configs: &[String],
    limit: usize,
    max_family: usize,
) -> Vec<String> {
    let mut selected = Vec::new();
    let mut seen_endpoints = HashSet::new();
    let mut family_counts = HashMap::<String, usize>::new();

    for config in configs {
        if selected.len() >= limit {
            break;
        }

        let family = family_key(config);
        let family_available = family_counts.get(&family).copied().unwrap_or(0) < max_family;
        let endpoint_available = endpoint(config)
            .map(|ep| !seen_endpoints.contains(&ep))
            .unwrap_or(true);

        if !family_available || !endpoint_available {
            continue;
        }

        *family_counts.entry(family).or_default() += 1;
        if let Some(ep) = endpoint(config) {
            seen_endpoints.insert(ep);
        }
        selected.push(config.clone());
    }

    selected
}

fn normalize_light_config(config: &str) -> String {
    if !config
        .split_once("://")
        .map(|(scheme, _)| scheme.eq_ignore_ascii_case("trojan"))
        .unwrap_or(false)
    {
        return config.to_string();
    }

    let fragment_index = config.find('#').unwrap_or(config.len());
    let base = &config[..fragment_index];
    let fragment = &config[fragment_index..];

    let Ok(url) = Url::parse(base) else {
        return config.to_string();
    };

    if url
        .query_pairs()
        .any(|(key, value)| key.eq_ignore_ascii_case("security") && !value.trim().is_empty())
    {
        return config.to_string();
    }

    let query_parts = url
        .query()
        .unwrap_or("")
        .split('&')
        .filter(|part| !part.is_empty())
        .filter(|part| {
            let mut pairs = url::form_urlencoded::parse(part.as_bytes());
            !matches!(
                pairs.next(),
                Some((key, value))
                    if key.eq_ignore_ascii_case("security") && value.trim().is_empty()
            )
        })
        .collect::<Vec<_>>();

    let path = base.split_once('?').map(|(path, _)| path).unwrap_or(base);
    if query_parts.is_empty() {
        format!("{path}?security=tls{fragment}")
    } else {
        format!("{path}?{}&security=tls{fragment}", query_parts.join("&"))
    }
}

fn write_light_lines(output: &str, values: &[String]) -> Result<(), String> {
    let normalized = values
        .iter()
        .map(|config| normalize_light_config(config))
        .collect::<Vec<_>>();
    write_lines(output, &normalized)
}

#[allow(clippy::too_many_arguments)]
async fn validate_light_transfer_batch(
    xray: &str,
    singbox: &str,
    candidates: &[String],
    workers: usize,
    target: &str,
) -> Result<
    (
        HashMap<String, ProxyMetrics>,
        HashMap<String, CandidateValidationEvidence>,
    ),
    String,
> {
    let mut singbox_candidates = Vec::new();
    let mut xray_candidates = Vec::new();
    let mut fallback_candidates = Vec::new();

    for config in candidates {
        match light_backend(config) {
            LightBackend::SingBox => singbox_candidates.push(config.clone()),
            LightBackend::Xray => xray_candidates.push(config.clone()),
            LightBackend::Fallback => fallback_candidates.push(config.clone()),
        }
    }

    let targets = [target];
    let request_timeout = std::time::Duration::from_secs_f64(FINAL_TRANSFER_TIMEOUT_SECS);
    let max_idle_gap = std::time::Duration::from_secs(STREAM_CONTINUITY_MAX_IDLE_SECS);
    let transfer_workers = workers.clamp(1, STREAM_CONTINUITY_WORKERS);

    let mut singbox_validation_candidates = singbox_candidates;
    singbox_validation_candidates.extend(fallback_candidates.iter().cloned());

    let singbox_future = async {
        if singbox_validation_candidates.is_empty() {
            Ok(HashMap::new())
        } else {
            validate_singbox_target_pool_once_with_sustained_stream_detailed(
                singbox,
                &singbox_validation_candidates,
                &targets,
                transfer_workers,
                request_timeout,
                FINAL_TRANSFER_LATENCY_LIMIT_MS,
                STREAM_CONTINUITY_SEGMENTS,
                STREAM_CONTINUITY_SEGMENT_BYTES,
                max_idle_gap,
                1,
            )
            .await
        }
    };

    let xray_future = async {
        if xray_candidates.is_empty() {
            Ok(HashMap::new())
        } else {
            validate_xray_target_pool_once_with_sustained_stream_detailed(
                xray,
                &xray_candidates,
                &targets,
                transfer_workers,
                FINAL_TRANSFER_BATCH_SIZE,
                FINAL_TRANSFER_TIMEOUT_SECS,
                FINAL_TRANSFER_LATENCY_LIMIT_MS,
                STREAM_CONTINUITY_SEGMENTS,
                STREAM_CONTINUITY_SEGMENT_BYTES,
                max_idle_gap,
                1,
            )
            .await
        }
    };

    let (singbox_result, xray_result) = tokio::join!(singbox_future, xray_future);

    let singbox_evidence = match singbox_result {
        Ok(evidence) => evidence,
        Err(error) => {
            println!("[WARN] Sing-box sustained transfer failed for this batch; preserving Xray results: {error}");
            HashMap::new()
        }
    };

    let xray_evidence = match xray_result {
        Ok(evidence) => evidence,
        Err(error) => {
            println!("[WARN] Xray sustained transfer failed for this batch; preserving sing-box results: {error}");
            HashMap::new()
        }
    };

    let singbox_metadata = light_metadata_from_validation_evidence(&singbox_evidence);
    let mut xray_metadata = light_metadata_from_validation_evidence(&xray_evidence);
    let mut observation_evidence = HashMap::new();
    merge_light_validation_evidence(&mut observation_evidence, singbox_evidence)?;
    merge_light_validation_evidence(&mut observation_evidence, xray_evidence)?;

    let fallback_retry = fallback_candidates
        .into_iter()
        .filter(|config| !singbox_metadata.contains_key(config))
        .collect::<Vec<_>>();

    if !fallback_retry.is_empty() {
        match validate_xray_target_pool_once_with_sustained_stream_detailed(
            xray,
            &fallback_retry,
            &targets,
            transfer_workers,
            FINAL_TRANSFER_BATCH_SIZE,
            FINAL_TRANSFER_TIMEOUT_SECS,
            FINAL_TRANSFER_LATENCY_LIMIT_MS,
            STREAM_CONTINUITY_SEGMENTS,
            STREAM_CONTINUITY_SEGMENT_BYTES,
            max_idle_gap,
            1,
        )
        .await
        {
            Ok(fallback_xray) => {
                xray_metadata.extend(light_metadata_from_validation_evidence(&fallback_xray));
                merge_light_validation_evidence(&mut observation_evidence, fallback_xray)?;
            }
            Err(error) => println!(
                "[WARN] Xray sustained fallback failed for {} candidates: {error}",
                fallback_retry.len()
            ),
        }
    }

    Ok((
        singbox_qualified_metadata(xray_metadata, singbox_metadata),
        observation_evidence,
    ))
}

#[allow(clippy::too_many_arguments)]
async fn validate_light_transfer_stability_batch(
    xray: &str,
    singbox: &str,
    candidates: &[String],
    workers: usize,
) -> Result<
    (
        HashMap<String, ProxyMetrics>,
        HashMap<String, CandidateValidationEvidence>,
    ),
    String,
> {
    if candidates.is_empty() {
        return Ok((HashMap::new(), HashMap::new()));
    }

    let mut singbox_candidates = Vec::new();
    let mut xray_candidates = Vec::new();
    let mut fallback_candidates = Vec::new();

    for config in candidates {
        match light_backend(config) {
            LightBackend::SingBox => singbox_candidates.push(config.clone()),
            LightBackend::Xray => xray_candidates.push(config.clone()),
            LightBackend::Fallback => fallback_candidates.push(config.clone()),
        }
    }

    let request_timeout = std::time::Duration::from_secs_f64(FINAL_TRANSFER_TIMEOUT_SECS);

    let mut singbox_validation_candidates = singbox_candidates;
    singbox_validation_candidates.extend(fallback_candidates.iter().cloned());

    let singbox_future = async {
        if singbox_validation_candidates.is_empty() {
            Ok(HashMap::new())
        } else {
            validate_singbox_target_pool_once_with_minimum_body_detailed(
                singbox,
                &singbox_validation_candidates,
                LIGHT_TRANSFER_STABILITY_TARGETS,
                workers.clamp(1, 40),
                request_timeout,
                STABILITY_TRANSFER_MAX_LATENCY_MS,
                LIGHT_TRANSFER_STABILITY_BYTES,
                LIGHT_TRANSFER_MINIMUM_TARGETS,
            )
            .await
        }
    };

    let xray_future = async {
        if xray_candidates.is_empty() {
            Ok(HashMap::new())
        } else {
            validate_xray_target_pool_once_with_minimum_body_detailed(
                xray,
                &xray_candidates,
                LIGHT_TRANSFER_STABILITY_TARGETS,
                workers.max(1),
                STABILITY_TRANSFER_BATCH_SIZE,
                FINAL_TRANSFER_TIMEOUT_SECS,
                STABILITY_TRANSFER_MAX_LATENCY_MS,
                LIGHT_TRANSFER_STABILITY_BYTES,
                LIGHT_TRANSFER_MINIMUM_TARGETS,
            )
            .await
        }
    };

    let (singbox_result, xray_result) = tokio::join!(singbox_future, xray_future);
    let singbox_evidence = singbox_result?;
    let xray_evidence = xray_result?;
    let singbox_metadata = light_metadata_from_validation_evidence(&singbox_evidence);
    let mut xray_metadata = light_metadata_from_validation_evidence(&xray_evidence);
    let mut observation_evidence = HashMap::new();
    merge_light_validation_evidence(&mut observation_evidence, singbox_evidence)?;
    merge_light_validation_evidence(&mut observation_evidence, xray_evidence)?;

    let fallback_retry = fallback_candidates
        .into_iter()
        .filter(|config| !singbox_metadata.contains_key(config))
        .collect::<Vec<_>>();

    if !fallback_retry.is_empty() {
        let fallback_xray = validate_xray_target_pool_once_with_minimum_body_detailed(
            xray,
            &fallback_retry,
            LIGHT_TRANSFER_STABILITY_TARGETS,
            workers.max(1),
            STABILITY_TRANSFER_BATCH_SIZE,
            FINAL_TRANSFER_TIMEOUT_SECS,
            STABILITY_TRANSFER_MAX_LATENCY_MS,
            LIGHT_TRANSFER_STABILITY_BYTES,
            LIGHT_TRANSFER_MINIMUM_TARGETS,
        )
        .await?;
        xray_metadata.extend(light_metadata_from_validation_evidence(&fallback_xray));
        merge_light_validation_evidence(&mut observation_evidence, fallback_xray)?;
    }

    Ok((
        singbox_qualified_metadata(xray_metadata, singbox_metadata),
        observation_evidence,
    ))
}

const FINAL_TRANSFER_RATE_LIMIT_TOLERANCE_PERCENT: u64 = 25;
const FINAL_TRANSFER_RATE_LIMIT_SEVERE_PERCENT: u64 = 50;
const FINAL_TRANSFER_TARGET_MIN_TESTS: usize = 8;
const FINAL_TRANSFER_TARGET_RATE_LIMIT_PENALTY_PERCENT: u64 = 75;

#[derive(Clone, Copy, Debug, Default)]
struct TransferTargetState {
    tested: usize,
    passed: usize,
    rate_limits: u64,
    elapsed_secs: u64,
    batches: usize,
    last_batch_rate_limits: u64,
    consecutive_clean_batches: usize,
    quarantined: bool,
}

fn transfer_target_pass_rate(state: &TransferTargetState) -> f64 {
    if state.tested == 0 {
        0.0
    } else {
        state.passed as f64 / state.tested as f64
    }
}

fn transfer_target_score(state: &TransferTargetState) -> f64 {
    if state.batches == 0 {
        return 10.0;
    }

    let pass_rate = ((state.passed as f64 + 2.0) / (state.tested as f64 + 4.0)).clamp(0.05, 0.95);
    let rate_limit_rate = if state.tested == 0 {
        0.0
    } else {
        (state.rate_limits as f64 / state.tested as f64).clamp(0.0, 1.0)
    };
    let average_batch_secs = (state.elapsed_secs as f64 / state.batches.max(1) as f64).max(1.0);
    let speed_factor = 30.0 / (30.0 + average_batch_secs);

    pass_rate * speed_factor * (1.0 - rate_limit_rate.min(0.90))
}

fn should_quarantine_transfer_target(state: &TransferTargetState) -> bool {
    if state.tested < FINAL_TRANSFER_TARGET_MIN_TESTS || state.batches == 0 {
        return false;
    }

    let pass_rate = transfer_target_pass_rate(state);
    let rate_limit_percent = state
        .rate_limits
        .saturating_mul(100)
        .div_ceil(state.tested as u64);

    if pass_rate == 0.0 {
        return true;
    }

    if state.batches >= 2 && pass_rate < 0.15 {
        return true;
    }

    rate_limit_percent >= FINAL_TRANSFER_TARGET_RATE_LIMIT_PENALTY_PERCENT && pass_rate < 0.25
}

fn transfer_target_normalized_load(state: &TransferTargetState) -> f64 {
    let score = if state.batches == 0 {
        0.5
    } else {
        transfer_target_score(state).clamp(0.0, 1.0)
    };
    let weight = 0.75 + (score * 0.5);
    state.tested as f64 / weight
}

fn initial_transfer_target_states(
    quarantined_targets: &HashSet<String>,
) -> Vec<TransferTargetState> {
    proxyrift::validator::STRICT_THROUGHPUT_TARGETS
        .iter()
        .map(|target| TransferTargetState {
            quarantined: quarantined_targets.contains(*target),
            ..TransferTargetState::default()
        })
        .collect()
}

fn select_transfer_target(states: &[TransferTargetState]) -> Option<usize> {
    let eligible = states
        .iter()
        .enumerate()
        .filter(|(_, state)| !state.quarantined)
        .collect::<Vec<_>>();
    if eligible.is_empty() {
        return None;
    }

    let unprobed = eligible
        .iter()
        .copied()
        .filter(|(_, state)| state.batches == 0)
        .collect::<Vec<_>>();
    if !unprobed.is_empty() {
        return unprobed
            .into_iter()
            .min_by(|(left_index, left), (right_index, right)| {
                left.tested
                    .cmp(&right.tested)
                    .then_with(|| left_index.cmp(right_index))
            })
            .map(|(index, _)| index);
    }

    eligible
        .into_iter()
        .min_by(|(left_index, left), (right_index, right)| {
            transfer_target_normalized_load(left)
                .total_cmp(&transfer_target_normalized_load(right))
                .then_with(|| left.tested.cmp(&right.tested))
                .then_with(|| transfer_target_score(right).total_cmp(&transfer_target_score(left)))
                .then_with(|| left_index.cmp(right_index))
        })
        .map(|(index, _)| index)
}

fn update_transfer_target_state(
    state: &mut TransferTargetState,
    tested: usize,
    passed: usize,
    rate_limits: u64,
    elapsed_secs: u64,
) {
    state.tested = state.tested.saturating_add(tested);
    state.passed = state.passed.saturating_add(passed.min(tested));
    state.rate_limits = state.rate_limits.saturating_add(rate_limits);
    state.last_batch_rate_limits = rate_limits;
    state.consecutive_clean_batches = if rate_limits == 0 {
        state.consecutive_clean_batches.saturating_add(1)
    } else {
        0
    };
    state.elapsed_secs = state.elapsed_secs.saturating_add(elapsed_secs.max(1));
    state.batches = state.batches.saturating_add(1);
    state.quarantined = state.quarantined || should_quarantine_transfer_target(state);
}

fn adjust_transfer_workers(
    current: usize,
    rate_limits: u64,
    batch_size: usize,
    clean_batches: usize,
) -> (usize, usize) {
    let rate_limit_percent = if batch_size == 0 {
        0
    } else {
        rate_limits.saturating_mul(100).div_ceil(batch_size as u64)
    };

    if rate_limit_percent >= FINAL_TRANSFER_RATE_LIMIT_SEVERE_PERCENT {
        (current.saturating_sub(2).max(FINAL_TRANSFER_MIN_WORKERS), 0)
    } else if rate_limit_percent >= FINAL_TRANSFER_RATE_LIMIT_TOLERANCE_PERCENT {
        (current.saturating_sub(1).max(FINAL_TRANSFER_MIN_WORKERS), 0)
    } else if clean_batches.saturating_add(1) >= FINAL_TRANSFER_CLEAN_BATCHES_TO_RAMP {
        ((current + 1).min(FINAL_TRANSFER_WORKERS), 0)
    } else {
        (current, clean_batches.saturating_add(1))
    }
}

#[derive(Clone, Copy, Debug)]
struct TransferConcurrencyState {
    workers: usize,
    clean_batches: usize,
}

impl Default for TransferConcurrencyState {
    fn default() -> Self {
        Self {
            workers: FINAL_TRANSFER_INITIAL_WORKERS,
            clean_batches: 0,
        }
    }
}

impl TransferConcurrencyState {
    fn observe(&mut self, rate_limits: u64, batch_size: usize) -> (usize, usize) {
        let previous_workers = self.workers;
        let previous_clean_batches = self.clean_batches;
        (self.workers, self.clean_batches) =
            adjust_transfer_workers(self.workers, rate_limits, batch_size, self.clean_batches);
        (previous_workers, previous_clean_batches)
    }
}

const FINAL_TRANSFER_TARGET_PROBE_SIZE: usize = 8;
const FINAL_TRANSFER_TARGET_BACKOFF_SIZE: usize = 4;
const FINAL_TRANSFER_TARGET_MAX_BATCH_SIZE: usize = 12;

fn transfer_target_batch_limit(state: &TransferTargetState, requested: usize) -> usize {
    if state.batches == 0 {
        return requested.min(FINAL_TRANSFER_TARGET_PROBE_SIZE);
    }

    if state.last_batch_rate_limits > 0 {
        return requested.min(FINAL_TRANSFER_TARGET_BACKOFF_SIZE);
    }

    let adaptive_limit = match state.consecutive_clean_batches {
        0 => FINAL_TRANSFER_TARGET_PROBE_SIZE,
        1 => 10,
        _ => FINAL_TRANSFER_TARGET_MAX_BATCH_SIZE,
    };
    requested.min(adaptive_limit)
}

fn adaptive_stability_pool_target(
    selection_limit: usize,
    transfer_tested: usize,
    transfer_passed: usize,
) -> usize {
    let transfer_target =
        transfer_validation_target(selection_limit).min(STABILITY_TRANSFER_TEST_LIMIT);
    if transfer_target == 0 {
        return 0;
    }

    let observed_rate = if transfer_tested < 16 {
        STABILITY_TRANSFER_DEFAULT_PASS_RATE
    } else {
        ((transfer_passed as f64 + 2.0) / (transfer_tested as f64 + 4.0)).clamp(0.25, 0.95)
    };
    let estimated =
        ((transfer_target as f64 / observed_rate) * STABILITY_TARGET_SAFETY_FACTOR).ceil() as usize;

    estimated
        .max(selection_limit.saturating_add(STABILITY_TARGET_MIN_RESERVE))
        .min(STABILITY_TRANSFER_TEST_LIMIT)
}

fn adaptive_stability_target(
    selection_limit: usize,
    transfer_tested: usize,
    transfer_passed: usize,
    available_candidates: usize,
) -> usize {
    if available_candidates == 0 {
        return 0;
    }

    adaptive_stability_pool_target(selection_limit, transfer_tested, transfer_passed)
        .min(available_candidates.min(STABILITY_TRANSFER_TEST_LIMIT))
}

#[allow(clippy::too_many_arguments)]
async fn fill_transfer_stability_gate(
    xray: &str,
    singbox: &str,
    final_verified: &[String],
    final_metadata: &HashMap<String, ProxyMetrics>,
    mut stability_verified: HashMap<String, ProxyMetrics>,
    mut stability_tested: HashSet<String>,
    stability_observation_evidence: &mut HashMap<String, CandidateValidationEvidence>,
    stability_sender: tokio::sync::mpsc::UnboundedSender<Vec<String>>,
    transfer_done: Arc<AtomicBool>,
    global_positions: &HashMap<String, usize>,
    history: &HashMap<String, HistoryEntry>,
    selection_limit: usize,
    transfer_tested: Arc<AtomicUsize>,
    transfer_passed: Arc<AtomicUsize>,
    max_per_endpoint: usize,
    max_per_family: usize,
) -> Result<(usize, HashMap<String, ProxyMetrics>, HashSet<String>), String> {
    if !stability_verified.is_empty() {
        let initial = stability_verified.keys().cloned().collect::<Vec<_>>();
        if !initial.is_empty() {
            let _ = stability_sender.send(initial);
        }
    }

    loop {
        if transfer_done.load(Ordering::Relaxed) {
            break;
        }

        let stability_target = adaptive_stability_target(
            selection_limit,
            transfer_tested.load(Ordering::Relaxed),
            transfer_passed.load(Ordering::Relaxed),
            final_verified.len(),
        );

        let mut stable_ranked = stability_verified.keys().cloned().collect::<Vec<_>>();
        sort_ranked(
            &mut stable_ranked,
            &stability_verified,
            global_positions,
            history,
        );
        let stable_selected = select_verified_configs(
            &stable_ranked,
            stability_target,
            max_per_endpoint,
            max_per_family,
        );

        if stability_tested.len() >= STABILITY_TRANSFER_TEST_LIMIT {
            break;
        }

        let mut ranked = final_verified.to_vec();
        sort_ranked(&mut ranked, final_metadata, global_positions, history);

        let untested = ranked
            .into_iter()
            .filter(|config| !stability_tested.contains(config))
            .collect::<Vec<_>>();

        if untested.is_empty() {
            break;
        }

        let completion_mode = stable_selected.len() < stability_target
            && stable_selected
                .len()
                .saturating_add(STABILITY_COMPLETION_GRACE_REMAINING)
                >= stability_target;
        let remaining_budget = STABILITY_TRANSFER_TEST_LIMIT.saturating_sub(stability_tested.len());
        let batch_limit = if completion_mode {
            remaining_budget.clamp(1, STABILITY_COMPLETION_BATCH_SIZE)
        } else {
            remaining_budget.clamp(1, STABILITY_TRANSFER_BATCH_SIZE)
        };
        let batch = select_stability_test_batch(
            &untested,
            &stable_selected,
            batch_limit,
            STABILITY_TRANSFER_TEST_LIMIT,
            STABILITY_TEST_MAX_PER_ENDPOINT,
            STABILITY_TEST_MAX_PER_FAMILY,
        );

        if batch.is_empty() {
            break;
        }

        stability_tested.extend(batch.iter().cloned());

        if completion_mode {
            proxyrift::emit_log_if!(proxyrift::should_emit_compact_progress(stability_tested.len(), batch.len(), 1000, stable_selected.len() >= stability_target);
                "[INFO] [1 MiB] Completion mode | Stable: {} | Need: {} | Prioritizing {} highest-ranked untested candidates | Test caps: {}/{} endpoint/family | Tested: {}/{} | Pipeline: 10 MiB consuming concurrently",
                stable_selected.len(),
                stability_target.saturating_sub(stable_selected.len()),
                batch.len(),
                STABILITY_TEST_MAX_PER_ENDPOINT,
                STABILITY_TEST_MAX_PER_FAMILY,
                stability_tested.len(),
                STABILITY_TRANSFER_TEST_LIMIT
            );
        } else {
            proxyrift::emit_log_if!(proxyrift::should_emit_compact_progress(stability_tested.len(), batch.len(), 1000, stable_selected.len() >= stability_target);
                "[INFO] [1 MiB] Stable pool: {}/{} | Testing {} candidates | Test caps: {}/{} endpoint/family | Tested: {}/{} | Pipeline: 10 MiB consuming concurrently",
                stable_selected.len(),
                stability_target,
                batch.len(),
                STABILITY_TEST_MAX_PER_ENDPOINT,
                STABILITY_TEST_MAX_PER_FAMILY,
                stability_tested.len(),
                STABILITY_TRANSFER_TEST_LIMIT
            );
        }

        let batch_started = Instant::now();
        let (metadata, batch_evidence) = validate_light_transfer_stability_batch(
            xray,
            singbox,
            &batch,
            STABILITY_TRANSFER_WORKERS,
        )
        .await?;
        merge_light_validation_evidence(stability_observation_evidence, batch_evidence)?;
        let batch_elapsed_ms = batch_started.elapsed().as_millis();
        let batch_passed = metadata.len();
        let passed_configs = metadata.keys().cloned().collect::<Vec<_>>();
        stability_verified.extend(metadata);

        if !passed_configs.is_empty() {
            let _ = stability_sender.send(passed_configs);
        }

        proxyrift::emit_log_if!(proxyrift::should_emit_compact_progress(stability_tested.len(), batch.len(), 1000, stability_verified.len() >= stability_target);
            "[INFO] [1 MiB] {}/{} Passed the initial transfer probe | Batch: {}ms | Stable pool: {} | Transfer pipeline: active",
            batch_passed,
            batch.len(),
            batch_elapsed_ms,
            stability_verified.len()
        );
    }

    Ok((
        stability_verified.len(),
        stability_verified,
        stability_tested,
    ))
}

fn mirror_sustained_stream_results(
    transfer_tested: &HashSet<String>,
    transfer_verified: &HashMap<String, ProxyMetrics>,
    stream_tested: &mut HashSet<String>,
    stream_verified: &mut HashMap<String, ProxyMetrics>,
) -> usize {
    stream_tested.clone_from(transfer_tested);
    stream_verified.clone_from(transfer_verified);
    stream_verified.len()
}

#[allow(clippy::too_many_arguments)]
async fn run_transfer_gate_consumer(
    xray: &str,
    singbox: &str,
    mut stability_receiver: tokio::sync::mpsc::UnboundedReceiver<Vec<String>>,
    transfer_verified: &mut HashMap<String, ProxyMetrics>,
    transfer_tested: &mut HashSet<String>,
    stream_observation_evidence: &mut HashMap<String, CandidateValidationEvidence>,
    repeat_candidate_fingerprints: &HashSet<String>,
    recent_families: &HashSet<String>,
    publication_target_reached: Arc<AtomicBool>,
    selection_limit: usize,
    max_per_endpoint: usize,
    max_per_family: usize,
    transfer_tested_count: Arc<AtomicUsize>,
    transfer_passed_count: Arc<AtomicUsize>,
    transfer_done: Arc<AtomicBool>,
    quarantined_targets: Arc<Mutex<HashSet<String>>>,
) -> Result<usize, String> {
    let target_count = proxyrift::validator::STRICT_THROUGHPUT_TARGETS.len();
    let mut target_concurrency = vec![TransferConcurrencyState::default(); target_count];
    let previously_quarantined = quarantined_targets
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    let mut target_states = initial_transfer_target_states(&previously_quarantined);
    let mut target_tested_candidates =
        vec![HashSet::<String>::new(); proxyrift::validator::STRICT_THROUGHPUT_TARGETS.len()];
    let mut pending = VecDeque::<String>::new();
    let mut receiver_closed = false;
    loop {
        if transfer_done.load(Ordering::Relaxed)
            || publication_target_reached.load(Ordering::Relaxed)
        {
            transfer_done.store(true, Ordering::Relaxed);
            break;
        }
        let (selected, _) = select_current_publication(
            transfer_verified,
            repeat_candidate_fingerprints,
            recent_families,
            selection_limit,
            max_per_endpoint,
            max_per_family,
        );
        if selected.len() >= selection_limit {
            publication_target_reached.store(true, Ordering::Relaxed);
            transfer_done.store(true, Ordering::Relaxed);
            return Ok(selected.len());
        }
        let remaining = selection_limit.saturating_sub(selected.len());
        if pending.is_empty() {
            if receiver_closed {
                break;
            }

            match stability_receiver.recv().await {
                Some(batch) => pending.extend(batch),
                None => receiver_closed = true,
            }

            if receiver_closed && pending.is_empty() {
                continue;
            }
        }
        if publication_target_reached.load(Ordering::Relaxed) {
            transfer_done.store(true, Ordering::Relaxed);
            break;
        }
        let dynamic_test_limit = adaptive_transfer_test_limit(
            selection_limit,
            selected.len(),
            transfer_tested.len(),
            transfer_verified.len(),
            pending.len(),
        );

        if transfer_tested.len() >= dynamic_test_limit {
            if receiver_closed {
                break;
            }

            match stability_receiver.recv().await {
                Some(batch) => pending.extend(batch),
                None => receiver_closed = true,
            }
            continue;
        }

        let mut eligible_untested = Vec::new();
        while let Some(config) = pending.pop_front() {
            if transfer_tested.contains(&config) {
                continue;
            }

            if selection_additional_potential_count(
                &selected,
                std::slice::from_ref(&config),
                selection_limit,
                max_per_endpoint,
                max_per_family,
            ) > 0
            {
                eligible_untested.push(config);
            }
        }

        if eligible_untested.is_empty() {
            if receiver_closed {
                break;
            }

            continue;
        }

        let eligible_remaining = selection_additional_potential_count(
            &selected,
            &eligible_untested,
            selection_limit,
            max_per_endpoint,
            max_per_family,
        );
        if eligible_remaining == 0 {
            if receiver_closed {
                break;
            }
            continue;
        }

        for (index, state) in target_states.iter_mut().enumerate() {
            let target = proxyrift::validator::STRICT_THROUGHPUT_TARGETS[index];
            if target_is_rate_limited(target) {
                state.quarantined = true;
            }
        }
        {
            let mut run_quarantine = quarantined_targets
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for (index, state) in target_states.iter().enumerate() {
                if state.quarantined {
                    run_quarantine
                        .insert(proxyrift::validator::STRICT_THROUGHPUT_TARGETS[index].to_string());
                }
            }
        }

        let mut rank_states = target_states.clone();
        let mut target_order = Vec::with_capacity(target_states.len());
        while let Some(target_index) = select_transfer_target(&rank_states) {
            target_order.push(target_index);
            rank_states[target_index].quarantined = true;
        }
        if target_order.is_empty() {
            println!(
                "[WARN] [9 MiB sustained] All download hosts are cooling down or quarantined | Tested: {} | Passed: {} | Preserving only quality-verified candidates",
                transfer_tested.len(),
                transfer_verified.len()
            );
            transfer_done.store(true, Ordering::Relaxed);
            break;
        }

        let mut wave_budget = dynamic_test_limit
            .saturating_sub(transfer_tested.len())
            .min(FINAL_TRANSFER_BATCH_SIZE);
        let wave_target_count = target_order
            .len()
            .min(eligible_untested.len())
            .min(wave_budget);
        let mut targets_left = wave_target_count;
        let mut remaining_candidates = eligible_untested;
        let mut wave_batches: Vec<(usize, &'static str, Vec<String>, TransferTargetState, usize)> =
            Vec::with_capacity(wave_target_count);

        for target_index in target_order.into_iter().take(wave_target_count) {
            if wave_budget == 0 || remaining_candidates.is_empty() {
                break;
            }

            let fair_share = wave_budget.div_ceil(targets_left.max(1));
            targets_left = targets_left.saturating_sub(1);

            let target = proxyrift::validator::STRICT_THROUGHPUT_TARGETS[target_index];
            let target_state_before = target_states[target_index];
            let worker_share =
                (FINAL_TRANSFER_WORKERS / wave_target_count.max(1)).max(FINAL_TRANSFER_MIN_WORKERS);
            let transfer_workers = target_concurrency[target_index]
                .workers
                .min(worker_share)
                .max(FINAL_TRANSFER_MIN_WORKERS);
            let queue_window = transfer_workers
                .saturating_mul(FINAL_TRANSFER_QUEUE_MULTIPLIER)
                .max(8);
            let requested_batch_limit = fair_share
                .min(FINAL_TRANSFER_BATCH_SIZE)
                .min(queue_window)
                .min(remaining_candidates.len());
            let batch_limit =
                transfer_target_batch_limit(&target_state_before, requested_batch_limit);

            let batch = diversify_recheck_candidates(&remaining_candidates, batch_limit, 1);
            if batch.is_empty() {
                continue;
            }
            let batch_set = batch.iter().cloned().collect::<HashSet<_>>();
            remaining_candidates.retain(|config| !batch_set.contains(config));
            wave_budget = wave_budget.saturating_sub(batch.len());

            transfer_tested.extend(batch.iter().cloned());
            target_tested_candidates[target_index].extend(batch.iter().cloned());
            wave_batches.push((
                target_index,
                target,
                batch,
                target_state_before,
                transfer_workers,
            ));
        }

        pending.extend(remaining_candidates);
        if wave_batches.is_empty() {
            if receiver_closed {
                break;
            }
            continue;
        }

        if proxyrift::compact_logs_enabled() {
            let wave_candidate_count = wave_batches
                .iter()
                .map(|(_, _, batch, _, _)| batch.len())
                .sum::<usize>();
            let wave_targets = wave_batches
                .iter()
                .map(|(_, target, _, _, _)| target.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            proxyrift::emit_log_if!(
                proxyrift::should_emit_compact_progress(
                    transfer_tested.len(),
                    wave_candidate_count,
                    1000,
                    transfer_tested.len() >= dynamic_test_limit
                );
                "[INFO] [9 MiB sustained] Testing {wave_candidate_count} candidates across {} target batches | Remaining slots: {remaining} | Adaptive max tests: {dynamic_test_limit} | Targets: {wave_targets}",
                wave_batches.len()
            );
        } else {
            for (_, target, batch, target_state_before, _) in &wave_batches {
                println!(
                    "[INFO] [9 MiB sustained] Testing {} candidates | Target: {} | Score: {:.3} | Quarantined: {} | Remaining slots: {} | Adaptive max tests: {}",
                    batch.len(),
                    target,
                    transfer_target_score(target_state_before),
                    target_state_before.quarantined,
                    remaining,
                    dynamic_test_limit
                );
            }
        }

        let results = futures::future::join_all(wave_batches.into_iter().map(
            |(target_index, target, batch, target_state_before, transfer_workers)| async move {
                let rate_limits_before = target_rate_limit_events(target);
                let batch_started = Instant::now();
                let result =
                    validate_light_transfer_batch(xray, singbox, &batch, transfer_workers, target)
                        .await;
                let batch_elapsed = batch_started.elapsed();
                let rate_limits = target_rate_limit_events(target)
                    .saturating_sub(rate_limits_before)
                    .min(batch.len() as u64);
                (
                    target_index,
                    target,
                    batch,
                    target_state_before,
                    transfer_workers,
                    batch_elapsed,
                    rate_limits,
                    result,
                )
            },
        ))
        .await;

        let mut fatal_error = None;
        let mut reached_publication_count = None;
        for (
            target_index,
            target,
            batch,
            target_state_before,
            _transfer_workers,
            batch_elapsed,
            rate_limits,
            result,
        ) in results
        {
            let (metadata, batch_evidence) = match result {
                Ok(result) => result,
                Err(error) => {
                    if fatal_error.is_none() {
                        fatal_error = Some(error);
                    }
                    continue;
                }
            };

            merge_light_validation_evidence(stream_observation_evidence, batch_evidence)?;
            let batch_passed = metadata.len();
            transfer_verified.extend(metadata);
            transfer_tested_count.store(transfer_tested.len(), Ordering::Relaxed);
            transfer_passed_count.store(transfer_verified.len(), Ordering::Relaxed);

            update_transfer_target_state(
                &mut target_states[target_index],
                batch.len(),
                batch_passed,
                rate_limits,
                batch_elapsed.as_secs(),
            );
            if target_is_rate_limited(target) {
                target_states[target_index].quarantined = true;
            }
            if target_states[target_index].quarantined && !target_state_before.quarantined {
                quarantined_targets
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .insert(target.to_string());
                let alternative_target_available = target_states
                    .iter()
                    .enumerate()
                    .any(|(index, state)| index != target_index && !state.quarantined);

                println!(
                    "[WARN] [9 MiB sustained] Quarantining target for this run | Target: {} | Tested: {} | Passed: {} | Pass rate: {:.1}% | Rate limits: {}",
                    target,
                    target_states[target_index].tested,
                    target_states[target_index].passed,
                    transfer_target_pass_rate(&target_states[target_index]) * 100.0,
                    target_states[target_index].rate_limits
                );

                if alternative_target_available {
                    let mut requeued = 0usize;
                    for config in &target_tested_candidates[target_index] {
                        if !transfer_verified.contains_key(config) && transfer_tested.remove(config)
                        {
                            if !pending.iter().any(|queued| queued == config) {
                                pending.push_back(config.clone());
                            }
                            requeued += 1;
                        }
                    }

                    if requeued > 0 {
                        println!(
                            "[INFO] [9 MiB sustained] Requeued {} failed candidates after target quarantine | Target: {}",
                            requeued, target
                        );
                    }
                } else {
                    println!(
                        "[WARN] [9 MiB sustained] All transfer targets are quarantined | Keeping failed candidates closed to avoid retry loop"
                    );
                }
            }

            transfer_tested_count.store(transfer_tested.len(), Ordering::Relaxed);
            transfer_passed_count.store(transfer_verified.len(), Ordering::Relaxed);

            let (previous_workers, previous_clean_batches) =
                target_concurrency[target_index].observe(rate_limits, batch.len());
            if rate_limits > 0 {
                let rate_limit_percent = if batch.is_empty() {
                    0
                } else {
                    rate_limits.saturating_mul(100).div_ceil(batch.len() as u64)
                };

                if target_concurrency[target_index].workers < previous_workers {
                    println!(
                        "[WARN] Light transfer: {} rate-limit responses ({rate_limit_percent}%) at {} | Reducing workers {} -> {}",
                        rate_limits,
                        target,
                        previous_workers,
                        target_concurrency[target_index].workers
                    );
                } else {
                    proxyrift::emit_log_if!(
                        !proxyrift::compact_logs_enabled();
                        "[WARN] Light transfer: {} rate-limit responses ({rate_limit_percent}%) at {} | Within tolerance, keeping workers at {}",
                        rate_limits,
                        target,
                        previous_workers
                    );
                }
            } else if target_concurrency[target_index].workers > previous_workers {
                proxyrift::emit_log_if!(
                    !proxyrift::compact_logs_enabled();
                    "[INFO] Light transfer: {} clean batches; increasing workers {} -> {}",
                    previous_clean_batches + 1,
                    previous_workers,
                    target_concurrency[target_index].workers
                );
            }

            let publishable_count = select_current_publication(
                transfer_verified,
                repeat_candidate_fingerprints,
                recent_families,
                selection_limit,
                max_per_endpoint,
                max_per_family,
            )
            .0
            .len();
            proxyrift::emit_log_if!(
                proxyrift::should_emit_compact_progress(
                    transfer_tested.len(),
                    batch.len(),
                    1000,
                    publishable_count >= selection_limit || (receiver_closed && pending.is_empty())
                );
                "[INFO] [9 MiB sustained] {}/{} Passed in {}ms | Total passed: {} | Publication-ready: {}/{} | Remaining: {}",
                batch_passed,
                batch.len(),
                batch_elapsed.as_millis(),
                transfer_verified.len(),
                publishable_count,
                selection_limit,
                selection_limit.saturating_sub(publishable_count),
            );
            if publishable_count >= selection_limit {
                reached_publication_count = Some(publishable_count);
            }
        }

        if let Some(error) = fatal_error {
            transfer_done.store(true, Ordering::Relaxed);
            return Err(error);
        }
        if let Some(publishable_count) = reached_publication_count {
            proxyrift::emit_log_if!(
                !proxyrift::compact_logs_enabled();
                "[INFO] [Light] Publication target reached ({publishable_count}/{selection_limit}); stopping further transfer validation"
            );
            publication_target_reached.store(true, Ordering::Relaxed);
            transfer_done.store(true, Ordering::Relaxed);
            return Ok(publishable_count);
        }
    }

    transfer_done.store(true, Ordering::Relaxed);
    Ok(select_current_publication(
        transfer_verified,
        repeat_candidate_fingerprints,
        recent_families,
        selection_limit,
        max_per_endpoint,
        max_per_family,
    )
    .0
    .len())
}

struct TransferGateSnapshot {
    stability_verified: HashMap<String, ProxyMetrics>,
    stability_tested: HashSet<String>,
    stability_observation_evidence: HashMap<String, CandidateValidationEvidence>,
    stream_observation_evidence: HashMap<String, CandidateValidationEvidence>,
    transfer_verified: HashMap<String, ProxyMetrics>,
    transfer_tested: HashSet<String>,
}

struct TransferGateRequest {
    xray: String,
    singbox: String,
    final_verified: Vec<String>,
    final_metadata: HashMap<String, ProxyMetrics>,
    stability_verified: HashMap<String, ProxyMetrics>,
    stability_tested: HashSet<String>,
    stability_observation_evidence: HashMap<String, CandidateValidationEvidence>,
    stream_observation_evidence: HashMap<String, CandidateValidationEvidence>,
    transfer_verified: HashMap<String, ProxyMetrics>,
    transfer_tested: HashSet<String>,
    global_positions: HashMap<String, usize>,
    history: HashMap<String, HistoryEntry>,
    repeat_candidate_fingerprints: HashSet<String>,
    recent_families: HashSet<String>,
    publication_target_reached: Arc<AtomicBool>,
    quarantined_targets: Arc<Mutex<HashSet<String>>>,
    selection_limit: usize,
    max_per_endpoint: usize,
    max_per_family: usize,
}

type TransferGateTask = tokio::task::JoinHandle<Result<TransferGateSnapshot, String>>;

fn spawn_transfer_gate(request: TransferGateRequest) -> TransferGateTask {
    tokio::spawn(async move {
        let mut stability_verified = request.stability_verified;
        let mut stability_tested = request.stability_tested;
        let mut stability_observation_evidence = request.stability_observation_evidence;
        let mut stream_observation_evidence = request.stream_observation_evidence;
        let mut transfer_verified = request.transfer_verified;
        let mut transfer_tested = request.transfer_tested;

        let _ = fill_transfer_gate(
            &request.xray,
            &request.singbox,
            &request.final_verified,
            &request.final_metadata,
            &mut stability_verified,
            &mut stability_tested,
            &mut stability_observation_evidence,
            &mut stream_observation_evidence,
            &mut transfer_verified,
            &mut transfer_tested,
            &request.global_positions,
            &request.history,
            &request.repeat_candidate_fingerprints,
            &request.recent_families,
            request.publication_target_reached.clone(),
            request.quarantined_targets.clone(),
            request.selection_limit,
            request.max_per_endpoint,
            request.max_per_family,
        )
        .await?;

        Ok(TransferGateSnapshot {
            stability_verified,
            stability_tested,
            stability_observation_evidence,
            stream_observation_evidence,
            transfer_verified,
            transfer_tested,
        })
    })
}

fn apply_transfer_gate_snapshot(
    snapshot: TransferGateSnapshot,
    stability_verified: &mut HashMap<String, ProxyMetrics>,
    stability_tested: &mut HashSet<String>,
    stability_observation_evidence: &mut HashMap<String, CandidateValidationEvidence>,
    stream_observation_evidence: &mut HashMap<String, CandidateValidationEvidence>,
    transfer_verified: &mut HashMap<String, ProxyMetrics>,
    transfer_tested: &mut HashSet<String>,
) {
    *stability_verified = snapshot.stability_verified;
    *stability_tested = snapshot.stability_tested;
    *stability_observation_evidence = snapshot.stability_observation_evidence;
    *stream_observation_evidence = snapshot.stream_observation_evidence;
    *transfer_verified = snapshot.transfer_verified;
    *transfer_tested = snapshot.transfer_tested;
}

#[allow(clippy::too_many_arguments)]
async fn fill_transfer_gate(
    xray: &str,
    singbox: &str,
    final_verified: &[String],
    final_metadata: &HashMap<String, ProxyMetrics>,
    stability_verified: &mut HashMap<String, ProxyMetrics>,
    stability_tested: &mut HashSet<String>,
    stability_observation_evidence: &mut HashMap<String, CandidateValidationEvidence>,
    stream_observation_evidence: &mut HashMap<String, CandidateValidationEvidence>,
    transfer_verified: &mut HashMap<String, ProxyMetrics>,
    transfer_tested: &mut HashSet<String>,
    global_positions: &HashMap<String, usize>,
    history: &HashMap<String, HistoryEntry>,
    repeat_candidate_fingerprints: &HashSet<String>,
    recent_families: &HashSet<String>,
    publication_target_reached: Arc<AtomicBool>,
    quarantined_targets: Arc<Mutex<HashSet<String>>>,
    selection_limit: usize,
    max_per_endpoint: usize,
    max_per_family: usize,
) -> Result<usize, String> {
    let existing_selected = select_current_publication(
        transfer_verified,
        repeat_candidate_fingerprints,
        recent_families,
        selection_limit,
        max_per_endpoint,
        max_per_family,
    );
    if existing_selected.0.len() >= selection_limit {
        publication_target_reached.store(true, Ordering::Relaxed);
        return Ok(existing_selected.0.len());
    }

    let transfer_done = Arc::new(AtomicBool::new(false));
    let transfer_tested_count = Arc::new(AtomicUsize::new(transfer_tested.len()));
    let transfer_passed_count = Arc::new(AtomicUsize::new(transfer_verified.len()));
    let (stability_sender, stability_receiver) = tokio::sync::mpsc::unbounded_channel();

    let stability_future = fill_transfer_stability_gate(
        xray,
        singbox,
        final_verified,
        final_metadata,
        std::mem::take(stability_verified),
        std::mem::take(stability_tested),
        stability_observation_evidence,
        stability_sender,
        transfer_done.clone(),
        global_positions,
        history,
        selection_limit,
        transfer_tested_count.clone(),
        transfer_passed_count.clone(),
        max_per_endpoint,
        max_per_family,
    );

    let mut transfer_verified_state = std::mem::take(transfer_verified);
    let mut transfer_tested_state = std::mem::take(transfer_tested);
    let transfer_future = run_transfer_gate_consumer(
        xray,
        singbox,
        stability_receiver,
        &mut transfer_verified_state,
        &mut transfer_tested_state,
        stream_observation_evidence,
        repeat_candidate_fingerprints,
        recent_families,
        publication_target_reached.clone(),
        selection_limit,
        max_per_endpoint,
        max_per_family,
        transfer_tested_count,
        transfer_passed_count,
        transfer_done.clone(),
        quarantined_targets.clone(),
    );

    let (stability_result, transfer_result) = tokio::join!(stability_future, transfer_future);

    let (_, completed_stability_verified, completed_stability_tested) = stability_result?;
    *stability_verified = completed_stability_verified;
    *stability_tested = completed_stability_tested;

    let transfer_selected = transfer_result?;
    *transfer_verified = transfer_verified_state;
    *transfer_tested = transfer_tested_state;

    Ok(transfer_selected)
}

#[allow(clippy::too_many_arguments)]
fn try_add_verified_config(
    config: &String,
    selected: &mut Vec<String>,
    selected_set: &mut HashSet<String>,
    endpoint_counts: &mut HashMap<(String, u16), usize>,
    family_counts: &mut HashMap<String, usize>,
    limit: usize,
    max_per_endpoint: usize,
    max_per_family: usize,
) -> bool {
    if selected.len() >= limit || !selected_set.insert(config.clone()) {
        return false;
    }

    let family = family_key(config);
    if family_counts.get(&family).copied().unwrap_or(0) >= max_per_family {
        selected_set.remove(config);
        return false;
    }

    if let Some(ep) = endpoint(config) {
        if endpoint_counts.get(&ep).copied().unwrap_or(0) >= max_per_endpoint {
            selected_set.remove(config);
            return false;
        }
        *endpoint_counts.entry(ep).or_default() += 1;
    }

    *family_counts.entry(family).or_default() += 1;
    selected.push(config.clone());
    true
}

fn select_verified_configs_with_freshness_quota(
    configs: &[String],
    recent_families: &HashSet<String>,
    limit: usize,
    max_per_endpoint: usize,
    max_per_family: usize,
) -> (Vec<String>, usize) {
    if limit == 0 || configs.is_empty() {
        return (Vec::new(), 0);
    }

    let fresh_target = limit
        .saturating_mul(FRESH_FAMILY_TARGET_PERCENT)
        .div_ceil(100)
        .min(limit);
    let mut endpoint_counts = HashMap::<(String, u16), usize>::new();
    let mut family_counts = HashMap::<String, usize>::new();
    let mut selected = Vec::with_capacity(limit.min(configs.len()));
    let mut selected_set = HashSet::new();

    for config in configs {
        if selected.len() >= fresh_target {
            break;
        }
        if recent_families.contains(&family_key(config)) {
            continue;
        }
        let _ = try_add_verified_config(
            config,
            &mut selected,
            &mut selected_set,
            &mut endpoint_counts,
            &mut family_counts,
            fresh_target,
            max_per_endpoint,
            max_per_family,
        );
    }

    for config in configs {
        if selected.len() >= limit {
            break;
        }
        let _ = try_add_verified_config(
            config,
            &mut selected,
            &mut selected_set,
            &mut endpoint_counts,
            &mut family_counts,
            limit,
            max_per_endpoint,
            max_per_family,
        );
    }

    let fresh_selected = selected
        .iter()
        .filter(|config| !recent_families.contains(&family_key(config)))
        .count();

    (selected, fresh_selected)
}

fn select_verified_configs_with_repeat_cap(
    configs: &[String],
    repeat_fingerprints: &HashSet<String>,
    recent_families: &HashSet<String>,
    limit: usize,
    max_per_endpoint: usize,
    max_per_family: usize,
) -> (Vec<String>, usize) {
    let fresh = configs
        .iter()
        .filter(|config| !repeat_fingerprints.contains(&history_fingerprint(config)))
        .cloned()
        .collect::<Vec<_>>();
    let repeated = configs
        .iter()
        .filter(|config| repeat_fingerprints.contains(&history_fingerprint(config)))
        .cloned()
        .collect::<Vec<_>>();

    let mut selected = select_verified_configs_with_freshness_quota(
        &fresh,
        recent_families,
        limit,
        max_per_endpoint,
        max_per_family,
    )
    .0;
    let selected_fresh = selected.len();
    if selected.len() >= limit || limit == 0 {
        return (selected, selected_fresh);
    }

    let repeat_limit = selected_fresh.saturating_mul(REVALIDATED_CANDIDATE_PERCENT)
        / (100 - REVALIDATED_CANDIDATE_PERCENT);
    let mut endpoint_counts = HashMap::<(String, u16), usize>::new();
    let mut family_counts = HashMap::<String, usize>::new();
    for config in &selected {
        if let Some(endpoint) = endpoint(config) {
            *endpoint_counts.entry(endpoint).or_insert(0) += 1;
        }
        *family_counts.entry(family_key(config)).or_insert(0) += 1;
    }

    let mut selected_repeats = 0usize;
    for config in repeated {
        if selected.len() >= limit || selected_repeats >= repeat_limit {
            break;
        }
        let endpoint = endpoint(&config);
        if endpoint
            .as_ref()
            .is_some_and(|key| endpoint_counts.get(key).copied().unwrap_or(0) >= max_per_endpoint)
        {
            continue;
        }
        let family = family_key(&config);
        if family_counts.get(&family).copied().unwrap_or(0) >= max_per_family {
            continue;
        }
        if let Some(endpoint) = endpoint {
            *endpoint_counts.entry(endpoint).or_insert(0) += 1;
        }
        *family_counts.entry(family).or_insert(0) += 1;
        selected.push(config);
        selected_repeats += 1;
    }

    (selected, selected_fresh)
}

fn select_current_publication(
    stream_verified: &HashMap<String, ProxyMetrics>,
    repeat_fingerprints: &HashSet<String>,
    recent_families: &HashSet<String>,
    limit: usize,
    max_per_endpoint: usize,
    max_per_family: usize,
) -> (Vec<String>, usize) {
    if limit == 0 || stream_verified.is_empty() {
        return (Vec::new(), 0);
    }
    let mut ranked = stream_verified.keys().cloned().collect::<Vec<_>>();
    sort_by_measured_stream_speed(&mut ranked, stream_verified);
    select_verified_configs_with_repeat_cap(
        &ranked,
        repeat_fingerprints,
        recent_families,
        limit,
        max_per_endpoint,
        max_per_family,
    )
}

fn split_new_and_expired_published_candidates(
    selected: &[String],
    not_recently_revalidated: usize,
    history: &HashMap<String, HistoryEntry>,
    historical_cohorts: &[Vec<String>],
) -> (usize, usize) {
    let previously_known = history
        .keys()
        .cloned()
        .chain(
            historical_cohorts
                .iter()
                .flatten()
                .map(|config| history_fingerprint(config)),
        )
        .collect::<HashSet<_>>();
    let new_candidates = selected
        .iter()
        .filter(|config| !previously_known.contains(&history_fingerprint(config)))
        .count()
        .min(not_recently_revalidated);
    let expired_candidates = not_recently_revalidated.saturating_sub(new_candidates);
    (new_candidates, expired_candidates)
}

fn select_verified_configs(
    configs: &[String],
    limit: usize,
    max_per_endpoint: usize,
    max_per_family: usize,
) -> Vec<String> {
    let mut endpoint_counts = HashMap::<(String, u16), usize>::new();
    let mut family_counts = HashMap::<String, usize>::new();
    let mut result = Vec::with_capacity(limit.min(configs.len()));

    for config in configs {
        if result.len() >= limit {
            break;
        }

        if let Some(endpoint) = endpoint(config) {
            if endpoint_counts.get(&endpoint).copied().unwrap_or(0) >= max_per_endpoint {
                continue;
            }

            let family = family_key(config);
            if family_counts.get(&family).copied().unwrap_or(0) >= max_per_family {
                continue;
            }

            *endpoint_counts.entry(endpoint).or_insert(0) += 1;
            *family_counts.entry(family).or_insert(0) += 1;
            result.push(config.clone());
        } else {
            let family = family_key(config);
            if family_counts.get(&family).copied().unwrap_or(0) >= max_per_family {
                continue;
            }

            *family_counts.entry(family).or_insert(0) += 1;
            result.push(config.clone());
        }
    }

    result
}

fn stage_selectable_count(
    metadata: &HashMap<String, ProxyMetrics>,
    global_positions: &HashMap<String, usize>,
    history: &HashMap<String, HistoryEntry>,
    selection_limit: usize,
    max_per_endpoint: usize,
    max_per_family: usize,
) -> usize {
    let mut ranked = metadata.keys().cloned().collect::<Vec<_>>();
    sort_ranked(&mut ranked, metadata, global_positions, history);
    select_verified_configs(&ranked, selection_limit, max_per_endpoint, max_per_family).len()
}

#[cfg(test)]
fn stream_selection_count(
    stream_verified: &HashMap<String, ProxyMetrics>,
    recent_families: &HashSet<String>,
    global_positions: &HashMap<String, usize>,
    history: &HashMap<String, HistoryEntry>,
    selection_limit: usize,
    max_per_endpoint: usize,
    max_per_family: usize,
) -> usize {
    if selection_limit == 0 || stream_verified.is_empty() {
        return 0;
    }

    let mut ranked = stream_verified.keys().cloned().collect::<Vec<_>>();
    sort_ranked(&mut ranked, stream_verified, global_positions, history);
    select_verified_configs_with_freshness_quota(
        &ranked,
        recent_families,
        selection_limit,
        max_per_endpoint,
        max_per_family,
    )
    .0
    .len()
}

#[derive(Clone, Copy, Debug)]
struct PrecheckSettings {
    workers: usize,
    batch_size: usize,
    timeout_seconds: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LightBackend {
    SingBox,
    Xray,
    Fallback,
}

fn query_value(url: &Url, names: &[&str]) -> String {
    url.query_pairs()
        .find(|(key, value)| {
            names.iter().any(|name| key.eq_ignore_ascii_case(name)) && !value.is_empty()
        })
        .map(|(_, value)| value.into_owned())
        .unwrap_or_default()
}

fn has_query_key(url: &Url, names: &[&str]) -> bool {
    url.query_pairs()
        .any(|(key, _)| names.iter().any(|name| key.eq_ignore_ascii_case(name)))
}

fn value_boolish(value: &Value) -> bool {
    match value {
        Value::Bool(value) => *value,
        Value::Number(value) => value.as_u64().unwrap_or(0) != 0,
        Value::String(value) => matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        ),
        _ => false,
    }
}

fn has_disabled_tls_verification(config: &str) -> bool {
    let cleaned = config.split('#').next().unwrap_or(config);
    let Ok(url) = Url::parse(cleaned) else {
        return true;
    };

    let scheme = url.scheme().to_ascii_lowercase();

    if scheme == "vmess" {
        let Some(encoded) = cleaned.split_once("://").map(|(_, rest)| rest) else {
            return true;
        };
        let payload = encoded.trim();
        let mut padded = payload.to_string();
        while !padded.len().is_multiple_of(4) {
            padded.push('=');
        }

        for candidate in [payload, padded.as_str()] {
            for bytes in [
                STANDARD.decode(candidate),
                URL_SAFE.decode(candidate),
                URL_SAFE_NO_PAD.decode(candidate),
            ]
            .into_iter()
            .flatten()
            {
                if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
                    let tls_enabled = match value.get("tls") {
                        Some(Value::Bool(value)) => *value,
                        Some(Value::Number(value)) => value.as_u64().unwrap_or(0) != 0,
                        Some(Value::String(value)) => !matches!(
                            value.trim().to_ascii_lowercase().as_str(),
                            "" | "0" | "false" | "none" | "off"
                        ),
                        _ => false,
                    };
                    let insecure = value.get("allowInsecure").is_some_and(value_boolish);
                    if tls_enabled && insecure {
                        return true;
                    }
                }
            }
        }

        return false;
    }

    url.query_pairs().any(|(key, value)| {
        matches!(
            key.to_ascii_lowercase().as_str(),
            "insecure" | "allowinsecure"
        ) && matches!(
            value.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

fn light_backend(config: &str) -> LightBackend {
    match backend_for_config(config) {
        "xray" => LightBackend::Xray,
        "fallback" => LightBackend::Fallback,
        _ => LightBackend::SingBox,
    }
}

fn vmess_payload(config: &str) -> Option<Value> {
    let encoded = config.split_once("://").map(|(_, rest)| rest)?;
    let payload = encoded.split('#').next().unwrap_or("").trim();
    let mut padded = payload.to_string();
    while !padded.len().is_multiple_of(4) {
        padded.push('=');
    }

    for candidate in [payload, padded.as_str()] {
        for bytes in [
            STANDARD.decode(candidate),
            URL_SAFE.decode(candidate),
            URL_SAFE_NO_PAD.decode(candidate),
        ]
        .into_iter()
        .flatten()
        {
            if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
                return Some(value);
            }
        }
    }

    None
}

fn json_u64(value: Option<&Value>) -> u64 {
    match value {
        Some(Value::Number(number)) => number.as_u64().unwrap_or(0),
        Some(Value::String(string)) => string.trim().parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn training_number(value: f64) -> Value {
    serde_json::Number::from_f64(value)
        .map(Value::Number)
        .unwrap_or(Value::Null)
}

fn light_training_features(
    config: &str,
    early_metadata: Option<&ProxyMetrics>,
    history_rate: f64,
    history_checks: u64,
) -> BTreeMap<String, Value> {
    let cleaned = config.split('#').next().unwrap_or(config);
    let url = Url::parse(cleaned).ok();
    let protocol = url
        .as_ref()
        .map(|value| value.scheme().to_ascii_lowercase())
        .unwrap_or_else(|| "unknown".to_string());
    let vmess = if protocol == "vmess" {
        vmess_payload(config)
    } else {
        None
    };

    let transport = if let Some(payload) = vmess.as_ref() {
        payload
            .get("net")
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase)
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "vmess-default".to_string())
    } else {
        url.as_ref()
            .map(|value| query_value(value, &["type", "network"]).to_ascii_lowercase())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "default".to_string())
    };

    let security = if let Some(payload) = vmess.as_ref() {
        let tls_enabled = match payload.get("tls") {
            Some(Value::String(value)) => matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "tls" | "1" | "true" | "yes" | "on"
            ),
            Some(value) => value_boolish(value),
            None => false,
        };
        if tls_enabled {
            "tls".to_string()
        } else {
            "none".to_string()
        }
    } else {
        url.as_ref()
            .map(|value| query_value(value, &["security"]).to_ascii_lowercase())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "default".to_string())
    };

    let port = if let Some(payload) = vmess.as_ref() {
        json_u64(payload.get("port"))
    } else {
        url.as_ref().and_then(Url::port).map(u64::from).unwrap_or(0)
    };

    let query_parameter_count = url
        .as_ref()
        .map(|value| value.query_pairs().count() as u64)
        .unwrap_or(0);

    let has_sni = if let Some(payload) = vmess.as_ref() {
        ["sni", "serverName", "servername"].iter().any(|key| {
            payload
                .get(*key)
                .and_then(Value::as_str)
                .is_some_and(|value| !value.is_empty())
        })
    } else {
        url.as_ref()
            .is_some_and(|value| has_query_key(value, &["sni", "serverName", "servername"]))
    };

    let has_host = if let Some(payload) = vmess.as_ref() {
        ["host", "Host"].iter().any(|key| {
            payload
                .get(*key)
                .and_then(Value::as_str)
                .is_some_and(|value| !value.is_empty())
        })
    } else {
        url.as_ref()
            .is_some_and(|value| has_query_key(value, &["host", "authority"]))
    };

    let has_path = if let Some(payload) = vmess.as_ref() {
        payload
            .get("path")
            .and_then(Value::as_str)
            .is_some_and(|value| !value.is_empty())
    } else {
        url.as_ref()
            .is_some_and(|value| has_query_key(value, &["path"]))
    };

    let tls_enabled = if vmess.is_some() {
        security == "tls"
    } else {
        matches!(security.as_str(), "tls" | "reality" | "xtls")
    };
    let reality_enabled = security == "reality";

    let early_attempts = early_metadata.map(|metrics| metrics.attempts).unwrap_or(0);
    let early_success_rate = early_metadata
        .filter(|metrics| metrics.attempts > 0)
        .map(|metrics| metrics.successes as f64 / metrics.attempts as f64)
        .unwrap_or(0.0)
        .clamp(0.0, 1.0);

    let mut features = BTreeMap::new();
    features.insert("protocol".to_string(), Value::String(protocol));
    features.insert(
        "backend".to_string(),
        Value::String(
            match light_backend(config) {
                LightBackend::SingBox => "sing-box",
                LightBackend::Xray => "xray",
                LightBackend::Fallback => "fallback",
            }
            .to_string(),
        ),
    );
    features.insert("transport".to_string(), Value::String(transport));
    features.insert("security".to_string(), Value::String(security));
    features.insert("port".to_string(), Value::from(port));
    features.insert(
        "query_parameter_count".to_string(),
        Value::from(query_parameter_count),
    );
    features.insert("has_sni".to_string(), Value::Bool(has_sni));
    features.insert("has_host".to_string(), Value::Bool(has_host));
    features.insert("has_path".to_string(), Value::Bool(has_path));
    features.insert("tls_enabled".to_string(), Value::Bool(tls_enabled));
    features.insert("reality_enabled".to_string(), Value::Bool(reality_enabled));
    features.insert("early_attempts".to_string(), Value::from(early_attempts));
    features.insert(
        "early_success_rate".to_string(),
        training_number(early_success_rate),
    );

    let metrics = early_metadata;
    features.insert(
        "early_median_ms".to_string(),
        training_number(metrics.map(|value| value.median_ms).unwrap_or(0.0)),
    );
    features.insert(
        "early_min_ms".to_string(),
        training_number(metrics.map(|value| value.min_ms).unwrap_or(0.0)),
    );
    features.insert(
        "early_jitter_ms".to_string(),
        training_number(metrics.map(|value| value.jitter_ms).unwrap_or(0.0)),
    );
    features.insert(
        "early_throughput_kbps".to_string(),
        training_number(metrics.map(|value| value.throughput_kbps).unwrap_or(0.0)),
    );
    features.insert("history_checks".to_string(), Value::from(history_checks));
    features.insert(
        "history_pass_rate".to_string(),
        training_number(history_rate.clamp(0.0, 1.0)),
    );

    features
}

fn light_validation_report_configuration(
    config: &str,
    stability: Option<&ProxyMetrics>,
    transfer: Option<&ProxyMetrics>,
    speed_ranking_scores: &SpeedRankingScores,
) -> Result<Value, String> {
    let stability = stability.ok_or_else(|| {
        format!(
            "selected config {} has no 1 MiB validation record",
            observation_fingerprint(config)
        )
    })?;
    let transfer = transfer.ok_or_else(|| {
        format!(
            "selected config {} has no 9 MiB validation record",
            observation_fingerprint(config)
        )
    })?;
    if stability.successful_targets.is_empty() || transfer.successful_targets.is_empty() {
        return Err(format!(
            "selected config {} is missing a successful download destination",
            observation_fingerprint(config)
        ));
    }

    let protocol = config
        .split_once("://")
        .map(|(scheme, _)| scheme.to_ascii_lowercase())
        .unwrap_or_else(|| "unknown".to_string());
    Ok(serde_json::json!({
        "config_id": observation_fingerprint(config),
        "protocol": protocol,
        "validated_core": "sing-box",
        "validation_passed": true,
        "one_mib": {
            "passed": true,
            "bytes": LIGHT_TRANSFER_STABILITY_BYTES,
            "successful_targets": stability.successful_targets.clone(),
            "duration_ms": stability.median_ms,
        },
        "nine_mib_sustained": {
            "passed": true,
            "bytes": STREAM_CONTINUITY_SEGMENTS * STREAM_CONTINUITY_SEGMENT_BYTES,
            "successful_targets": transfer.successful_targets.clone(),
            "duration_ms": transfer.median_ms,
            "throughput_kbps": transfer.throughput_kbps,
            "throughput_mbps": transfer.throughput_kbps / 1000.0,
            "timeout_limit_ms": FINAL_TRANSFER_LATENCY_LIMIT_MS,
            "max_inter_chunk_idle_secs": STREAM_CONTINUITY_MAX_IDLE_SECS,
        },
        "total_download_bytes": LIGHT_TRANSFER_STABILITY_BYTES
            + STREAM_CONTINUITY_SEGMENTS * STREAM_CONTINUITY_SEGMENT_BYTES,
        "speed_ranking_score": speed_ranking_scores.score(config)
    }))
}

fn write_light_validation_report(
    selected: &[String],
    stability_verified: &HashMap<String, ProxyMetrics>,
    transfer_verified: &HashMap<String, ProxyMetrics>,
    speed_ranking_scores: &SpeedRankingScores,
) -> Result<String, String> {
    let output_dir = env::var("PROXYRIFT_TMP_DIR").unwrap_or_else(|_| "/tmp/proxyrift".to_string());
    std::fs::create_dir_all(&output_dir)
        .map_err(|error| format!("failed to create Light validation report directory: {error}"))?;

    let configurations = selected
        .iter()
        .map(|config| {
            light_validation_report_configuration(
                config,
                stability_verified.get(config),
                transfer_verified.get(config),
                speed_ranking_scores,
            )
        })
        .collect::<Result<Vec<_>, String>>()?;

    let report = serde_json::json!({
        "version": 3,
        "report_scope": "validation_only",
        "publication_decision": "not_evaluated",
        "training_objective": "validated_stream_throughput_regression",
        "validated_core": "sing-box",
        "primary_targets": [
            proxyrift::validator::LIGHT_TRANSFER_STABILITY_TARGETS[0],
            proxyrift::validator::LIGHT_TRANSFER_STABILITY_TARGETS[1]
        ],
        "backup_targets": [
            proxyrift::validator::LIGHT_TRANSFER_STABILITY_TARGETS[2],
            proxyrift::validator::LIGHT_TRANSFER_STABILITY_TARGETS[3]
        ],
        "required_download_bytes": LIGHT_TRANSFER_STABILITY_BYTES
            + STREAM_CONTINUITY_SEGMENTS * STREAM_CONTINUITY_SEGMENT_BYTES,
        "configurations": configurations
    });
    let path = std::path::Path::new(&output_dir).join("light-validation-report.json");
    let temporary = path.with_extension("json.tmp");
    let body = serde_json::to_vec_pretty(&report)
        .map_err(|error| format!("failed to serialize Light validation report: {error}"))?;
    std::fs::write(&temporary, body)
        .map_err(|error| format!("failed to write Light validation report: {error}"))?;
    std::fs::rename(&temporary, &path)
        .map_err(|error| format!("failed to publish Light validation report: {error}"))?;
    Ok(path.display().to_string())
}

#[allow(clippy::too_many_arguments)]
fn persist_light_training_data(
    history: &HashMap<String, HistoryEntry>,
    final_attempts: &HashMap<String, usize>,
    final_metadata: &HashMap<String, ProxyMetrics>,
    global_metadata: &HashMap<String, ProxyMetrics>,
    transfer_tested: &HashSet<String>,
    transfer_verified: &HashMap<String, ProxyMetrics>,
    stream_tested: &HashSet<String>,
    stream_verified: &HashMap<String, ProxyMetrics>,
    v2_training_rows: Option<&[TrainingRow]>,
) -> Result<DatasetStats, String> {
    let observed_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs();
    let run_id = env::var("GITHUB_RUN_ID")
        .ok()
        .filter(|value| !value.trim().is_empty());

    let rows = if let Some(v2_rows) = v2_training_rows {
        v2_rows.to_vec()
    } else {
        let mut rows = Vec::with_capacity(final_attempts.len());
        for (config, attempts) in final_attempts {
            let (history_rate, history_checks) = historical_score(config, history);
            let candidate_fingerprint = history_fingerprint(config);
            let observation_fingerprint = observation_fingerprint(config);
            let observation_id = if let Some(run_id) = run_id.as_deref() {
                format!("{run_id}:{candidate_fingerprint}:{observation_fingerprint}")
            } else {
                format!("local:{observed_at}:{candidate_fingerprint}:{observation_fingerprint}")
            };
            let transfer_was_tested = transfer_tested.contains(config);
            let stream_was_tested = stream_tested.contains(config);

            let stream_metrics = stream_verified.get(config);
            rows.push(TrainingRow {
                observed_at,
                run_id: run_id.clone(),
                candidate_fingerprint,
                observation_id,
                features: light_training_features(
                    config,
                    global_metadata.get(config),
                    history_rate,
                    history_checks,
                ),
                strict_pass: final_metadata.contains_key(config),
                strict_checks: *attempts as u64,
                transfer_tested: transfer_was_tested,
                transfer_pass: transfer_was_tested.then(|| transfer_verified.contains_key(config)),
                stream_tested: stream_was_tested,
                stream_pass: stream_was_tested.then(|| stream_verified.contains_key(config)),
                stream_throughput_kbps: stream_metrics
                    .map(|metrics| metrics.throughput_kbps)
                    .filter(|speed| speed.is_finite() && *speed > 0.0)
                    .unwrap_or(0.0),
                stream_duration_ms: stream_metrics
                    .map(|metrics| metrics.median_ms)
                    .filter(|duration| duration.is_finite() && *duration > 0.0)
                    .unwrap_or(0.0),
            });
        }
        rows
    };

    let stats = persist_light_training(LIGHT_TRAINING_PATH, &rows)?;
    write_readiness_report(LIGHT_TRAINING_STATS_PATH, &stats)?;

    let history_status = if stats.speed_history_ready() {
        "ready"
    } else {
        "collecting data"
    };
    println!(
        "[INFO] [Speed ranking] Data | New: {} | Retained (72h): {} | Runs: {} | Candidates: {} | History: {history_status}",
        stats.new_rows,
        stats.rows,
        stats.unique_runs,
        stats.unique_candidates
    );

    Ok(stats)
}

fn singbox_qualified_metadata(
    xray_metadata: HashMap<String, ProxyMetrics>,
    singbox_metadata: HashMap<String, ProxyMetrics>,
) -> HashMap<String, ProxyMetrics> {
    let xray_only = xray_metadata
        .keys()
        .filter(|config| !singbox_metadata.contains_key(*config))
        .count();
    if xray_only > 0 {
        proxyrift::emit_log_if!(
            !proxyrift::compact_logs_enabled();
            "[INFO] [Light compatibility] Excluding {} configs verified only by Xray from sing-box publication",
            xray_only
        );
    }
    singbox_metadata
}

async fn validate_light_strict_batch(
    xray: &str,
    singbox: &str,
    candidates: &[String],
    workers: usize,
) -> Result<HashMap<String, CandidateValidationEvidence>, String> {
    if candidates.is_empty() {
        return Ok(HashMap::new());
    }
    let mut singbox_candidates = Vec::new();
    let mut xray_candidates = Vec::new();
    let mut fallback_candidates = Vec::new();
    for config in candidates {
        match light_backend(config) {
            LightBackend::SingBox => singbox_candidates.push(config.clone()),
            LightBackend::Xray => xray_candidates.push(config.clone()),
            LightBackend::Fallback => fallback_candidates.push(config.clone()),
        }
    }
    let mut singbox_validation_candidates = singbox_candidates;
    singbox_validation_candidates.extend(fallback_candidates.iter().cloned());
    let strict_workers = workers.clamp(1, STRICT_OBSERVATION_WORKERS_MAX);
    let request_timeout = std::time::Duration::from_secs_f64(STRICT_OBSERVATION_TIMEOUT_SECS);
    let singbox_future = async {
        if singbox_validation_candidates.is_empty() {
            Ok(HashMap::new())
        } else {
            validate_singbox_targets_strict_detailed(
                singbox,
                &singbox_validation_candidates,
                LIGHT_STRICT_VALIDATION_TARGETS,
                strict_workers,
                request_timeout,
                proxyrift::validator::MAX_LATENCY_MS,
            )
            .await
        }
    };
    let xray_future = async {
        if xray_candidates.is_empty() {
            Ok(HashMap::new())
        } else {
            validate_xray_targets_strict_detailed(
                xray,
                &xray_candidates,
                LIGHT_STRICT_VALIDATION_TARGETS,
                strict_workers,
                FINAL_TRANSFER_BATCH_SIZE,
                STRICT_OBSERVATION_TIMEOUT_SECS,
            )
            .await
        }
    };
    let (singbox_result, xray_result) = tokio::join!(singbox_future, xray_future);
    let mut evidence = HashMap::new();
    match singbox_result {
        Ok(values) => evidence.extend(values),
        Err(error) => {
            proxyrift::emit_log_if!(!proxyrift::compact_logs_enabled();
                "[WARN] [Light Validation V2] Sing-box strict shadow probe unavailable: {error}"
            );
            for config in &singbox_validation_candidates {
                evidence
                    .entry(config.clone())
                    .or_insert_with(|| CandidateValidationEvidence {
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
        }
    }
    match xray_result {
        Ok(values) => evidence.extend(values),
        Err(error) => {
            proxyrift::emit_log_if!(!proxyrift::compact_logs_enabled();
                "[WARN] [Light Validation V2] Xray strict shadow probe unavailable: {error}"
            );
            for config in &xray_candidates {
                evidence
                    .entry(config.clone())
                    .or_insert_with(|| CandidateValidationEvidence {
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
        }
    }
    let fallback_retry = fallback_candidates
        .iter()
        .filter(|config| !evidence.get(*config).is_some_and(|value| value.passed))
        .cloned()
        .collect::<Vec<_>>();
    if !fallback_retry.is_empty() {
        match validate_xray_targets_strict_detailed(
            xray,
            &fallback_retry,
            LIGHT_STRICT_VALIDATION_TARGETS,
            strict_workers,
            FINAL_TRANSFER_BATCH_SIZE,
            STRICT_OBSERVATION_TIMEOUT_SECS,
        )
        .await
        {
            Ok(values) => {
                for (config, value) in values {
                    let replace = evidence.get(&config).is_none_or(|current| {
                        (value.passed, value.successes, value.attempts)
                            > (current.passed, current.successes, current.attempts)
                    });
                    if replace {
                        evidence.insert(config, value);
                    }
                }
            }
            Err(error) => {
                proxyrift::emit_log_if!(!proxyrift::compact_logs_enabled();
                    "[WARN] [Light Validation V2] Xray fallback shadow probe unavailable: {error}"
                );
            }
        }
    }
    for config in candidates {
        evidence
            .entry(config.clone())
            .or_insert_with(|| CandidateValidationEvidence {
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

fn light_metadata_from_validation_evidence(
    evidence: &HashMap<String, CandidateValidationEvidence>,
) -> HashMap<String, ProxyMetrics> {
    evidence
        .iter()
        .filter_map(|(config, value)| {
            (value.passed)
                .then(|| value.metrics.clone())
                .flatten()
                .map(|metrics| (config.clone(), metrics))
        })
        .collect()
}

fn merge_light_validation_evidence(
    target: &mut HashMap<String, CandidateValidationEvidence>,
    incoming: HashMap<String, CandidateValidationEvidence>,
) -> Result<(), String> {
    for (config, mut additional) in incoming {
        let Some(existing) = target.get_mut(&config) else {
            target.insert(config, additional);
            continue;
        };

        let attempt_offset = existing
            .probe_attempts
            .iter()
            .map(|attempt| attempt.attempt_index)
            .max()
            .unwrap_or_default();
        for attempt in &mut additional.probe_attempts {
            attempt.attempt_index = attempt
                .attempt_index
                .checked_add(attempt_offset)
                .ok_or_else(|| "Light precheck attempt index overflow".to_string())?;
        }

        existing.probe_attempts.extend(additional.probe_attempts);
        existing
            .probe_attempts
            .sort_by_key(|attempt| attempt.attempt_index);
        existing.attempts = existing.attempts.saturating_add(additional.attempts);
        existing.successes = existing.successes.saturating_add(additional.successes);
        existing.bytes_transferred = existing
            .bytes_transferred
            .saturating_add(additional.bytes_transferred);
        existing.duration_ms += additional.duration_ms;
        existing.reconnect_attempted |= additional.reconnect_attempted;
        if existing.reconnect_metrics.is_none() {
            existing.reconnect_metrics = additional.reconnect_metrics.take();
        }
        existing.reconnect_failure_category = existing
            .reconnect_failure_category
            .or(additional.reconnect_failure_category);
        existing.reconnect_bytes_transferred = existing
            .reconnect_bytes_transferred
            .saturating_add(additional.reconnect_bytes_transferred);
        existing.reconnect_duration_ms += additional.reconnect_duration_ms;
        if additional.passed {
            existing.passed = true;
            existing.failure_category = None;
            if additional.metrics.is_some() {
                existing.metrics = additional.metrics;
            }
        } else if !existing.passed {
            existing.failure_category = existing.failure_category.or(additional.failure_category);
        }
    }
    Ok(())
}

async fn validate_light_precheck(
    xray: &str,
    singbox: &str,
    candidates: &[String],
    target: &str,
    settings: PrecheckSettings,
) -> Result<
    (
        HashMap<String, ProxyMetrics>,
        HashMap<String, CandidateValidationEvidence>,
    ),
    String,
> {
    let mut singbox_candidates = Vec::new();
    let mut xray_candidates = Vec::new();
    let mut fallback_candidates = Vec::new();

    for config in candidates {
        match light_backend(config) {
            LightBackend::SingBox => singbox_candidates.push(config.clone()),
            LightBackend::Xray => xray_candidates.push(config.clone()),
            LightBackend::Fallback => fallback_candidates.push(config.clone()),
        }
    }

    let mut singbox_validation_candidates = singbox_candidates;
    singbox_validation_candidates.extend(fallback_candidates.iter().cloned());

    let request_timeout = std::time::Duration::try_from_secs_f64(settings.timeout_seconds)
        .map_err(|_| "invalid precheck timeout: value overflows Duration".to_string())?;
    let rate_limits_before = target_rate_limit_events(target);

    let singbox_future = async {
        if singbox_validation_candidates.is_empty() {
            Ok(HashMap::new())
        } else {
            validate_singbox_target_once_detailed(
                singbox,
                &singbox_validation_candidates,
                target,
                settings.workers.clamp(1, 40),
                request_timeout,
                settings.timeout_seconds * 1000.0,
            )
            .await
        }
    };

    let xray_future = async {
        if xray_candidates.is_empty() {
            Ok(HashMap::new())
        } else {
            validate_xray_target_once_detailed(
                xray,
                &xray_candidates,
                target,
                settings.workers.max(1),
                settings.batch_size,
                settings.timeout_seconds,
                settings.timeout_seconds * 1000.0,
            )
            .await
        }
    };

    let (singbox_result, xray_result) = tokio::join!(singbox_future, xray_future);
    let singbox_evidence = singbox_result?;
    let xray_evidence = xray_result?;
    let mut observation_evidence = HashMap::new();
    merge_light_validation_evidence(&mut observation_evidence, singbox_evidence.clone())?;
    merge_light_validation_evidence(&mut observation_evidence, xray_evidence.clone())?;
    let mut singbox_metadata = light_metadata_from_validation_evidence(&singbox_evidence);
    let mut xray_metadata = light_metadata_from_validation_evidence(&xray_evidence);
    let primary_rate_limits = target_rate_limit_events(target).saturating_sub(rate_limits_before);
    let primary_target_limited =
        proxyrift::validator::target_is_rate_limited(target) || primary_rate_limits >= 3;

    if primary_target_limited {
        let singbox_retry = singbox_validation_candidates
            .iter()
            .filter(|config| !singbox_metadata.contains_key(*config))
            .cloned()
            .collect::<Vec<_>>();
        let xray_retry = xray_candidates
            .iter()
            .filter(|config| !xray_metadata.contains_key(*config))
            .cloned()
            .collect::<Vec<_>>();

        if !singbox_retry.is_empty() || !xray_retry.is_empty() {
            println!(
                "[INFO] [Light HTTP precheck] Primary target cooling down | New HTTP 429s: {} | Retrying {} candidates with Google | Target: {}",
                primary_rate_limits,
                singbox_retry.len() + xray_retry.len(),
                LIGHT_PRECHECK_FALLBACK_TARGET
            );

            let singbox_fallback_future = async {
                if singbox_retry.is_empty() {
                    Ok(HashMap::new())
                } else {
                    validate_singbox_target_once_detailed(
                        singbox,
                        &singbox_retry,
                        LIGHT_PRECHECK_FALLBACK_TARGET,
                        settings.workers.clamp(1, 40),
                        request_timeout,
                        settings.timeout_seconds * 1000.0,
                    )
                    .await
                }
            };
            let xray_fallback_future = async {
                if xray_retry.is_empty() {
                    Ok(HashMap::new())
                } else {
                    validate_xray_target_once_detailed(
                        xray,
                        &xray_retry,
                        LIGHT_PRECHECK_FALLBACK_TARGET,
                        settings.workers.max(1),
                        settings.batch_size,
                        settings.timeout_seconds,
                        settings.timeout_seconds * 1000.0,
                    )
                    .await
                }
            };
            let (singbox_fallback, xray_fallback) =
                tokio::join!(singbox_fallback_future, xray_fallback_future);
            let singbox_fallback = singbox_fallback?;
            let xray_fallback = xray_fallback?;
            singbox_metadata.extend(light_metadata_from_validation_evidence(&singbox_fallback));
            xray_metadata.extend(light_metadata_from_validation_evidence(&xray_fallback));
            merge_light_validation_evidence(&mut observation_evidence, singbox_fallback)?;
            merge_light_validation_evidence(&mut observation_evidence, xray_fallback)?;
        }
    }

    let fallback_retry = fallback_candidates
        .into_iter()
        .filter(|config| !singbox_metadata.contains_key(config))
        .collect::<Vec<_>>();

    if !fallback_retry.is_empty() {
        let fallback_target = if primary_target_limited {
            LIGHT_PRECHECK_FALLBACK_TARGET
        } else {
            target
        };
        println!(
            "[INFO] [Light HTTP precheck] Retrying {} fallback candidates with Xray | Target: {}",
            fallback_retry.len(),
            fallback_target
        );
        let fallback_xray = validate_xray_target_once_detailed(
            xray,
            &fallback_retry,
            fallback_target,
            settings.workers.max(1),
            settings.batch_size,
            settings.timeout_seconds,
            settings.timeout_seconds * 1000.0,
        )
        .await?;
        xray_metadata.extend(light_metadata_from_validation_evidence(&fallback_xray));
        merge_light_validation_evidence(&mut observation_evidence, fallback_xray)?;
    }

    let verified = singbox_qualified_metadata(xray_metadata, singbox_metadata);

    Ok((verified, observation_evidence))
}

async fn run_stability_followup_only(
    candidates_path: &str,
    xray: &str,
    singbox: &str,
    workers: usize,
) -> Result<(), String> {
    let temp_dir = env::var("PROXYRIFT_TMP_DIR").unwrap_or_else(|_| "/tmp/proxyrift".to_string());
    let temp_path = Path::new(&temp_dir);
    std::fs::create_dir_all(temp_path)
        .map_err(|error| format!("cannot create observation directory: {error}"))?;
    let marker_path = temp_path.join("stability-followups-preflight-completed");
    let base_path = temp_path.join("observations-v2.jsonl");
    let store = ObservationStore::from_env(&base_path)?
        .ok_or_else(|| "Observation V2 HMAC store is unavailable".to_string())?;
    let started_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs();
    let run_id = append_observation_run_id_suffix(
        &observation_run_id(started_at),
        "stability_followup",
    )?;
    let source_identities =
        load_light_source_identities(Path::new("subscriptions/.source-config-map.json"));
    let candidates = if Path::new(candidates_path).is_file() {
        read_lines(candidates_path)?
    } else {
        Vec::new()
    };

    let mark_completed = |path: &Path| -> Result<(), String> {
        std::fs::write(path, format!("{run_id}\n"))
            .map_err(|error| format!("cannot record Stability preflight completion: {error}"))
    };

    if candidates.is_empty() || source_identities.is_empty() {
        println!(
            "[INFO] [ML Stability] Pre-build follow-up skipped | candidates: {} | source identities: {}",
            candidates.len(),
            source_identities.len()
        );
        return mark_completed(&marker_path);
    }

    let prior_records = store.read(started_at)?;
    let eligible = stability_followup_candidates_by_age(
        &candidates,
        &source_identities,
        &store,
        &prior_records,
        started_at,
        &run_id,
        STABILITY_FOLLOWUP_MIN_INITIAL_AGE_SECS..=STABILITY_FOLLOWUP_MAX_AGE_SECS,
    );
    let eligible_count = eligible.len();
    let eligible_candidates = eligible
        .iter()
        .map(|(config, _)| config.clone())
        .collect::<Vec<_>>();
    let mut selected = select_observation_sample(
        &eligible_candidates,
        STABILITY_FOLLOWUP_BUDGET,
        recheck_exploration_seed(1),
    );
    let ages = eligible.into_iter().collect::<HashMap<_, _>>();
    let minimum_age = selected
        .iter()
        .filter_map(|config| ages.get(config).copied())
        .min();
    let wait_seconds = minimum_age
        .map(|age| STABILITY_FOLLOWUP_MIN_AGE_SECS.saturating_sub(age))
        .unwrap_or_default();
    let maximum_age_before_wait = STABILITY_FOLLOWUP_MAX_AGE_SECS
        .saturating_sub(wait_seconds)
        .saturating_sub(STABILITY_FOLLOWUP_VALIDATION_GUARD_SECS);
    selected.retain(|config| {
        ages.get(config)
            .is_some_and(|age| *age <= maximum_age_before_wait)
    });

    if selected.is_empty() {
        println!(
            "[INFO] [ML Stability] Pre-build follow-up | eligible: {} | selected: 0 | no candidates fit the guarded elapsed-time window",
            eligible_count
        );
        return mark_completed(&marker_path);
    }

    if wait_seconds > 0 {
        println!(
            "[INFO] [ML Stability] Pre-build follow-up waiting {}s for the minimum elapsed delay | selected: {}",
            wait_seconds,
            selected.len()
        );
        tokio::time::sleep(Duration::from_secs(wait_seconds)).await;
    }

    let after_wait = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs();
    let current_records = store.read(after_wait)?;
    selected = stability_followup_candidates_by_age(
        &selected,
        &source_identities,
        &store,
        &current_records,
        after_wait,
        &run_id,
        STABILITY_FOLLOWUP_MIN_AGE_SECS
            ..=STABILITY_FOLLOWUP_MAX_AGE_SECS
                .saturating_sub(STABILITY_FOLLOWUP_VALIDATION_GUARD_SECS),
    )
    .into_iter()
    .map(|(config, _)| config)
    .collect();

    if selected.is_empty() {
        println!(
            "[INFO] [ML Stability] Pre-build follow-up | eligible: {} | selected: 0 after elapsed-time guard",
            eligible_count
        );
        return mark_completed(&marker_path);
    }

    let followup_evidence = validate_light_strict_batch(xray, singbox, &selected, workers).await?;
    let target_health = inspect_target_health(LIGHT_STRICT_VALIDATION_TARGETS).await;
    let probe_vantage = match ProbeVantage::from_env() {
        Ok(value) => value,
        Err(error) => {
            println!(
                "[WARN] [ML Stability] Optional probe-vantage metadata omitted | reason: {error}"
            );
            None
        }
    };
    let observed_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs();
    let records_before_followup = store.read(observed_at)?;
    let still_eligible = stability_followup_candidates_by_age(
        &selected,
        &source_identities,
        &store,
        &records_before_followup,
        observed_at,
        &run_id,
        STABILITY_FOLLOWUP_MIN_AGE_SECS..=STABILITY_FOLLOWUP_MAX_AGE_SECS,
    )
    .into_iter()
    .map(|(config, _)| config)
    .collect::<HashSet<_>>();
    selected.retain(|config| still_eligible.contains(config));
    let selected_set = selected.iter().cloned().collect::<HashSet<_>>();
    if selected.is_empty() {
        println!(
            "[INFO] [ML Stability] Pre-build follow-up | eligible: {} | completed tests: {} | persisted: 0 | final elapsed-time or disruption guard rejected all results",
            eligible_count,
            followup_evidence.len()
        );
        return mark_completed(&marker_path);
    }
    let mut records = Vec::new();
    let mut stage_records = 0usize;
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut unresolved = 0usize;

    for (config, evidence) in &followup_evidence {
        if !selected_set.contains(config) {
            continue;
        }
        let Some(source_identity) = source_identities.get(config).map(String::as_str) else {
            continue;
        };
        let classification =
            classify_candidate_validation_stage(Some(evidence), &target_health, true);
        if classification.outcome == ObservationOutcome::NotTested {
            continue;
        }
        let target_health_not_applicable = (classification.outcome == ObservationOutcome::Fail
            && is_local_rejection_category(
                classification
                    .failure_category
                    .unwrap_or(FailureCategory::Unknown),
            ))
            || (classification.outcome == ObservationOutcome::Unknown
                && target_health.health == TargetHealth::Unavailable);
        let record_target_health = (!target_health_not_applicable).then_some(&target_health);
        let reconnect_metrics = evidence.reconnect_metrics.as_ref();
        let metrics = if classification.outcome == ObservationOutcome::TargetUnavailable
            || (classification.outcome == ObservationOutcome::Unknown
                && (record_target_health.is_none()
                    || reconnect_metrics.is_none_or(|value| value.successes == 0)))
        {
            None
        } else {
            reconnect_metrics
        };
        let measurement = Some(ObservationMeasurementOverride {
            attempts: Some(reconnect_metrics.map_or(1, |value| value.attempts.max(1))),
            successes: Some(reconnect_metrics.map_or(0, |value| value.successes)),
            bytes_transferred: Some(evidence.reconnect_bytes_transferred),
            duration_ms: Some(evidence.reconnect_duration_ms),
        });
        let record = create_light_observation_record_with_source_and_override(
            &store,
            config,
            Some(source_identity),
            &run_id,
            observed_at,
            observation_backend(config),
            ObservationStage::Reconnect,
            TargetProfile::None,
            Some(ProbeProfile::Reconnect),
            classification.outcome,
            classification.evidence_kind,
            metrics,
            record_target_health,
            classification.failure_category,
            probe_vantage.as_ref(),
            measurement,
        )?;
        records.push(record);
        stage_records += 1;
        match classification.outcome {
            ObservationOutcome::Pass => passed += 1,
            ObservationOutcome::Fail => failed += 1,
            ObservationOutcome::NotTested => {}
            ObservationOutcome::Unknown | ObservationOutcome::TargetUnavailable => unresolved += 1,
        }
        append_light_probe_attempt_observations(
            &store,
            &mut records,
            config,
            Some(source_identity),
            &run_id,
            observed_at,
            observation_backend(config),
            evidence,
            ObservationStage::Reconnect,
            Some(ProbeProfile::Reconnect),
            probe_vantage.as_ref(),
        )?;
    }

    if stage_records > 0 {
        store.append(records, observed_at)?;
        let verified = store.read(observed_at)?;
        let persisted = verified
            .iter()
            .filter(|record| {
                record.run_id.as_deref() == Some(run_id.as_str())
                    && record.stage == ObservationStage::Reconnect
                    && record.attempt_index == 0
                    && record.evidence_kind == Some(EvidenceKind::DirectProbe)
            })
            .count();
        if persisted < stage_records {
            return Err(format!(
                "Stability preflight persisted {persisted} of {stage_records} stage-level records"
            ));
        }
    }

    println!(
        "[INFO] [ML Stability] Pre-build delayed cross-run follow-up | eligible: {} | selected: {} | tested: {} | passed: {} | candidate failures: {} | unresolved: {} | stage-level records: {}",
        eligible_count,
        selected.len(),
        followup_evidence.len(),
        passed,
        failed,
        unresolved,
        stage_records
    );
    mark_completed(&marker_path)
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();

    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!(
            "Usage: polish_light --candidates FILE --output FILE [--prevalidated-http-metrics FILE] [--workers N] [--batch-size N] [--timeout SECONDS] [--precheck-timeout SECONDS] [--selected-recheck-limit N] [--primary-target URL] [--selection-limit N] [--max-per-endpoint N] [--max-per-family N] [--xray PATH] [--singbox PATH] [--stats PATH] | polish_light --stability-followup-only --candidates FILE [--workers N] [--xray PATH] [--singbox PATH]"
        );
        return Ok(());
    }

    if args.iter().any(|arg| arg == "--stability-followup-only") {
        let candidates_path = required(&args, "--candidates")?;
        let workers = value(&args, "--workers", "48")
            .parse::<usize>()
            .map_err(|_| "invalid --workers".to_string())?;
        let xray = value(&args, "--xray", "xray");
        let singbox = value(&args, "--singbox", "sing-box");
        return run_stability_followup_only(&candidates_path, &xray, &singbox, workers).await;
    }

    let candidates_path = required(&args, "--candidates")?;
    let output = required(&args, "--output")?;
    let stats_path = value(&args, "--stats", "");
    let prevalidated_http_metrics_path = value(&args, "--prevalidated-http-metrics", "");
    let prevalidated_http_metrics_enabled = !prevalidated_http_metrics_path.trim().is_empty();
    let singbox_prevalidated_http_latencies: HashMap<String, u64> =
        if !prevalidated_http_metrics_enabled {
            HashMap::new()
        } else {
            let contents =
                std::fs::read_to_string(&prevalidated_http_metrics_path).map_err(|error| {
                    format!(
                        "failed to read prevalidated HTTP metrics '{}': {error}",
                        prevalidated_http_metrics_path
                    )
                })?;
            serde_json::from_str::<HashMap<String, u64>>(&contents)
                .map_err(|error| {
                    format!(
                        "invalid prevalidated HTTP metrics '{}': {error}",
                        prevalidated_http_metrics_path
                    )
                })?
                .into_iter()
                .filter(|(_, latency_ms)| *latency_ms <= 5_000)
                .map(|(config, latency_ms)| (history_identity(&config), latency_ms))
                .collect()
        };
    let workers = value(&args, "--workers", "32")
        .parse::<usize>()
        .map_err(|_| "invalid --workers".to_string())?;
    let batch_size = value(&args, "--batch-size", "1000")
        .parse::<usize>()
        .map_err(|_| "invalid --batch-size".to_string())?;
    let timeout = value(&args, "--timeout", "5")
        .parse::<f64>()
        .map_err(|_| "invalid --timeout".to_string())?;
    if !timeout.is_finite() || timeout <= 0.0 {
        return Err("invalid --timeout: must be a positive finite number".to_string());
    }
    let precheck_timeout = value(&args, "--precheck-timeout", "5")
        .parse::<f64>()
        .map_err(|_| "invalid --precheck-timeout".to_string())?;
    if !precheck_timeout.is_finite() || precheck_timeout <= 0.0 {
        return Err("invalid --precheck-timeout: must be a positive finite number".to_string());
    }
    let final_recheck_limit = value(
        &args,
        "--selected-recheck-limit",
        FINAL_RECHECK_LIMIT.to_string().as_str(),
    )
    .parse::<usize>()
    .map_err(|_| "invalid --selected-recheck-limit".to_string())?;
    let primary_target = value(&args, "--primary-target", PRIMARY_TARGET);
    let xray = value(&args, "--xray", "xray");
    let selection_limit = value(
        &args,
        "--selection-limit",
        DEFAULT_SELECTION_LIMIT.to_string().as_str(),
    )
    .parse::<usize>()
    .map_err(|_| "invalid --selection-limit".to_string())?
    .max(1);
    let max_per_endpoint = value(
        &args,
        "--max-per-endpoint",
        DEFAULT_MAX_PER_ENDPOINT.to_string().as_str(),
    )
    .parse::<usize>()
    .map_err(|_| "invalid --max-per-endpoint".to_string())?
    .max(1);
    let max_per_family = value(
        &args,
        "--max-per-family",
        DEFAULT_MAX_PER_FAMILY.to_string().as_str(),
    )
    .parse::<usize>()
    .map_err(|_| "invalid --max-per-family".to_string())?
    .max(1);
    let singbox = value(&args, "--singbox", "sing-box");

    let raw_candidates = read_lines(&candidates_path)?;
    let input_candidate_count = raw_candidates.len();
    let mut consumer_compatibility_results = raw_candidates
        .iter()
        .map(|config| {
            (
                config.clone(),
                !has_disabled_tls_verification(config) && is_light_consumer_compatible(config),
            )
        })
        .collect::<Vec<_>>();
    let current_candidates = raw_candidates
        .into_iter()
        .filter(|config| !has_disabled_tls_verification(config))
        .collect::<Vec<_>>();
    let security_rejected = input_candidate_count.saturating_sub(current_candidates.len());

    let before_consumer_compatibility = current_candidates.len();
    let current_candidates = current_candidates
        .into_iter()
        .filter(|config| is_light_consumer_compatible(config))
        .collect::<Vec<_>>();
    let consumer_rejected = before_consumer_compatibility.saturating_sub(current_candidates.len());

    if consumer_rejected > 0 {
        println!(
            "[INFO] [Light compatibility] Rejected {} candidates by conservative consumer contract",
            consumer_rejected
        );
    }

    let current_run_candidate_set = current_candidates
        .iter()
        .map(|config| history_identity(config))
        .collect::<HashSet<_>>();

    let history_path = "subscriptions/light-history.json";
    let history = load_history(history_path)?;
    let run_timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs();
    let mut candidate_ledger = load_candidate_ledger(LIGHT_CANDIDATE_LEDGER_PATH, run_timestamp);
    let active_fingerprints = read_lines(LIGHT_SUBSCRIPTION_PATH)
        .unwrap_or_default()
        .into_iter()
        .filter(|line| !line.starts_with('#'))
        .map(|config| history_fingerprint(&config))
        .collect::<HashSet<_>>();
    let repeat_candidate_fingerprints =
        active_revalidated_fingerprints(&candidate_ledger, &active_fingerprints, run_timestamp);
    let light_cohorts = load_light_cohorts(LIGHT_SUBSCRIPTION_PATH)?;

    let mut seen_candidates = HashSet::new();
    let mut candidates = Vec::with_capacity(
        current_candidates.len() + light_cohorts.iter().map(Vec::len).sum::<usize>(),
    );
    let mut cohort_configs_loaded = 0usize;

    let mut recorded_compatibility_candidates = consumer_compatibility_results
        .iter()
        .map(|(config, _)| config.clone())
        .collect::<HashSet<_>>();
    for cohort in &light_cohorts {
        for config in cohort {
            if !seen_candidates.insert(config.clone()) {
                continue;
            }
            let compatible =
                !has_disabled_tls_verification(config) && is_light_consumer_compatible(config);
            if recorded_compatibility_candidates.insert(config.clone()) {
                consumer_compatibility_results.push((config.clone(), compatible));
            }
            if compatible {
                candidates.push(config.clone());
                cohort_configs_loaded += 1;
            }
        }
    }

    for config in current_candidates {
        if seen_candidates.insert(config.clone()) {
            candidates.push(config);
        }
    }

    let speed_ranking_scores = match SpeedRankingScores::train_and_score(&candidates) {
        Ok(scores) => {
            let unique_candidates = candidates
                .iter()
                .map(String::as_str)
                .collect::<HashSet<_>>()
                .len();
            println!(
                "[INFO] [Speed ranking] Merged Light pool score coverage | Scored: {}/{} | History samples: {}",
                scores.len(),
                unique_candidates,
                scores.training_rows()
            );
            scores
        }
        Err(error) => {
            let _ = std::fs::remove_file("/tmp/proxyrift/speed-ranking-scores.json");
            println!(
                "[WARN] [Speed ranking] Merged Light pool scoring failed; writing neutral full-pool scores: {error}"
            );
            match SpeedRankingScores::neutral_for_candidates(
                &candidates,
                "candidate_scoring_failed",
            ) {
                Ok(scores) => {
                    println!(
                        "[INFO] [Speed ranking] Neutral score coverage | Scored: {}/{}",
                        scores.len(),
                        candidates
                            .iter()
                            .map(String::as_str)
                            .collect::<HashSet<_>>()
                            .len()
                    );
                    scores
                }
                Err(fallback_error) => {
                    return Err(format!(
                        "Speed ranking scoring failed ({error}) and full-pool neutral fallback failed ({fallback_error})"
                    ));
                }
            }
        }
    };

    let ranking_strategy = speed_ranking_scores
        .model_report()
        .get("ranking_strategy")
        .and_then(Value::as_str)
        .unwrap_or("neutral_default");
    let ranking_label = match ranking_strategy {
        "historical_speed_prior" => "historical speed prior",
        _ => "neutral ranking",
    };
    if candidates.is_empty() {
        return Err("no Light candidates available".to_string());
    }

    let mut global_verified = Vec::<String>::new();
    let mut global_positions = HashMap::<String, usize>::new();
    let mut global_metadata = HashMap::<String, ProxyMetrics>::new();
    let mut precheck_observation_evidence = HashMap::<String, CandidateValidationEvidence>::new();
    let mut stability_observation_evidence = HashMap::<String, CandidateValidationEvidence>::new();
    let mut precheck_tested = HashSet::<String>::new();
    let mut precheck_reused = HashSet::<String>::new();
    let mut final_verified = Vec::<String>::new();
    let mut final_attempts = HashMap::<String, usize>::new();
    let mut final_metadata = HashMap::<String, ProxyMetrics>::new();
    let mut stability_verified = HashMap::<String, ProxyMetrics>::new();
    let mut stability_tested = HashSet::<String>::new();
    let mut transfer_verified = HashMap::<String, ProxyMetrics>::new();
    let mut transfer_tested = HashSet::<String>::new();
    let mut stream_verified = HashMap::<String, ProxyMetrics>::new();
    let mut stream_tested = HashSet::<String>::new();
    let mut stream_observation_evidence = HashMap::<String, CandidateValidationEvidence>::new();

    let discovery_seed = recheck_exploration_seed(0);
    let recent_families = light_cohorts
        .iter()
        .flatten()
        .map(|config| family_key(config))
        .collect::<HashSet<_>>();
    let ranked_discovery_candidates = rank_discovery_candidates(
        &candidates,
        &speed_ranking_scores,
        discovery_seed,
        &recent_families,
    );
    let (discovery_candidates, scheduled_repeat_count) =
        interleave_repeat_candidates(&ranked_discovery_candidates, &repeat_candidate_fingerprints);
    println!(
        "[INFO] [Light] Start | Candidates: {} | New/expired: {} | Rechecks: {} | Cohorts: {} ({} configs; {} families) | Reusable HTTP prechecks: {} | Ranking: {} | Exploration: {}%",
        discovery_candidates.len(),
        discovery_candidates.len().saturating_sub(scheduled_repeat_count),
        scheduled_repeat_count,
        light_cohorts.len(),
        cohort_configs_loaded,
        recent_families.len(),
        singbox_prevalidated_http_latencies.len(),
        ranking_label,
        RECHECK_EXPLORATION_PERCENT
    );
    let mut discovery_cursor = 0usize;
    let mut wave = 0usize;
    let mut stagnant_waves = 0usize;
    let mut strict_pool_ready_logged = false;
    let mut downstream_gate: Option<TransferGateTask> = None;
    let mut downstream_gate_candidate_count = 0usize;
    let quarantined_transfer_targets = Arc::new(Mutex::new(HashSet::<String>::new()));
    let mut discovery_batch_floor = DISCOVERY_BATCH_MIN;
    let mut last_funnel_snapshot = None;
    let publication_target_reached = Arc::new(AtomicBool::new(false));

    loop {
        if let Some(task) = downstream_gate.take() {
            if task.is_finished() {
                let snapshot = task
                    .await
                    .map_err(|error| format!("Light transfer gate task failed: {error}"))??;
                apply_transfer_gate_snapshot(
                    snapshot,
                    &mut stability_verified,
                    &mut stability_tested,
                    &mut stability_observation_evidence,
                    &mut stream_observation_evidence,
                    &mut transfer_verified,
                    &mut transfer_tested,
                );
                mirror_sustained_stream_results(
                    &transfer_tested,
                    &transfer_verified,
                    &mut stream_tested,
                    &mut stream_verified,
                );
            } else {
                downstream_gate = Some(task);
            }
        }

        if publication_target_reached.load(Ordering::Relaxed) {
            break;
        }

        let mut transfer_ranked = transfer_verified.keys().cloned().collect::<Vec<_>>();
        sort_ranked(
            &mut transfer_ranked,
            &transfer_verified,
            &global_positions,
            &history,
        );
        let transfer_selected = select_verified_configs(
            &transfer_ranked,
            selection_limit,
            max_per_endpoint,
            max_per_family,
        )
        .len();

        let publishable_selected = select_current_publication(
            &stream_verified,
            &repeat_candidate_fingerprints,
            &recent_families,
            selection_limit,
            max_per_endpoint,
            max_per_family,
        )
        .0
        .len();

        if publishable_selected >= selection_limit {
            publication_target_reached.store(true, Ordering::Relaxed);
            break;
        }
        if discovery_cursor >= discovery_candidates.len() {
            break;
        }

        let candidates_remaining = discovery_candidates.len().saturating_sub(discovery_cursor);
        let mut discovery_batch_size = adaptive_discovery_batch_size(
            selection_limit,
            publishable_selected,
            stability_tested.len(),
            stability_verified.len(),
            transfer_tested.len(),
            transfer_verified.len(),
            stream_tested.len(),
            stream_verified.len(),
            candidates_remaining,
        )
        .max(discovery_batch_floor)
        .min(DISCOVERY_BATCH_HARD_MAX)
        .min(candidates_remaining);
        if discovery_batch_size == 0 {
            break;
        }

        if stagnant_waves > 0 && publishable_selected < selection_limit {
            let boosted_batch = discovery_batch_size
                .max(DISCOVERY_STALL_BATCH_SIZE)
                .min(discovery_candidates.len().saturating_sub(discovery_cursor));
            if boosted_batch > discovery_batch_size {
                proxyrift::emit_log_if!(
                    !proxyrift::compact_logs_enabled();
                    "[INFO] [Light discovery] Stalled funnel | No downstream growth for {} wave(s) | Expanding next batch: {} -> {}",
                    stagnant_waves,
                    discovery_batch_size,
                    boosted_batch
                );
                discovery_batch_size = boosted_batch;
            }
        }

        wave += 1;
        let batch_start = discovery_cursor;
        let batch_end = batch_start + discovery_batch_size;
        let transfer_selected_before = transfer_selected;
        let publishable_selected_before = publishable_selected;
        let strict_selectable_before = select_verified_configs(
            &final_verified,
            final_verified.len(),
            max_per_endpoint,
            max_per_family,
        )
        .len();
        discovery_cursor = batch_end;
        let chunk = &discovery_candidates[batch_start..batch_end];

        let target = primary_target.as_str();
        let mut target_metadata = HashMap::with_capacity(chunk.len());
        let mut unprevalidated_chunk = Vec::new();

        let mut xray_only_current_run_passes = 0usize;
        for config in chunk {
            let identity = history_identity(config);
            if prevalidated_http_metrics_enabled && current_run_candidate_set.contains(&identity) {
                if let Some(latency_ms) = singbox_prevalidated_http_latencies.get(&identity) {
                    let latency_ms = *latency_ms as f64;
                    target_metadata.insert(
                        config.clone(),
                        ProxyMetrics {
                            successes: 1,
                            attempts: 1,
                            median_ms: latency_ms,
                            min_ms: latency_ms,
                            jitter_ms: 0.0,
                            throughput_kbps: 0.0,
                            successful_targets: vec![target.to_string()],
                        },
                    );
                    precheck_tested.insert(config.clone());
                    precheck_reused.insert(config.clone());
                } else {
                    xray_only_current_run_passes += 1;
                }
            } else {
                unprevalidated_chunk.push(config.clone());
            }
        }

        let reused_prechecks = target_metadata.len();
        println!(
            "[INFO] [Light] Wave {wave} | Candidates: {} | HTTP prechecks: {} new + {} reused | Xray-only skipped: {} | Cursor: {}/{} | Transfer-ready: {} | Publishable: {}",
            chunk.len(),
            unprevalidated_chunk.len(),
            reused_prechecks,
            xray_only_current_run_passes,
            discovery_cursor,
            discovery_candidates.len(),
            transfer_selected,
            publishable_selected
        );

        if !unprevalidated_chunk.is_empty() {
            let (unprevalidated_metadata, unprevalidated_evidence) = validate_light_precheck(
                &xray,
                &singbox,
                &unprevalidated_chunk,
                target,
                PrecheckSettings {
                    workers,
                    batch_size,
                    timeout_seconds: precheck_timeout,
                },
            )
            .await?;
            merge_light_validation_evidence(
                &mut precheck_observation_evidence,
                unprevalidated_evidence,
            )?;
            precheck_tested.extend(unprevalidated_chunk.iter().cloned());
            target_metadata.extend(unprevalidated_metadata);
        }
        if publication_target_reached.load(Ordering::Relaxed) {
            break;
        }
        let chunk_verified_count = target_metadata.len();

        for (config, metrics) in target_metadata {
            if !global_positions.contains_key(&config) {
                let position = global_verified.len();
                global_verified.push(config.clone());
                global_positions.insert(config.clone(), position);
            }
            global_metadata.insert(config, metrics);
        }

        sort_ranked(
            &mut global_verified,
            &global_metadata,
            &global_positions,
            &history,
        );

        let available_for_strict = discovery_candidates.len().saturating_sub(discovery_cursor);
        let remaining_strict_candidates = global_verified
            .iter()
            .filter(|config| {
                !final_metadata.contains_key(*config)
                    && final_attempts.get(*config).copied().unwrap_or(0)
                        < MAX_FINAL_RECHECK_ATTEMPTS
            })
            .count();
        let reachable_strict_candidates =
            available_for_strict.saturating_add(remaining_strict_candidates);
        let desired_strict = adaptive_strict_validation_target(AdaptiveStrictValidationInputs {
            selection_limit,
            strict_verified: final_verified.len(),
            strict_selectable: strict_selectable_before,
            transfer_tested: transfer_tested.len(),
            transfer_passed: transfer_verified.len(),
            stream_tested: stream_tested.len(),
            stream_passed: stream_verified.len(),
            reachable_candidates: reachable_strict_candidates,
        });
        let remaining = desired_strict.saturating_sub(final_verified.len());
        let adaptive_attempt_limit = adaptive_recheck_limit(
            remaining,
            final_recheck_limit,
            final_attempts.len(),
            final_metadata.len(),
        );
        let strict_batch_limit = strict_validation_batch_limit(
            desired_strict,
            final_verified.len(),
            adaptive_attempt_limit,
        );

        let untested = global_verified
            .iter()
            .filter(|config| {
                !final_metadata.contains_key(*config)
                    && final_attempts.get(*config).copied().unwrap_or(0)
                        < MAX_FINAL_RECHECK_ATTEMPTS
            })
            .cloned()
            .collect::<Vec<_>>();

        let ai_ranked =
            rank_strict_recheck_candidates(&untested, &speed_ranking_scores, &global_positions);

        let exploration_limit = recheck_exploration_limit(strict_batch_limit);
        let (final_candidates, _exploration_selected) = select_recheck_candidates(
            &ai_ranked,
            &untested,
            strict_batch_limit,
            RECHECK_FAMILY_DIVERSITY,
            exploration_limit,
            recheck_exploration_seed(wave),
        );

        if !final_candidates.is_empty() {
            if publication_target_reached.load(Ordering::Relaxed) {
                break;
            }

            for config in &final_candidates {
                let metrics = global_metadata.get(config).cloned().ok_or_else(|| {
                    let candidate_endpoint = endpoint(config)
                        .map(|(host, port)| format!("{host}:{port}"))
                        .unwrap_or_else(|| "unknown endpoint".to_string());
                    format!(
                        "missing successful HTTP precheck metrics for Light candidate {candidate_endpoint}"
                    )
                })?;
                *final_attempts.entry(config.clone()).or_default() += 1;

                if !final_metadata.contains_key(config) {
                    final_verified.push(config.clone());
                }
                final_metadata.insert(config.clone(), metrics);
            }

            if publication_target_reached.load(Ordering::Relaxed) {
                break;
            }
        }

        sort_ranked(
            &mut final_verified,
            &final_metadata,
            &global_positions,
            &history,
        );
        let strict_selected = select_verified_configs(
            &final_verified,
            selection_limit,
            max_per_endpoint,
            max_per_family,
        );
        let strict_eligible = select_verified_configs(
            &final_verified,
            final_verified.len(),
            max_per_endpoint,
            max_per_family,
        )
        .len();

        println!(
            "[INFO] [Light] Wave {wave} complete | HTTP precheck passed: +{} | Pool: {} | Reachability: {} | Selectable: {}",
            chunk_verified_count,
            global_verified.len(),
            final_metadata.len(),
            strict_selected.len()
        );

        if strict_selected.len() >= selection_limit {
            if !strict_pool_ready_logged {
                println!(
                    "[INFO] [Light] HTTP-prechecked pool reached {} | Starting stability and transfer validation",
                    selection_limit
                );
                strict_pool_ready_logged = true;
            }

            if downstream_gate.is_none() && final_verified.len() > downstream_gate_candidate_count {
                downstream_gate = Some(spawn_transfer_gate(TransferGateRequest {
                    xray: xray.clone(),
                    singbox: singbox.clone(),
                    final_verified: final_verified.clone(),
                    final_metadata: final_metadata.clone(),
                    stability_verified: stability_verified.clone(),
                    stability_tested: stability_tested.clone(),
                    stability_observation_evidence: stability_observation_evidence.clone(),
                    stream_observation_evidence: stream_observation_evidence.clone(),
                    transfer_verified: transfer_verified.clone(),
                    transfer_tested: transfer_tested.clone(),
                    global_positions: global_positions.clone(),
                    history: history.clone(),
                    repeat_candidate_fingerprints: repeat_candidate_fingerprints.clone(),
                    recent_families: recent_families.clone(),
                    publication_target_reached: publication_target_reached.clone(),
                    quarantined_targets: quarantined_transfer_targets.clone(),
                    selection_limit,
                    max_per_endpoint,
                    max_per_family,
                }));
                downstream_gate_candidate_count = final_verified.len();
            }
            mirror_sustained_stream_results(
                &transfer_tested,
                &transfer_verified,
                &mut stream_tested,
                &mut stream_verified,
            );

            let mut transfer_ranked = transfer_verified.keys().cloned().collect::<Vec<_>>();
            sort_ranked(
                &mut transfer_ranked,
                &transfer_verified,
                &global_positions,
                &history,
            );
            let transfer_selected = select_verified_configs(
                &transfer_ranked,
                selection_limit,
                max_per_endpoint,
                max_per_family,
            )
            .len();

            let publishable_selected = select_current_publication(
                &stream_verified,
                &repeat_candidate_fingerprints,
                &recent_families,
                selection_limit,
                max_per_endpoint,
                max_per_family,
            )
            .0
            .len();

            let funnel_snapshot = (
                final_metadata.len(),
                stability_verified.len(),
                stability_tested.len(),
                transfer_verified.len(),
                transfer_tested.len(),
                stream_verified.len(),
                stream_tested.len(),
                publishable_selected,
            );
            if last_funnel_snapshot != Some(funnel_snapshot) {
                proxyrift::emit_log_if!(
                    !proxyrift::compact_logs_enabled();
                    "[INFO] [Light adaptive funnel] HTTP precheck gate: {} | 1 MiB: {}/{} | 9 MiB sustained: {}/{} | Sub-light-ready: {}/{}",
                    final_metadata.len(),
                    stability_verified.len(),
                    stability_tested.len(),
                    transfer_verified.len(),
                    transfer_tested.len(),
                    publishable_selected,
                    selection_limit
                );
                last_funnel_snapshot = Some(funnel_snapshot);
            }

            if publishable_selected >= selection_limit {
                publication_target_reached.store(true, Ordering::Relaxed);
                break;
            }

            let estimated_next_batch = adaptive_discovery_batch_size(
                selection_limit,
                select_current_publication(
                    &stream_verified,
                    &repeat_candidate_fingerprints,
                    &recent_families,
                    selection_limit,
                    max_per_endpoint,
                    max_per_family,
                )
                .0
                .len(),
                stability_tested.len(),
                stability_verified.len(),
                transfer_tested.len(),
                transfer_verified.len(),
                stream_tested.len(),
                stream_verified.len(),
                discovery_candidates.len().saturating_sub(discovery_cursor),
            );
            let newly_selectable = strict_eligible.saturating_sub(strict_selectable_before);
            let candidates_remaining = discovery_candidates.len().saturating_sub(discovery_cursor);
            let next_batch = adjust_discovery_batch_for_yield(
                estimated_next_batch,
                discovery_batch_size,
                newly_selectable,
                chunk.len(),
                candidates_remaining,
            );
            if next_batch > estimated_next_batch {
                proxyrift::emit_log_if!(
                    !proxyrift::compact_logs_enabled();
                    "[INFO] [Light discovery] Low selectable yield | New reachability-selectable: {}/{} | Expanding next batch: {} -> {}",
                    newly_selectable,
                    chunk.len(),
                    estimated_next_batch,
                    next_batch
                );
            }
            proxyrift::emit_log_if!(
                !proxyrift::compact_logs_enabled();
                "[INFO] [Light adaptive funnel] Downstream yield measured | Next discovery batch: {} | Candidates remaining: {}",
                next_batch,
                candidates_remaining
            );
            discovery_batch_floor = next_batch;

            let progressed = discovery_downstream_progressed(
                transfer_selected_before,
                transfer_selected,
                publishable_selected_before,
                publishable_selected,
            );

            if strict_selected.len() >= selection_limit {
                if downstream_gate.is_some() || progressed {
                    stagnant_waves = 0;
                } else {
                    stagnant_waves = stagnant_waves.saturating_add(1);
                }

                if stagnant_waves >= DISCOVERY_STAGNATION_WAVES {
                    println!(
                        "[INFO] [Light discovery] Funnel stalled | No transfer/stream output growth for {} consecutive waves | Reachability-selectable: {} | Transfer selectable: {} | Stream passed: {} | Remaining candidates: {} | Stopping best-effort discovery",
                        stagnant_waves,
                        strict_selected.len(),
                        transfer_selected,
                        stream_verified.len(),
                        discovery_candidates.len().saturating_sub(discovery_cursor)
                    );
                    break;
                }
            } else {
                stagnant_waves = 0;
            }
        } else {
            let newly_selectable = strict_eligible.saturating_sub(strict_selectable_before);
            let candidates_remaining = discovery_candidates.len().saturating_sub(discovery_cursor);
            let next_floor = adjust_discovery_batch_for_yield(
                DISCOVERY_BATCH_MIN,
                discovery_batch_size,
                newly_selectable,
                chunk.len(),
                candidates_remaining,
            );
            if next_floor > discovery_batch_size {
                proxyrift::emit_log_if!(
                    !proxyrift::compact_logs_enabled();
                    "[INFO] [Light discovery] Low selectable yield | New reachability-selectable: {}/{} | Expanding next batch: {} -> {}",
                    newly_selectable,
                    chunk.len(),
                    discovery_batch_size,
                    next_floor
                );
            }
            discovery_batch_floor = next_floor;
        }
    }

    sort_ranked(
        &mut final_verified,
        &final_metadata,
        &global_positions,
        &history,
    );
    if let Some(task) = downstream_gate.take() {
        let snapshot = task
            .await
            .map_err(|error| format!("Light transfer gate task failed: {error}"))??;
        apply_transfer_gate_snapshot(
            snapshot,
            &mut stability_verified,
            &mut stability_tested,
            &mut stability_observation_evidence,
            &mut stream_observation_evidence,
            &mut transfer_verified,
            &mut transfer_tested,
        );
        mirror_sustained_stream_results(
            &transfer_tested,
            &transfer_verified,
            &mut stream_tested,
            &mut stream_verified,
        );
    }

    let transfer_selected = fill_transfer_gate(
        &xray,
        &singbox,
        &final_verified,
        &final_metadata,
        &mut stability_verified,
        &mut stability_tested,
        &mut stability_observation_evidence,
        &mut stream_observation_evidence,
        &mut transfer_verified,
        &mut transfer_tested,
        &global_positions,
        &history,
        &repeat_candidate_fingerprints,
        &recent_families,
        publication_target_reached.clone(),
        quarantined_transfer_targets.clone(),
        selection_limit,
        max_per_endpoint,
        max_per_family,
    )
    .await?;

    let stream_selected = mirror_sustained_stream_results(
        &transfer_tested,
        &transfer_verified,
        &mut stream_tested,
        &mut stream_verified,
    );

    let publication_limit = final_publication_limit(selection_limit);
    let (selected, selected_new_count) = select_current_publication(
        &stream_verified,
        &repeat_candidate_fingerprints,
        &recent_families,
        publication_limit,
        max_per_endpoint,
        max_per_family,
    );
    let fresh_family_selected = selected
        .iter()
        .filter(|config| !recent_families.contains(&family_key(config)))
        .count();
    let selected_revalidated_count = selected.len().saturating_sub(selected_new_count);
    let (selected_new_candidates, selected_expired_candidates) =
        split_new_and_expired_published_candidates(
            &selected,
            selected_new_count,
            &history,
            &light_cohorts,
        );
    let mut stream_ranked = stream_verified.keys().cloned().collect::<Vec<_>>();
    sort_by_measured_stream_speed(&mut stream_ranked, &stream_verified);
    let (_, endpoint_rejected, family_rejected) = selection_rejection_counts(
        &stream_ranked,
        publication_limit,
        max_per_endpoint,
        max_per_family,
    );

    if selected.is_empty() {
        println!(
            "[WARN] No configs passed all required checks; the previous subscription will be kept. Publishable after freshness policy: {}. 9 MiB sustained passed: {} of {} tested.",
            transfer_selected,
            stream_selected,
            stream_tested.len()
        );
    } else if selected.len() < selection_limit {
        println!(
            "[WARN] Light target not met: {} of {} configs selected. Publishable after freshness policy: {}; 9 MiB sustained passed: {} of {} tested. Selection caps rejected {} by endpoint and {} by family.",
            selected.len(),
            selection_limit,
            transfer_selected,
            stream_selected,
            stream_tested.len(),
            endpoint_rejected,
            family_rejected
        );
    }

    let strict_selectable = stage_selectable_count(
        &final_metadata,
        &global_positions,
        &history,
        selection_limit,
        max_per_endpoint,
        max_per_family,
    );
    let stability_selectable = stage_selectable_count(
        &stability_verified,
        &global_positions,
        &history,
        selection_limit,
        max_per_endpoint,
        max_per_family,
    );
    let transfer_selectable = stage_selectable_count(
        &transfer_verified,
        &global_positions,
        &history,
        selection_limit,
        max_per_endpoint,
        max_per_family,
    );
    let stream_selectable = stage_selectable_count(
        &stream_verified,
        &global_positions,
        &history,
        publication_limit,
        max_per_endpoint,
        max_per_family,
    );
    if selected.len() < selection_limit {
        println!(
            "[INFO] [Light feasibility] Target: {} | Reachability: {} | 1 MiB stability: {} | 9 MiB sustained: {} | Selected after freshness policy: {} | Shortfall: {}",
            selection_limit,
            strict_selectable,
            stability_selectable,
            transfer_selectable,
            selected.len(),
            selection_limit.saturating_sub(selected.len())
        );
    }

    let mut full_path_tested = transfer_tested.clone();
    full_path_tested.extend(
        stability_tested
            .iter()
            .filter(|config| !stability_verified.contains_key(*config))
            .cloned(),
    );

    write_light_stats(
        &stats_path,
        input_candidate_count,
        security_rejected,
        consumer_rejected,
        transfer_verified.len(),
        full_path_tested.len(),
        stability_tested.len(),
        stability_verified.len(),
        transfer_tested.len(),
        transfer_verified.len(),
        stream_tested.len(),
        stream_selected,
        selection_limit,
        strict_selectable,
        stability_selectable,
        transfer_selectable,
        stream_selectable,
        selected.len(),
        light_cohorts.len(),
        recent_families.len(),
        FRESH_FAMILY_TARGET_PERCENT,
        RECHECK_EXPLORATION_PERCENT,
        fresh_family_selected,
        selected_new_candidates,
        selected_expired_candidates,
        selected_revalidated_count,
    )?;

    let validation_report_path = write_light_validation_report(
        &selected,
        &stability_verified,
        &transfer_verified,
        &speed_ranking_scores,
    )?;
    proxyrift::emit_log_if!(
        !proxyrift::compact_logs_enabled();
        "[INFO] [Light] Per-config validation report written | Configs: {} | Path: {}",
        selected.len(),
        validation_report_path
    );

    let mut protocol_counts = BTreeMap::<String, usize>::new();
    let mut backend_counts = BTreeMap::<&str, usize>::new();
    for config in &selected {
        let scheme = config
            .split_once("://")
            .map(|(scheme, _)| scheme.to_ascii_lowercase())
            .unwrap_or_else(|| "unknown".to_string());
        *protocol_counts.entry(scheme).or_default() += 1;
        match light_backend(config) {
            LightBackend::SingBox => *backend_counts.entry("sing-box").or_default() += 1,
            LightBackend::Xray => *backend_counts.entry("xray").or_default() += 1,
            LightBackend::Fallback => *backend_counts.entry("fallback").or_default() += 1,
        }
    }
    let protocol_summary = protocol_counts
        .iter()
        .map(|(scheme, count)| format!("{scheme} {count}"))
        .collect::<Vec<_>>()
        .join(" | ");
    let backend_summary = backend_counts
        .iter()
        .map(|(backend, count)| format!("{backend} {count}"))
        .collect::<Vec<_>>()
        .join(" | ");
    println!(
        "[INFO] [Light] Distribution | Protocols: {} | Backends: {}",
        if protocol_summary.is_empty() {
            "none"
        } else {
            protocol_summary.as_str()
        },
        if backend_summary.is_empty() {
            "none"
        } else {
            backend_summary.as_str()
        }
    );

    persist_light_result(
        &output,
        &consumer_compatibility_results,
        &selected,
        &discovery_candidates,
        &xray,
        &singbox,
        workers,
        history_path,
        &history,
        &final_attempts,
        &final_metadata,
        &global_metadata,
        &precheck_observation_evidence,
        &stability_observation_evidence,
        &stream_observation_evidence,
        &precheck_tested,
        &precheck_reused,
        &stability_tested,
        &stability_verified,
        &full_path_tested,
        &transfer_verified,
        &stream_tested,
        &stream_verified,
        &speed_ranking_scores,
    )
    .await?;
    let mut fully_validated = HashSet::new();
    for config in stream_verified.keys() {
        if final_metadata.contains_key(config) && stability_verified.contains_key(config) {
            fully_validated.insert(config.clone());
        }
    }
    persist_candidate_ledger(
        LIGHT_CANDIDATE_LEDGER_PATH,
        &mut candidate_ledger,
        &fully_validated,
        run_timestamp,
    )?;
    println!(
        "[INFO] [Light] Validation result | Selected: {}/{} | New: {} | Revalidation expired: {} | Recently revalidated: {} | Fresh families: {} | HTTP precheck: {} | 1 MiB stability: {}/{} | 9 MiB sustained: {}/{}",
        selected.len(),
        selection_limit,
        selected_new_candidates,
        selected_expired_candidates,
        selected_revalidated_count,
        fresh_family_selected,
        final_metadata.len(),
        stability_verified.len(),
        stability_tested.len(),
        transfer_verified.len(),
        transfer_tested.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        active_revalidated_fingerprints, adaptive_discovery_batch_size, adaptive_recheck_limit,
        adaptive_stability_pool_target, adaptive_stability_target,
        append_observation_run_id_suffix,
        adaptive_strict_validation_target, adaptive_transfer_test_limit,
        adjust_discovery_batch_for_yield, adjust_transfer_workers,
        classify_candidate_validation_stage, classify_light_stage, discovery_downstream_progressed,
        endpoint, final_publication_limit, has_disabled_tls_verification, history_fingerprint,
        initial_transfer_target_states, interleave_repeat_candidates, light_backend,
        light_training_features, light_validation_report_configuration,
        mirror_sustained_stream_results, normalize_light_config, observation_fingerprint,
        persist_candidate_ledger, rank_discovery_candidates, recheck_exploration_limit,
        select_current_publication, select_observation_sample, select_recheck_candidates,
        select_stability_test_batch, select_transfer_target, select_verified_configs,
        select_verified_configs_with_freshness_quota, select_verified_configs_with_repeat_cap,
        selection_additional_potential_count, selection_eligible_count, selection_potential_count,
        selection_rejection_counts, should_quarantine_transfer_target, singbox_qualified_metadata,
        sort_by_measured_stream_speed, stability_followup_candidates_by_age,
        stream_selection_count, strict_validation_batch_limit, strict_validation_target,
        transfer_target_batch_limit, transfer_validation_target, update_transfer_target_state,
        AdaptiveStrictValidationInputs, CandidateValidationEvidence, EvidenceKind, FailureCategory,
        LightBackend, ObservationOutcome, ProxyMetrics, SpeedRankingScores, TargetHealth,
        TargetHealthEvidence, TransferConcurrencyState, TransferTargetState,
        FINAL_TRANSFER_INITIAL_WORKERS, FINAL_TRANSFER_WORKERS, LIGHT_STRICT_VALIDATION_TARGETS,
        LIGHT_TRANSFER_STABILITY_BYTES, PRIMARY_TARGET, STABILITY_FOLLOWUP_BUDGET,
        STABILITY_FOLLOWUP_MAX_AGE_SECS, STABILITY_FOLLOWUP_MIN_AGE_SECS,
        STREAM_CONTINUITY_SEGMENTS, STREAM_CONTINUITY_SEGMENT_BYTES, STRICT_OBSERVATION_BUDGET,
        STRICT_OBSERVATION_TIMEOUT_SECS, STRICT_OBSERVATION_WORKERS_MAX,
    };
    use crate::{split_new_and_expired_published_candidates, HistoryEntry};
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine;
    use serde_json::Value;
    use std::collections::{HashMap, HashSet};

    #[test]
    fn stability_followup_run_id_isolated_from_pipeline_stage_group() {
        assert_eq!(
            append_observation_run_id_suffix("12345_1", "stability_followup").unwrap(),
            "12345_1_stability_followup"
        );
        assert!(append_observation_run_id_suffix("12345_1", "stability/followup").is_err());
        assert!(append_observation_run_id_suffix(&"x".repeat(64), "stability_followup").is_err());
    }

    #[test]
    fn stability_followup_uses_reconnect_result_not_the_overall_strict_result() {
        let healthy_target = super::TargetHealthEvidence {
            health: TargetHealth::Healthy,
            target_count: 2,
            target_success_count: 2,
            unavailable_count: 0,
            unknown_count: 0,
            rate_limited_count: 0,
            target_identity: None,
        };
        let evidence = super::CandidateValidationEvidence {
            metrics: None,
            passed: false,
            failure_category: Some(FailureCategory::TlsFailure),
            attempts: 6,
            successes: 2,
            bytes_transferred: 0,
            duration_ms: 0.0,
            reconnect_attempted: true,
            reconnect_metrics: Some(ProxyMetrics {
                successes: 1,
                attempts: 1,
                median_ms: 25.0,
                min_ms: 25.0,
                jitter_ms: 0.0,
                throughput_kbps: 0.0,
                successful_targets: vec![super::LIGHT_STRICT_VALIDATION_TARGETS[0].to_string()],
            }),
            reconnect_failure_category: None,
            reconnect_bytes_transferred: 1024,
            reconnect_duration_ms: 80.0,
            probe_attempts: Vec::new(),
        };
        let strict =
            super::classify_candidate_validation_stage(Some(&evidence), &healthy_target, false);
        let reconnect =
            super::classify_candidate_validation_stage(Some(&evidence), &healthy_target, true);
        assert_eq!(strict.outcome, ObservationOutcome::Fail);
        assert_eq!(reconnect.outcome, ObservationOutcome::Pass);
    }

    #[test]
    fn strict_probe_attempts_are_persisted_with_hashed_targets_and_typed_outcomes() {
        use proxyrift::observation_v2::{
            ObservationKey, ObservationStage, ObservationStore, ProbeProfile,
        };
        use proxyrift::validator::ProbeAttemptEvidence;
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base_path = std::env::temp_dir().join(format!(
            "proxyrift-probe-attempt-observation-{}-{nonce}.jsonl",
            std::process::id()
        ));
        let key = ObservationKey::from_secret(&"probe-attempt-test-key-".repeat(2)).unwrap();
        let store = ObservationStore::with_key(&base_path, key).unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let config =
            "vless://private-user:private-password@proxy-secret.invalid:443?token=private-token";
        let target_pass = "https://target-pass-secret.invalid/probe?key=raw-target-pass-token";
        let target_fail = "https://target-fail-secret.invalid/probe?key=raw-target-fail-token";
        let target_reconnect =
            "https://target-reconnect-secret.invalid/probe?key=raw-target-reconnect-token";
        let attempts = [
            ProbeAttemptEvidence {
                attempt_index: 1,
                target: target_pass.to_string(),
                reconnect: false,
                passed: true,
                failure_category: None,
                latency_ms: Some(12.5),
                bytes_transferred: 1024,
                duration_ms: 20.0,
            },
            ProbeAttemptEvidence {
                attempt_index: 2,
                target: target_fail.to_string(),
                reconnect: false,
                passed: false,
                failure_category: Some(FailureCategory::TlsFailure),
                latency_ms: None,
                bytes_transferred: 0,
                duration_ms: 8.5,
            },
            ProbeAttemptEvidence {
                attempt_index: 3,
                target: target_reconnect.to_string(),
                reconnect: true,
                passed: true,
                failure_category: None,
                latency_ms: Some(21.0),
                bytes_transferred: 512,
                duration_ms: 24.0,
            },
        ];
        let records = attempts
            .iter()
            .map(|attempt| {
                super::create_light_probe_attempt_observation_record(
                    &store,
                    config,
                    Some("https://source-secret.invalid/subscription"),
                    "controlled-run-1",
                    now,
                    super::ObservationBackend::SingBox,
                    ObservationStage::StrictValidation,
                    None,
                    attempt,
                    None,
                )
            })
            .collect::<Result<Vec<_>, _>>()
            .unwrap();

        assert_eq!(store.append(records, now).unwrap(), 3);
        let stored = store.read(now).unwrap();
        assert_eq!(stored.len(), 3);
        proxyrift::observation_v2::validate_stage_transitions(&stored).unwrap();

        let passed = stored
            .iter()
            .find(|record| record.attempt_index == 1)
            .unwrap();
        assert_eq!(passed.stage, ObservationStage::StrictValidation);
        assert_eq!(passed.outcome, ObservationOutcome::Pass);
        assert_eq!(passed.target_health, TargetHealth::NotEvaluated);
        assert_eq!(passed.attempts, 1);
        assert_eq!(passed.successes, 1);
        assert_eq!(passed.median_latency_ms, Some(12.5));
        assert_eq!(passed.bytes_transferred, Some(1024));
        assert_eq!(passed.duration_ms, Some(20.0));
        assert_eq!(
            passed.target_fingerprint,
            Some(store.key().target_fingerprint(target_pass).unwrap())
        );

        let failed = stored
            .iter()
            .find(|record| record.attempt_index == 2)
            .unwrap();
        assert_eq!(failed.stage, ObservationStage::StrictValidation);
        assert_eq!(failed.outcome, ObservationOutcome::Unknown);
        assert_eq!(failed.target_health, TargetHealth::Unknown);
        assert_eq!(failed.failure_category, Some(FailureCategory::TlsFailure));
        assert_eq!(failed.attempts, 1);
        assert_eq!(failed.successes, 0);
        assert_eq!(failed.bytes_transferred, Some(0));

        let reconnect = stored
            .iter()
            .find(|record| record.attempt_index == 3)
            .unwrap();
        assert_eq!(reconnect.stage, ObservationStage::Reconnect);
        assert_eq!(reconnect.probe_profile, Some(ProbeProfile::Reconnect));
        assert_eq!(reconnect.outcome, ObservationOutcome::Pass);
        assert_eq!(reconnect.bytes_transferred, Some(512));
        assert_eq!(
            reconnect.target_fingerprint,
            Some(store.key().target_fingerprint(target_reconnect).unwrap())
        );

        let serialized = serde_json::to_string(&stored).unwrap();
        for marker in [
            "target-pass-secret",
            "raw-target-pass-token",
            "target-fail-secret",
            "raw-target-fail-token",
            "target-reconnect-secret",
            "raw-target-reconnect-token",
            "proxy-secret.invalid",
            "private-password",
            "source-secret.invalid",
        ] {
            assert!(!serialized.contains(marker));
        }
        assert!(stored
            .iter()
            .all(|record| store.key().verify_record(record).is_ok()));
        let _ = std::fs::remove_file(store.path());
    }

    #[test]
    fn light_stage_classifier_preserves_all_five_observation_outcomes() {
        let healthy = TargetHealthEvidence {
            health: TargetHealth::Healthy,
            target_count: 3,
            target_success_count: 3,
            unavailable_count: 0,
            unknown_count: 0,
            rate_limited_count: 0,
            target_identity: None,
        };
        let unavailable = TargetHealthEvidence {
            health: TargetHealth::Unavailable,
            target_count: 3,
            target_success_count: 0,
            unavailable_count: 3,
            unknown_count: 0,
            rate_limited_count: 1,
            target_identity: None,
        };
        let unknown = TargetHealthEvidence {
            health: TargetHealth::Unknown,
            target_count: 3,
            target_success_count: 1,
            unavailable_count: 0,
            unknown_count: 2,
            rate_limited_count: 0,
            target_identity: None,
        };

        assert_eq!(
            classify_light_stage(true, true, &healthy).outcome,
            ObservationOutcome::Pass
        );
        let failed = classify_light_stage(true, false, &healthy);
        assert_eq!(failed.outcome, ObservationOutcome::Fail);
        assert_eq!(
            failed.failure_category,
            Some(FailureCategory::HardValidationFailed)
        );
        let not_tested = classify_light_stage(false, false, &healthy);
        assert_eq!(not_tested.outcome, ObservationOutcome::NotTested);
        assert_eq!(not_tested.failure_category, None);
        let target_unavailable = classify_light_stage(true, false, &unavailable);
        assert_eq!(
            target_unavailable.outcome,
            ObservationOutcome::TargetUnavailable
        );
        assert_eq!(
            target_unavailable.failure_category,
            Some(FailureCategory::TargetUnavailable)
        );
        let unresolved = classify_light_stage(true, false, &unknown);
        assert_eq!(unresolved.outcome, ObservationOutcome::Unknown);
        assert_eq!(
            unresolved.failure_category,
            Some(FailureCategory::MeasurementError)
        );
    }

    #[test]
    fn detailed_shadow_classifier_preserves_partial_and_reconnect_evidence() {
        let healthy = TargetHealthEvidence {
            health: TargetHealth::Healthy,
            target_count: 2,
            target_success_count: 2,
            unavailable_count: 0,
            unknown_count: 0,
            rate_limited_count: 0,
            target_identity: None,
        };
        let absent = classify_candidate_validation_stage(None, &healthy, false);
        assert_eq!(absent.outcome, ObservationOutcome::NotTested);
        let partial = CandidateValidationEvidence {
            metrics: Some(ProxyMetrics {
                successes: 2,
                attempts: 6,
                median_ms: 42.0,
                min_ms: 37.0,
                jitter_ms: 2.0,
                throughput_kbps: 0.0,
                successful_targets: vec![PRIMARY_TARGET.to_string()],
            }),
            passed: false,
            failure_category: Some(FailureCategory::TlsFailure),
            attempts: 6,
            successes: 2,
            bytes_transferred: 8192,
            duration_ms: 500.0,
            reconnect_attempted: true,
            reconnect_metrics: None,
            reconnect_failure_category: Some(FailureCategory::TlsFailure),
            reconnect_bytes_transferred: 0,
            reconnect_duration_ms: 73.0,
            probe_attempts: Vec::new(),
        };
        let partial_stage = classify_candidate_validation_stage(Some(&partial), &healthy, false);
        assert_eq!(partial_stage.outcome, ObservationOutcome::Fail);
        assert_eq!(
            partial_stage.failure_category,
            Some(FailureCategory::TlsFailure)
        );
        let measurement_error = CandidateValidationEvidence {
            failure_category: Some(FailureCategory::MeasurementError),
            ..partial.clone()
        };
        assert_eq!(
            classify_candidate_validation_stage(Some(&measurement_error), &healthy, false).outcome,
            ObservationOutcome::Unknown
        );
        let tls_failure = CandidateValidationEvidence {
            metrics: None,
            passed: false,
            failure_category: Some(FailureCategory::TlsFailure),
            attempts: 6,
            successes: 0,
            bytes_transferred: 0,
            duration_ms: 500.0,
            reconnect_attempted: false,
            reconnect_metrics: None,
            reconnect_failure_category: None,
            reconnect_bytes_transferred: 0,
            reconnect_duration_ms: 0.0,
            probe_attempts: Vec::new(),
        };
        let failed_stage = classify_candidate_validation_stage(Some(&tls_failure), &healthy, false);
        assert_eq!(failed_stage.outcome, ObservationOutcome::Fail);
        assert_eq!(
            failed_stage.failure_category,
            Some(FailureCategory::TlsFailure)
        );
        let core_failure = CandidateValidationEvidence {
            failure_category: Some(FailureCategory::CoreUnavailable),
            ..tls_failure.clone()
        };
        assert_eq!(
            classify_candidate_validation_stage(Some(&core_failure), &healthy, false).outcome,
            ObservationOutcome::Unknown
        );
        let malformed = CandidateValidationEvidence {
            failure_category: Some(FailureCategory::MalformedConfig),
            attempts: 0,
            ..tls_failure.clone()
        };
        let malformed_stage =
            classify_candidate_validation_stage(Some(&malformed), &healthy, false);
        assert_eq!(malformed_stage.outcome, ObservationOutcome::Fail);
        assert_eq!(
            malformed_stage.failure_category,
            Some(FailureCategory::MalformedConfig)
        );
        assert_eq!(
            classify_candidate_validation_stage(Some(&partial), &healthy, true).outcome,
            ObservationOutcome::Fail
        );
        let ambiguous_reconnect = CandidateValidationEvidence {
            reconnect_failure_category: Some(FailureCategory::MeasurementIncomplete),
            ..partial.clone()
        };
        assert_eq!(
            classify_candidate_validation_stage(Some(&ambiguous_reconnect), &healthy, true).outcome,
            ObservationOutcome::Unknown
        );
        let reconnect_pass = CandidateValidationEvidence {
            reconnect_metrics: Some(ProxyMetrics {
                successes: 1,
                attempts: 1,
                median_ms: 55.0,
                min_ms: 55.0,
                jitter_ms: 0.0,
                throughput_kbps: 0.0,
                successful_targets: vec![PRIMARY_TARGET.to_string()],
            }),
            ..partial
        };
        assert_eq!(
            classify_candidate_validation_stage(Some(&reconnect_pass), &healthy, true).outcome,
            ObservationOutcome::Pass
        );
    }

    #[test]
    fn shadow_observation_sample_covers_the_discovery_pool_with_diversity() {
        let candidates = (0..80)
            .map(|index| {
                format!("vless://00000000-0000-0000-0000-{index:012x}@node-{index}.example:443")
            })
            .collect::<Vec<_>>();
        let first = select_observation_sample(&candidates, 32, 12345);
        let second = select_observation_sample(&candidates, 32, 12345);
        let endpoints = first
            .iter()
            .filter_map(|config| endpoint(config))
            .collect::<HashSet<_>>();

        assert_eq!(first.len(), 32);
        assert_eq!(first, second);
        assert_eq!(first.iter().collect::<HashSet<_>>().len(), first.len());
        assert_eq!(endpoints.len(), first.len());
        assert!(first.iter().all(|config| candidates.contains(config)));
    }

    #[test]
    fn stability_followups_require_a_matching_cross_run_base_and_delay() {
        use proxyrift::observation_v2::{
            Backend as ObservationBackend, ObservationInput, ObservationKey, ObservationMetadata,
            ObservationStage, ObservationStore, ProbeProfile, TargetProfile, VALIDATOR_VERSION,
        };
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "proxyrift-stability-followup-{}-{nonce}.jsonl",
            std::process::id()
        ));
        let key = ObservationKey::from_secret(&"stability-followup-test-key-".repeat(2)).unwrap();
        let store = ObservationStore::with_key(&path, key).unwrap();
        let now = 1_800_000_000u64;
        let config = "vless://00000000-0000-0000-0000-000000000001@stable-node.example:443";
        let source_identity = "stable-source-identity";
        let base = store
            .create_record_with_metadata(
                ObservationInput {
                    config,
                    source_identity: Some(source_identity),
                    target_identity: Some(PRIMARY_TARGET),
                    pipeline_version: Some("2"),
                    validator_version: Some(VALIDATOR_VERSION),
                    model_version: None,
                    target_version: None,
                    probe_profile: Some(ProbeProfile::SustainedStream9MiB),
                    run_id: Some("base-run_1"),
                    observed_at: now - 2 * 60 * 60,
                    attempt_index: 0,
                    stage: ObservationStage::SustainedStream9MiB,
                    outcome: ObservationOutcome::Pass,
                    target_profile: TargetProfile::SustainedStreamTargetPool,
                    target_health: TargetHealth::Healthy,
                    backend: Some(ObservationBackend::SingBox),
                    failure_category: None,
                    attempts: 1,
                    successes: 1,
                    median_latency_ms: Some(50.0),
                    jitter_ms: Some(0.0),
                    throughput_kbps: Some(12_000.0),
                    bytes_transferred: Some(9 * 1024 * 1024),
                    duration_ms: Some(6_000.0),
                },
                ObservationMetadata {
                    evidence_kind: Some(EvidenceKind::DirectProbe),
                    target_count: Some(1),
                    target_success_count: Some(1),
                    ..ObservationMetadata::default()
                },
            )
            .unwrap();
        let source_identities = HashMap::from([(config.to_string(), source_identity.to_string())]);
        let records = vec![base.clone()];
        let prior_reconnect = store
            .create_record_with_metadata(
                ObservationInput {
                    config,
                    source_identity: Some(source_identity),
                    target_identity: Some(PRIMARY_TARGET),
                    pipeline_version: Some("2"),
                    validator_version: Some(VALIDATOR_VERSION),
                    model_version: None,
                    target_version: None,
                    probe_profile: Some(ProbeProfile::Reconnect),
                    run_id: Some("prior-followup-run"),
                    observed_at: now - 60 * 60,
                    attempt_index: 0,
                    stage: ObservationStage::Reconnect,
                    outcome: ObservationOutcome::Pass,
                    target_profile: TargetProfile::SustainedStreamTargetPool,
                    target_health: TargetHealth::Healthy,
                    backend: Some(ObservationBackend::SingBox),
                    failure_category: None,
                    attempts: 1,
                    successes: 1,
                    median_latency_ms: Some(50.0),
                    jitter_ms: Some(0.0),
                    throughput_kbps: None,
                    bytes_transferred: None,
                    duration_ms: None,
                },
                ObservationMetadata {
                    evidence_kind: Some(EvidenceKind::DirectProbe),
                    target_count: Some(1),
                    target_success_count: Some(1),
                    ..ObservationMetadata::default()
                },
            )
            .unwrap();
        let completed_records = vec![base, prior_reconnect];

        let eligible = stability_followup_candidates_by_age(
            &[config.to_string()],
            &source_identities,
            &store,
            &records,
            now,
            "followup-run_1",
            STABILITY_FOLLOWUP_MIN_AGE_SECS..=STABILITY_FOLLOWUP_MAX_AGE_SECS,
        );
        assert_eq!(eligible, vec![(config.to_string(), 2 * 60 * 60)]);

        let already_followed_up = stability_followup_candidates_by_age(
            &[config.to_string()],
            &source_identities,
            &store,
            &completed_records,
            now,
            "next-followup-run",
            STABILITY_FOLLOWUP_MIN_AGE_SECS..=STABILITY_FOLLOWUP_MAX_AGE_SECS,
        );
        assert!(already_followed_up.is_empty());

        let same_run = stability_followup_candidates_by_age(
            &[config.to_string()],
            &source_identities,
            &store,
            &records,
            now,
            "base-run_1",
            STABILITY_FOLLOWUP_MIN_AGE_SECS..=STABILITY_FOLLOWUP_MAX_AGE_SECS,
        );
        assert!(same_run.is_empty());

        let stale = stability_followup_candidates_by_age(
            &[config.to_string()],
            &source_identities,
            &store,
            &records,
            now,
            "followup-run_1",
            3 * 60 * 60..=STABILITY_FOLLOWUP_MAX_AGE_SECS,
        );
        assert!(stale.is_empty());

        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn strict_observation_uses_two_small_independent_targets_and_bounded_budget() {
        assert_eq!(LIGHT_STRICT_VALIDATION_TARGETS.len(), 2);
        assert_eq!(
            LIGHT_STRICT_VALIDATION_TARGETS[0],
            proxyrift::validator::PRIMARY_TARGET
        );
        assert_eq!(
            LIGHT_STRICT_VALIDATION_TARGETS[1],
            proxyrift::validator::GOOGLE_GENERATE_204_TARGET
        );
        assert_eq!(STRICT_OBSERVATION_BUDGET, 32);
        assert_eq!(STABILITY_FOLLOWUP_BUDGET, 24);
        assert_eq!(STRICT_OBSERVATION_WORKERS_MAX, 4);
        assert_eq!(STRICT_OBSERVATION_TIMEOUT_SECS, 5.0);
    }

    #[test]
    fn history_records_full_path_pass_and_failure_results() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "proxyrift-history-{}-{now}.json",
            std::process::id()
        ));
        let passed_config =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443".to_string();
        let failed_config =
            "vless://00000000-0000-0000-0000-000000000002@example.com:443".to_string();
        let tested = HashSet::from([passed_config.clone(), failed_config.clone()]);
        let passed = HashMap::from([(
            passed_config.clone(),
            ProxyMetrics {
                successes: 1,
                attempts: 1,
                median_ms: 50.0,
                min_ms: 50.0,
                jitter_ms: 0.0,
                throughput_kbps: 1_000.0,
                successful_targets: Vec::new(),
            },
        )]);

        super::persist_history(path.to_str().unwrap(), &HashMap::new(), &tested, &passed).unwrap();

        let document: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let entries = document["entries"].as_object().unwrap();
        let passed_entry = entries.get(&history_fingerprint(&passed_config)).unwrap();
        let failed_entry = entries.get(&history_fingerprint(&failed_config)).unwrap();

        assert_eq!(document["version"], 2);
        assert_eq!(passed_entry["checks"], 1);
        assert_eq!(passed_entry["passes"], 1);
        assert_eq!(failed_entry["checks"], 1);
        assert_eq!(failed_entry["passes"], 0);

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn ignores_history_with_legacy_pass_semantics() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "proxyrift-legacy-history-{}-{now}.json",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"{"version":1,"entries":{"legacy":{"checks":5,"passes":5,"last_seen":9999999999}}}"#,
        )
        .unwrap();

        assert!(super::load_history(path.to_str().unwrap())
            .unwrap()
            .is_empty());

        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn light_validation_report_does_not_claim_publication() {
        let metrics = ProxyMetrics {
            successes: 1,
            attempts: 1,
            median_ms: 50.0,
            min_ms: 45.0,
            jitter_ms: 1.0,
            throughput_kbps: 1_000.0,
            successful_targets: vec!["https://example.com/".to_string()],
        };
        let entry = light_validation_report_configuration(
            "vless://00000000-0000-0000-0000-000000000001@example.com:443",
            Some(&metrics),
            Some(&metrics),
            &SpeedRankingScores::default(),
        )
        .expect("valid metrics should produce a validation report entry");

        assert_eq!(entry["validation_passed"], true);
        assert!(entry.get("published").is_none());
    }

    #[test]
    fn final_stream_ranking_prefers_measured_throughput_over_history() {
        let mut metrics = HashMap::new();
        metrics.insert(
            "slow".to_string(),
            ProxyMetrics {
                successes: 1,
                attempts: 1,
                median_ms: 4_000.0,
                min_ms: 3_900.0,
                jitter_ms: 20.0,
                throughput_kbps: 7_000.0,
                successful_targets: Vec::new(),
            },
        );
        metrics.insert(
            "fast".to_string(),
            ProxyMetrics {
                successes: 1,
                attempts: 1,
                median_ms: 8_000.0,
                min_ms: 7_900.0,
                jitter_ms: 100.0,
                throughput_kbps: 22_000.0,
                successful_targets: Vec::new(),
            },
        );
        metrics.insert(
            "fastest".to_string(),
            ProxyMetrics {
                successes: 1,
                attempts: 1,
                median_ms: 9_000.0,
                min_ms: 8_900.0,
                jitter_ms: 200.0,
                throughput_kbps: 35_000.0,
                successful_targets: Vec::new(),
            },
        );
        let mut configs = vec![
            "slow".to_string(),
            "fast".to_string(),
            "fastest".to_string(),
        ];
        sort_by_measured_stream_speed(&mut configs, &metrics);
        assert_eq!(configs, vec!["fastest", "fast", "slow"]);
    }

    #[test]
    fn recently_revalidated_candidates_are_limited_to_twenty_percent_of_test_order() {
        let candidates = (0..20)
            .map(|index| format!("vless://uuid@node{index}.example:443?security=tls"))
            .collect::<Vec<_>>();
        let repeats = candidates
            .iter()
            .take(4)
            .map(|config| history_fingerprint(config))
            .collect::<HashSet<_>>();
        let (ordered, repeats_scheduled) = interleave_repeat_candidates(&candidates, &repeats);
        assert_eq!(ordered.len(), 20);
        assert_eq!(repeats_scheduled, 4);
        assert_eq!(
            ordered
                .iter()
                .filter(|config| repeats.contains(&history_fingerprint(config)))
                .count(),
            4
        );
        for prefix_len in 1..=ordered.len() {
            let repeated = ordered[..prefix_len]
                .iter()
                .filter(|config| repeats.contains(&history_fingerprint(config)))
                .count();
            assert!(
                repeated <= prefix_len / 5,
                "repeat quota exceeded in first {prefix_len} tests"
            );
        }
    }

    #[test]
    fn recent_reuse_requires_current_subscription_and_age_strictly_under_24_hours() {
        let now = 1_800_000_u64;
        let ledger = HashMap::from([
            ("active-recent".to_string(), now - 120),
            ("active-exactly-24h".to_string(), now - 86_400),
            ("not-active".to_string(), now - 120),
            ("future".to_string(), now + 1),
        ]);
        let active = HashSet::from([
            "active-recent".to_string(),
            "active-exactly-24h".to_string(),
            "future".to_string(),
        ]);
        assert_eq!(
            active_revalidated_fingerprints(&ledger, &active, now),
            HashSet::from(["active-recent".to_string()])
        );
    }

    #[test]
    fn publication_does_not_exceed_twenty_percent_revalidated_items() {
        let configs = (0..10)
            .map(|index| format!("vless://uuid@host{index}.example:443?security=tls&mode={index}"))
            .collect::<Vec<_>>();
        let repeats = configs
            .iter()
            .take(5)
            .map(|config| history_fingerprint(config))
            .collect::<HashSet<_>>();
        let (selected, fresh_count) =
            select_verified_configs_with_repeat_cap(&configs, &repeats, &HashSet::new(), 10, 1, 3);
        assert_eq!(selected.len(), 6);
        assert_eq!(fresh_count, 5);
        let revalidated = selected
            .iter()
            .filter(|config| repeats.contains(&history_fingerprint(config)))
            .count();
        assert!(revalidated <= selected.len() / 5);
    }

    #[test]
    fn candidate_ledger_writes_only_recent_hashed_fully_validated_identities() {
        let path = format!(
            "{}/proxyrift-ledger-{}.json",
            std::env::temp_dir().display(),
            std::process::id()
        );
        let mut ledger = HashMap::from([("expired".to_string(), 1_u64)]);
        let now = 200_000_u64;
        let validated = HashSet::from(["vless://uuid@valid.example:443?security=tls".to_string()]);
        persist_candidate_ledger(&path, &mut ledger, &validated, now)
            .expect("persist candidate ledger");
        let body = std::fs::read_to_string(&path).expect("read candidate ledger");
        let json: serde_json::Value = serde_json::from_str(&body).expect("parse ledger");
        assert_eq!(json["retention_seconds"].as_u64(), Some(86_400));
        assert_eq!(json["entries"].as_array().unwrap().len(), 1);
        assert_eq!(json["entries"][0]["validated_at"].as_u64(), Some(now));
        assert_eq!(json["entries"][0]["config_id"].as_str().unwrap().len(), 32);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn staged_light_transfer_requires_ten_mib_before_publication() {
        const MIB: usize = 1_048_576;
        assert_eq!(LIGHT_TRANSFER_STABILITY_BYTES, MIB);
        assert_eq!(STREAM_CONTINUITY_SEGMENTS, 9);
        assert_eq!(STREAM_CONTINUITY_SEGMENT_BYTES, MIB);
        assert_eq!(
            LIGHT_TRANSFER_STABILITY_BYTES
                + STREAM_CONTINUITY_SEGMENTS * STREAM_CONTINUITY_SEGMENT_BYTES,
            10 * MIB
        );
    }

    #[test]
    fn publishable_stream_results_match_the_sustained_transfer_gate() {
        let passing = "vless://ok@example.net:443".to_string();
        let failed = "vless://failed@example.org:443".to_string();
        let metrics = ProxyMetrics {
            successes: 1,
            attempts: 1,
            median_ms: 10.0,
            min_ms: 10.0,
            jitter_ms: 0.0,
            throughput_kbps: 1000.0,
            successful_targets: Vec::new(),
        };
        let transfer_tested = HashSet::from([passing.clone(), failed.clone()]);
        let transfer_verified = HashMap::from([(passing.clone(), metrics)]);
        let mut stream_tested = HashSet::new();
        let mut stream_verified = HashMap::new();

        let passed = mirror_sustained_stream_results(
            &transfer_tested,
            &transfer_verified,
            &mut stream_tested,
            &mut stream_verified,
        );

        assert_eq!(passed, 1);
        assert_eq!(stream_tested, transfer_tested);
        assert_eq!(
            stream_verified.keys().cloned().collect::<HashSet<_>>(),
            HashSet::from([passing])
        );
        assert!(!stream_verified.contains_key(&failed));
    }

    #[test]
    fn discovery_batch_expands_when_selectable_yield_stalls() {
        assert_eq!(
            adjust_discovery_batch_for_yield(300, 250, 0, 250, 8000),
            500
        );
        assert_eq!(
            adjust_discovery_batch_for_yield(300, 500, 0, 500, 8000),
            600
        );
        assert_eq!(
            adjust_discovery_batch_for_yield(300, 250, 3, 250, 8000),
            300
        );
        assert_eq!(adjust_discovery_batch_for_yield(300, 600, 0, 600, 120), 120);
        assert_eq!(adjust_discovery_batch_for_yield(300, 250, 0, 250, 0), 0);
    }

    #[test]
    fn fresh_families_reach_the_target_before_recent_families() {
        let configs = (0..10)
            .map(|index| format!("vless://id{index}@node{index}.example.com:443"))
            .collect::<Vec<_>>();
        let recent_families = configs[..3]
            .iter()
            .map(|config| super::family_key(config))
            .collect::<HashSet<_>>();

        let (selected, fresh_selected) =
            select_verified_configs_with_freshness_quota(&configs, &recent_families, 8, 1, 3);

        assert_eq!(selected.len(), 8);
        assert_eq!(fresh_selected, 6);
    }

    #[test]
    fn final_publication_respects_target_when_stream_batch_overshoots() {
        let configs = (0..143)
            .map(|index| format!("vless://id{index}@node{index}.example.com:443"))
            .collect::<Vec<_>>();
        let recent_families = HashSet::new();
        let publication_limit = final_publication_limit(130);

        assert_eq!(publication_limit, 130);
        let (selected, fresh_selected) = select_verified_configs_with_freshness_quota(
            &configs,
            &recent_families,
            publication_limit,
            1,
            3,
        );
        assert_eq!(selected.len(), 130);
        assert_eq!(fresh_selected, 130);
    }

    #[test]
    fn publication_target_counts_exact_repeat_cap_selection() {
        let metrics = ProxyMetrics {
            successes: 3,
            attempts: 3,
            median_ms: 20.0,
            min_ms: 10.0,
            jitter_ms: 1.0,
            throughput_kbps: 100.0,
            successful_targets: Vec::new(),
        };
        let configs = (0..200)
            .map(|index| format!("vless://id{index}@node{index}.example.com:443?path=%2F{index}"))
            .collect::<Vec<_>>();
        let repeats = configs[150..]
            .iter()
            .map(|config| history_fingerprint(config))
            .collect::<HashSet<_>>();
        let verified = configs
            .iter()
            .cloned()
            .map(|config| (config, metrics.clone()))
            .collect::<HashMap<_, _>>();
        let (selected, fresh) =
            select_current_publication(&verified, &repeats, &HashSet::new(), 200, 1, 3);
        assert_eq!(selected.len(), 187);
        assert_eq!(fresh, 150);

        let configs = (0..213)
            .map(|index| format!("vless://id{index}@node{index}.example.com:443?path=%2F{index}"))
            .collect::<Vec<_>>();
        let repeats = configs[163..]
            .iter()
            .map(|config| history_fingerprint(config))
            .collect::<HashSet<_>>();
        let verified = configs
            .iter()
            .cloned()
            .map(|config| (config, metrics.clone()))
            .collect::<HashMap<_, _>>();
        let (selected, fresh) =
            select_current_publication(&verified, &repeats, &HashSet::new(), 200, 1, 3);
        assert_eq!(selected.len(), 200);
        assert_eq!(fresh, 163);
    }

    #[test]
    fn new_and_revalidation_expired_published_candidates_are_counted_separately() {
        let new_candidate = "vless://new@new.example:443".to_string();
        let historical_candidate = "vless://known@known.example:443".to_string();
        let cohort_candidate = "vless://cohort@old.example:443".to_string();
        let selected = vec![
            new_candidate.clone(),
            historical_candidate.clone(),
            cohort_candidate.clone(),
        ];
        let history = HashMap::from([(
            history_fingerprint(&historical_candidate),
            HistoryEntry {
                checks: 1,
                passes: 1,
                last_seen: 100,
            },
        )]);
        let cohorts = vec![vec![cohort_candidate.clone()]];

        let (new_count, expired_count) =
            split_new_and_expired_published_candidates(&selected, 3, &history, &cohorts);

        assert_eq!(new_count, 1);
        assert_eq!(expired_count, 2);
        assert_eq!(new_count + expired_count, 3);
    }

    #[test]
    fn stream_pool_early_exit_uses_final_diversity_selection() {
        let configs = [
            "vless://a@example.com:443".to_string(),
            "vless://b@example.net:443".to_string(),
        ];
        let metrics = ProxyMetrics {
            successes: 3,
            attempts: 3,
            median_ms: 20.0,
            min_ms: 10.0,
            jitter_ms: 1.0,
            throughput_kbps: 100.0,
            successful_targets: Vec::new(),
        };
        let stream_verified = configs
            .iter()
            .cloned()
            .map(|config| (config, metrics.clone()))
            .collect::<HashMap<_, _>>();
        let recent_families = HashSet::new();
        let positions = HashMap::new();
        let history = HashMap::new();

        assert_eq!(
            stream_selection_count(
                &stream_verified,
                &recent_families,
                &positions,
                &history,
                2,
                1,
                3,
            ),
            2
        );
        assert_eq!(
            stream_selection_count(
                &stream_verified,
                &recent_families,
                &positions,
                &history,
                3,
                1,
                3,
            ),
            2
        );
    }

    #[test]
    fn transfer_target_selection_fails_over_across_four_external_hosts() {
        let mut states = vec![
            TransferTargetState::default();
            proxyrift::validator::STRICT_THROUGHPUT_TARGETS.len()
        ];
        assert_eq!(states.len(), 4);
        assert_eq!(select_transfer_target(&states), Some(0));
        states[0].quarantined = true;
        assert_eq!(select_transfer_target(&states), Some(1));
        states[1].quarantined = true;
        assert_eq!(select_transfer_target(&states), Some(2));
        states[2].quarantined = true;
        assert_eq!(select_transfer_target(&states), Some(3));
        states[3].quarantined = true;
        assert_eq!(select_transfer_target(&states), None);

        let targets = proxyrift::validator::STRICT_THROUGHPUT_TARGETS;
        assert!(targets.contains(&proxyrift::validator::STRICT_THROUGHPUT_TARGET));
        assert!(targets.contains(&proxyrift::validator::WOBCOM_SPEEDTEST_100MB_TARGET));
        assert!(targets.contains(&proxyrift::validator::TRUEFILESIZE_SPEEDTEST_100MB_TARGET));
        assert!(targets.contains(&proxyrift::validator::CACHEFLY_SPEEDTEST_100MB_TARGET));
        assert_eq!(
            proxyrift::validator::STRICT_THROUGHPUT_TARGET,
            "https://speedtest2.serverius.net/files/100mb.bin"
        );
        assert!(!targets.iter().any(|target| {
            target.contains("speed.cloudflare.com")
                || target.contains("hetzner.com")
                || target.contains("tele2.net")
        }));
    }

    #[test]
    fn quarantined_transfer_targets_stay_excluded_when_gate_restarts() {
        let target = proxyrift::validator::WOBCOM_SPEEDTEST_100MB_TARGET;
        let quarantined = HashSet::from([target.to_string()]);
        let states = initial_transfer_target_states(&quarantined);
        let index = proxyrift::validator::STRICT_THROUGHPUT_TARGETS
            .iter()
            .position(|candidate| *candidate == target)
            .expect("Wobcom endpoint is part of the transfer target pool");

        assert!(states[index].quarantined);
        assert_ne!(select_transfer_target(&states), Some(index));
    }

    #[test]
    fn rate_limit_worker_adjustment_is_isolated_per_host() {
        let mut hosts = [
            TransferConcurrencyState::default(),
            TransferConcurrencyState::default(),
        ];

        let (previous_workers, _) = hosts[0].observe(2, 8);
        assert_eq!(previous_workers, FINAL_TRANSFER_INITIAL_WORKERS);
        assert_eq!(hosts[0].workers, FINAL_TRANSFER_INITIAL_WORKERS - 1);
        assert_eq!(hosts[1].workers, FINAL_TRANSFER_INITIAL_WORKERS);
    }

    #[test]
    fn strict_validation_target_keeps_a_bounded_recheck_reserve() {
        assert_eq!(strict_validation_target(0), 0);
        assert_eq!(strict_validation_target(1), 2);
        assert_eq!(strict_validation_target(200), 240);
        assert_eq!(strict_validation_target(1000), 1064);
    }

    #[test]
    fn transfer_validation_target_adds_small_stream_reserve() {
        assert_eq!(transfer_validation_target(0), 0);
        assert_eq!(transfer_validation_target(1), 2);
        assert_eq!(transfer_validation_target(200), 210);
    }

    #[test]
    fn stability_test_batch_can_recheck_endpoint_variants() {
        let configs = vec![
            "vless://00000000-0000-0000-0000-000000000001@a.example:443?path=%2Fa".to_string(),
            "vless://00000000-0000-0000-0000-000000000002@a.example:443?path=%2Fb".to_string(),
            "vless://00000000-0000-0000-0000-000000000003@b.example:443?path=%2Fc".to_string(),
        ];

        let batch = select_stability_test_batch(&configs, &[], 3, 3, 2, 6);

        assert_eq!(batch.len(), 3);
    }

    #[test]
    fn selection_rejection_counts_explain_endpoint_and_family_caps() {
        let configs = vec![
            "vless://00000000-0000-0000-0000-000000000001@a.example:443".to_string(),
            "vless://00000000-0000-0000-0000-000000000002@a.example:443".to_string(),
            "vless://00000000-0000-0000-0000-000000000003@b.example:443".to_string(),
            "vless://00000000-0000-0000-0000-000000000004@c.example:443".to_string(),
        ];

        let (selected, endpoint_rejected, family_rejected) =
            selection_rejection_counts(&configs, 4, 1, 4);

        assert_eq!(selected, 3);
        assert_eq!(endpoint_rejected, 1);
        assert_eq!(family_rejected, 0);
    }

    #[test]
    fn selection_potential_excludes_duplicate_endpoint() {
        let selected =
            vec!["vless://00000000-0000-0000-0000-000000000001@a.example:443".to_string()];
        let duplicate_endpoint =
            "vless://00000000-0000-0000-0000-000000000002@a.example:443".to_string();
        let new_endpoint = "vless://00000000-0000-0000-0000-000000000003@b.example:443".to_string();

        assert_eq!(
            selection_additional_potential_count(&selected, &[duplicate_endpoint], 200, 1, 3),
            0
        );
        assert_eq!(
            selection_additional_potential_count(&selected, &[new_endpoint], 200, 1, 3),
            1
        );
    }

    #[test]
    fn rejects_explicit_tls_verification_bypass() {
        assert!(has_disabled_tls_verification(
            "trojan://password@example.com:443?security=tls&allowInsecure=1"
        ));
        assert!(has_disabled_tls_verification(
            "hysteria2://password@example.com:443?insecure=true"
        ));
        assert!(!has_disabled_tls_verification(
            "vless://uuid@example.com:443?security=tls&allowInsecure=0"
        ));
        assert!(!has_disabled_tls_verification(
            "vless://uuid@example.com:443?security=none"
        ));
    }

    #[test]
    fn rejects_vmess_tls_verification_bypass() {
        let payload = serde_json::json!({
            "add": "example.com",
            "port": 443,
            "id": "00000000-0000-0000-0000-000000000001",
            "tls": "tls",
            "allowInsecure": true
        });
        let encoded = STANDARD.encode(payload.to_string());
        assert!(has_disabled_tls_verification(&format!("vmess://{encoded}")));
    }

    #[test]
    fn allows_vmess_tls_with_certificate_verification() {
        let payload = serde_json::json!({
            "add": "example.com",
            "port": 443,
            "id": "00000000-0000-0000-0000-000000000001",
            "tls": "tls",
            "allowInsecure": false
        });
        let encoded = STANDARD.encode(payload.to_string());
        assert!(!has_disabled_tls_verification(&format!(
            "vmess://{encoded}"
        )));
    }

    #[test]
    fn adaptive_strict_target_uses_bounded_warmup_reserve() {
        assert_eq!(
            adaptive_strict_validation_target(AdaptiveStrictValidationInputs {
                selection_limit: 200,
                strict_verified: 0,
                strict_selectable: 0,
                transfer_tested: 0,
                transfer_passed: 0,
                stream_tested: 0,
                stream_passed: 0,
                reachable_candidates: 1000,
            }),
            240
        );
        assert_eq!(
            adaptive_strict_validation_target(AdaptiveStrictValidationInputs {
                selection_limit: 200,
                strict_verified: 200,
                strict_selectable: 200,
                transfer_tested: 15,
                transfer_passed: 12,
                stream_tested: 0,
                stream_passed: 0,
                reachable_candidates: 1000,
            }),
            240
        );
    }

    #[test]
    fn adaptive_strict_reserve_grows_in_bounded_steps_when_yield_is_low() {
        let target = adaptive_strict_validation_target(AdaptiveStrictValidationInputs {
            selection_limit: 200,
            strict_verified: 240,
            strict_selectable: 240,
            transfer_tested: 32,
            transfer_passed: 8,
            stream_tested: 16,
            stream_passed: 4,
            reachable_candidates: 1000,
        });
        assert_eq!(target, 304);
    }

    #[test]
    fn adaptive_strict_reserve_expands_for_non_selectable_strict_passes() {
        assert_eq!(
            adaptive_strict_validation_target(AdaptiveStrictValidationInputs {
                selection_limit: 200,
                strict_verified: 240,
                strict_selectable: 177,
                transfer_tested: 0,
                transfer_passed: 0,
                stream_tested: 0,
                stream_passed: 0,
                reachable_candidates: 1000,
            }),
            326
        );
    }

    #[test]
    fn adaptive_strict_reserve_counts_already_verified_candidates_as_reachable() {
        assert_eq!(
            adaptive_strict_validation_target(AdaptiveStrictValidationInputs {
                selection_limit: 200,
                strict_verified: 240,
                strict_selectable: 177,
                transfer_tested: 0,
                transfer_passed: 0,
                stream_tested: 0,
                stream_passed: 0,
                reachable_candidates: 86,
            }),
            326
        );
    }

    #[test]
    fn strict_validation_batch_never_exceeds_remaining_success_budget() {
        assert_eq!(strict_validation_batch_limit(240, 200, 350), 40);
        assert_eq!(strict_validation_batch_limit(240, 240, 350), 0);
        assert_eq!(strict_validation_batch_limit(304, 240, 350), 64);
    }

    #[test]
    fn adaptive_recheck_expands_when_yield_is_low() {
        assert_eq!(adaptive_recheck_limit(100, 500, 0, 0), 500);
        assert_eq!(adaptive_recheck_limit(100, 500, 100, 50), 250);
        assert_eq!(adaptive_recheck_limit(100, 500, 100, 20), 500);
    }

    #[test]
    fn recheck_exploration_is_capped_and_scales_with_budget() {
        assert_eq!(recheck_exploration_limit(350), 53);
        assert_eq!(recheck_exploration_limit(1000), 64);
        assert_eq!(recheck_exploration_limit(2), 1);
    }

    #[test]
    fn recheck_selection_allows_two_variants_per_endpoint() {
        let configs = vec![
            "vless://00000000-0000-0000-0000-000000000001@example.com:443".to_string(),
            "vless://00000000-0000-0000-0000-000000000002@example.com:443".to_string(),
        ];

        let (selected, explored) = select_recheck_candidates(&configs, &[], 2, 3, 0, 42);

        assert_eq!(explored, 0);
        assert_eq!(selected, configs);
    }

    #[test]
    fn recheck_selection_keeps_a_controlled_exploration_slice() {
        let configs = vec![
            "vless://a@example.com:443".to_string(),
            "vless://b@example.net:443".to_string(),
            "trojan://c@example.org:8443".to_string(),
            "vmess://d@example.dev:9443".to_string(),
            "hysteria2://e@example.io:443".to_string(),
            "socks5://f@example.xyz:1080".to_string(),
        ];

        let (selected, explored) = select_recheck_candidates(&configs, &configs, 4, 3, 2, 42);

        assert_eq!(selected.len(), 4);
        assert_eq!(explored, 2);
    }

    #[test]
    fn stability_batch_preserves_global_selection_capacity() {
        let stable_selected = vec![
            "vless://a@example.com:443".to_string(),
            "trojan://b@example.net:8443".to_string(),
        ];
        let ranked = vec![
            "vless://duplicate@example.com:443".to_string(),
            "vless://c@example.org:443".to_string(),
            "vless://d@example.dev:443".to_string(),
            "vless://e@example.io:443".to_string(),
        ];

        let batch = select_stability_test_batch(&ranked, &stable_selected, 3, 6, 1, 3);

        assert_eq!(batch.len(), 3);
        assert_eq!(batch[0], ranked[1]);
        assert_eq!(batch[1], ranked[2]);
        assert_eq!(batch[2], ranked[3]);
    }

    #[test]
    fn stability_batch_can_move_to_a_new_endpoint_after_a_failed_one() {
        let stable_selected = vec!["vless://good@example.com:443".to_string()];
        let ranked = vec![
            "vless://failed1@example.net:443".to_string(),
            "vless://failed2@example.net:443".to_string(),
            "vless://new@example.org:443".to_string(),
        ];

        let batch = select_stability_test_batch(&ranked, &stable_selected, 2, 4, 1, 3);

        assert_eq!(batch.len(), 2);
        assert_eq!(batch[0], ranked[0]);
        assert_eq!(batch[1], ranked[2]);
    }

    #[test]
    fn rate_limits_back_transfer_workers_to_two() {
        assert_eq!(adjust_transfer_workers(4, 4, 4, 0), (2, 0));
        assert_eq!(adjust_transfer_workers(8, 2, 8, 0), (7, 0));
        assert_eq!(adjust_transfer_workers(2, 1, 8, 0), (2, 1));
    }

    #[test]
    fn clean_transfer_batches_ramp_workers_slowly() {
        assert_eq!(adjust_transfer_workers(2, 0, 8, 0), (2, 1));
        assert_eq!(adjust_transfer_workers(2, 0, 8, 1), (3, 0));
        assert_eq!(
            adjust_transfer_workers(8, 0, FINAL_TRANSFER_WORKERS, 1),
            (9, 0)
        );
    }

    #[test]
    fn discovery_ranking_spreads_exploration_across_large_pools() {
        let configs = (0..20_000)
            .map(|index| format!("vless://id{index}@node{index}.example.com:443"))
            .collect::<Vec<_>>();
        let speed_ranking = SpeedRankingScores::default();
        let ranked = rank_discovery_candidates(&configs, &speed_ranking, 123, &HashSet::new());
        let mut score_only = configs.clone();
        score_only.sort_unstable();

        assert_eq!(ranked.len(), configs.len());
        assert_eq!(
            ranked.iter().collect::<HashSet<_>>(),
            configs.iter().collect::<HashSet<_>>()
        );
        let score_only_prefix = score_only.into_iter().take(200).collect::<HashSet<_>>();
        let explored_in_prefix = ranked
            .iter()
            .take(200)
            .filter(|config| !score_only_prefix.contains(*config))
            .count();
        assert!(explored_in_prefix >= 20, "{explored_in_prefix}");
    }

    #[test]
    fn discovery_tests_fresh_families_before_recent_families() {
        let recent = (0..3)
            .map(|index| format!("vless://old{index}@old{index}.example.com:443"))
            .collect::<Vec<_>>();
        let fresh = (0..8)
            .map(|index| format!("vless://new{index}@new{index}.example.com:443"))
            .collect::<Vec<_>>();
        let mut configs = recent.clone();
        configs.extend(fresh.clone());
        let recent_families = recent
            .iter()
            .map(|config| super::family_key(config))
            .collect::<HashSet<_>>();

        let ranked = rank_discovery_candidates(
            &configs,
            &SpeedRankingScores::default(),
            123,
            &recent_families,
        );

        assert_eq!(ranked.len(), configs.len());
        assert!(ranked[..fresh.len()]
            .iter()
            .all(|config| !recent_families.contains(&super::family_key(config))));
    }

    #[test]
    fn strict_recheck_uses_positions_for_equal_model_scores() {
        let configs = (0..128)
            .map(|index| format!("vless://id{index}@node{index}.example.com:443"))
            .collect::<Vec<_>>();
        let positions =
            HashMap::from([(configs[77].clone(), 0usize), (configs[0].clone(), 1usize)]);

        let ranked = super::rank_strict_recheck_candidates(
            &configs,
            &SpeedRankingScores::default(),
            &positions,
        );

        assert_eq!(ranked[0], configs[77]);
    }

    #[test]
    fn adaptive_discovery_uses_measured_downstream_yield() {
        let batch = adaptive_discovery_batch_size(200, 155, 240, 226, 182, 160, 160, 155, 500);
        assert!(batch >= 24);
        assert!(batch < 100);
    }

    #[test]
    fn adaptive_discovery_starts_with_small_bootstrap_batch() {
        assert_eq!(
            adaptive_discovery_batch_size(200, 0, 0, 0, 0, 0, 0, 0, 500),
            300
        );
    }

    #[test]
    fn adaptive_transfer_budget_uses_remaining_slots_and_pass_rate() {
        assert_eq!(adaptive_transfer_test_limit(200, 180, 0, 0, 100), 30);
        assert_eq!(adaptive_transfer_test_limit(200, 180, 100, 50, 100), 148);
    }

    #[test]
    fn adaptive_transfer_budget_respects_candidate_headroom() {
        assert_eq!(adaptive_transfer_test_limit(200, 0, 300, 240, 50), 350);
        assert_eq!(adaptive_transfer_test_limit(200, 190, 300, 240, 3), 303);
    }

    #[test]
    fn adaptive_transfer_budget_expands_for_observed_low_yield() {
        assert_eq!(adaptive_transfer_test_limit(210, 180, 313, 180, 100), 376);
        assert_eq!(adaptive_transfer_test_limit(200, 0, 400, 150, 100), 450);
    }

    #[test]
    fn discovery_stagnation_requires_downstream_output_growth() {
        assert!(!discovery_downstream_progressed(180, 180, 180, 180));
        assert!(discovery_downstream_progressed(180, 181, 180, 180));
        assert!(discovery_downstream_progressed(180, 180, 180, 181));
    }

    #[test]
    fn adaptive_transfer_budget_stops_when_target_is_already_met() {
        assert_eq!(adaptive_transfer_test_limit(200, 200, 320, 280, 20), 320);
    }

    #[test]
    fn adaptive_stability_reserve_expands_with_low_yield() {
        assert_eq!(adaptive_stability_pool_target(200, 0, 0), 402);
        assert_eq!(adaptive_stability_pool_target(200, 243, 169), 395);
        assert_eq!(adaptive_stability_pool_target(200, 200, 100), 450);
    }

    #[test]
    fn adaptive_stability_target_tracks_available_pool_and_yield() {
        assert_eq!(adaptive_stability_target(200, 0, 0, 261), 261);
        assert_eq!(adaptive_stability_target(200, 0, 0, 180), 180);
        let low_yield = adaptive_stability_target(200, 200, 100, 500);
        let high_yield = adaptive_stability_target(200, 200, 180, 500);
        assert!(low_yield > high_yield);
        assert_eq!(high_yield, 306);
    }

    #[test]
    fn transfer_target_quarantine_requires_real_target_evidence() {
        let zero_pass = TransferTargetState {
            tested: 12,
            passed: 0,
            batches: 1,
            ..TransferTargetState::default()
        };
        let healthy = TransferTargetState {
            tested: 12,
            passed: 9,
            batches: 1,
            ..TransferTargetState::default()
        };

        assert!(should_quarantine_transfer_target(&zero_pass));
        assert!(!should_quarantine_transfer_target(&healthy));
    }

    #[test]
    fn transfer_target_selector_balances_all_hosts_by_observed_load() {
        let mut states = vec![TransferTargetState::default(); 4];
        assert_eq!(select_transfer_target(&states), Some(0));

        states[0].tested = 8;
        states[0].passed = 7;
        states[0].batches = 1;
        assert_eq!(select_transfer_target(&states), Some(1));

        states[1].tested = 8;
        states[1].passed = 6;
        states[1].batches = 1;
        assert_eq!(select_transfer_target(&states), Some(2));

        states[2].tested = 8;
        states[2].passed = 7;
        states[2].batches = 1;
        states[3].tested = 8;
        states[3].passed = 2;
        states[3].batches = 1;

        assert_eq!(select_transfer_target(&states), Some(0));
        states[0].tested = 16;
        assert_eq!(select_transfer_target(&states), Some(2));
    }

    #[test]
    fn transfer_target_selector_falls_back_when_preferred_hosts_are_quarantined() {
        let mut states = vec![TransferTargetState::default(); 4];
        states[0].quarantined = true;
        states[1].quarantined = true;
        states[2].tested = 16;
        states[2].passed = 14;
        states[2].batches = 1;
        states[3].tested = 32;
        states[3].passed = 29;
        states[3].batches = 2;

        assert_eq!(select_transfer_target(&states), Some(2));
        states[2].quarantined = true;
        assert_eq!(select_transfer_target(&states), Some(3));
    }

    #[test]
    fn transfer_target_selector_stops_when_every_host_is_quarantined() {
        let states = vec![
            TransferTargetState {
                quarantined: true,
                ..TransferTargetState::default()
            };
            4
        ];
        assert_eq!(select_transfer_target(&states), None);
    }

    #[test]
    fn transfer_target_batches_ramp_after_clean_batches_and_back_off_on_rate_limits() {
        let mut state = TransferTargetState::default();
        assert_eq!(transfer_target_batch_limit(&state, 32), 8);

        update_transfer_target_state(&mut state, 8, 7, 0, 5);
        assert_eq!(transfer_target_batch_limit(&state, 32), 10);
        update_transfer_target_state(&mut state, 10, 9, 0, 5);
        assert_eq!(transfer_target_batch_limit(&state, 32), 12);
        update_transfer_target_state(&mut state, 12, 11, 0, 5);
        assert_eq!(transfer_target_batch_limit(&state, 32), 12);

        update_transfer_target_state(&mut state, 12, 10, 1, 5);
        assert_eq!(transfer_target_batch_limit(&state, 32), 4);
        update_transfer_target_state(&mut state, 4, 4, 0, 5);
        assert_eq!(transfer_target_batch_limit(&state, 32), 10);
    }

    #[test]
    fn transfer_target_state_accumulates_and_quarantines_after_bad_probe() {
        let mut state = TransferTargetState::default();
        update_transfer_target_state(&mut state, 12, 0, 0, 10);
        assert_eq!(state.tested, 12);
        assert_eq!(state.passed, 0);
        assert!(state.quarantined);
    }

    #[test]
    fn selection_potential_count_respects_existing_selection() {
        let selected = vec!["vless://a@example.com:443".to_string()];
        let untested = vec![
            "vless://b@example.com:443".to_string(),
            "vless://c@example.net:443".to_string(),
        ];
        assert_eq!(selection_potential_count(&selected, &untested, 1, 3), 2);
    }

    #[test]
    fn selection_additional_potential_accounts_for_selected_limits() {
        let selected = vec![
            "vless://a@example.com:443".to_string(),
            "vless://b@example.net:443".to_string(),
        ];
        let untested = vec![
            "vless://c@example.com:443".to_string(),
            "vless://d@example.net:443".to_string(),
            "vless://e@example.org:443".to_string(),
        ];

        assert_eq!(
            selection_additional_potential_count(&selected, &untested, 3, 1, 3),
            1
        );

        let selected = vec!["vless://shared@example.com:443".to_string()];
        let untested = vec![
            "vless://shared@example.net:443".to_string(),
            "vless://other@example.net:443".to_string(),
        ];

        assert_eq!(
            selection_additional_potential_count(&selected, &untested, 2, 1, 1),
            1
        );
    }

    #[test]
    fn selection_eligible_count_respects_endpoint_limit() {
        let configs = vec![
            "vless://a@example.com:443".to_string(),
            "vless://b@example.com:443".to_string(),
            "vless://c@example.net:443".to_string(),
        ];
        assert_eq!(selection_eligible_count(&configs, 1, 3), 2);
    }

    #[test]
    fn recheck_diversity_allows_multiple_configs_per_family() {
        let configs = vec![
            "vless://a@example.com:443?type=ws".to_string(),
            "vless://a@example.net:443?type=ws".to_string(),
            "vless://a@example.org:443?type=ws".to_string(),
            "vless://b@example.net:443?type=ws".to_string(),
        ];

        let selected = super::diversify_recheck_candidates(&configs, 4, 3);
        assert_eq!(selected.len(), 3);
    }

    #[test]
    fn history_fingerprint_ignores_vmess_ps_label() {
        let a = format!(
            "vmess://{}",
            STANDARD.encode(br#"{"ps":"A 01","add":"example.com","port":443}"#)
        );
        let b = format!(
            "vmess://{}",
            STANDARD.encode(br#"{"ps":"B 01","add":"example.com","port":443}"#)
        );
        assert_eq!(history_fingerprint(&a), history_fingerprint(&b));
    }

    #[test]
    fn observation_fingerprint_separates_vmess_variants_with_same_history_identity() {
        let a = format!(
            "vmess://{}",
            STANDARD.encode(br#"{"ps":"A 01","add":"example.com","port":443}"#)
        );
        let b = format!(
            "vmess://{}",
            STANDARD.encode(br#"{"ps":"B 01","add":"example.com","port":443}"#)
        );
        assert_ne!(observation_fingerprint(&a), observation_fingerprint(&b));
    }

    #[test]
    fn routes_basic_proxy_schemes_to_xray() {
        for config in [
            "http://proxy.example:8080",
            "socks://proxy.example:1080",
            "socks5://proxy.example:1080",
            "socks5h://proxy.example:1080",
        ] {
            assert_eq!(light_backend(config), LightBackend::Xray);
        }
    }

    #[test]
    fn routes_reality_to_backend_fallback() {
        let config =
            "vless://uuid@example.com:443?security=reality&type=tcp&pbk=public&sid=01&sni=example.com";
        assert_eq!(light_backend(config), LightBackend::Fallback);
    }

    #[test]
    fn routes_grpc_authority_to_xray() {
        let config =
            "vless://uuid@example.com:443?security=tls&type=grpc&serviceName=Tun&authority=grpc.example.com";
        assert_eq!(light_backend(config), LightBackend::Xray);
    }

    #[test]
    fn routes_grpc_host_to_xray() {
        let config =
            "vless://uuid@example.com:443?security=tls&type=grpc&serviceName=Tun&host=grpc.example.com";
        assert_eq!(light_backend(config), LightBackend::Xray);
    }

    #[test]
    fn routes_legacy_raw_http_to_singbox() {
        let config =
            "vless://uuid@example.com:443?security=tls&type=tcp&headerType=http&host=example.com&path=%2Fproxy";
        assert_eq!(light_backend(config), LightBackend::SingBox);
    }

    #[test]
    fn routes_vmess_xhttp_to_xray_only() {
        let payload = r#"{"v":"2","add":"example.com","port":"443","id":"00000000-0000-0000-0000-000000000001","net":"xhttp"}"#;
        let config = format!("vmess://{}", STANDARD.encode(payload));
        assert_eq!(light_backend(&config), LightBackend::Xray);
    }

    #[test]
    fn routes_vmess_splithttp_to_xray_only() {
        let payload = r#"{"v":"2","add":"example.com","port":"443","id":"00000000-0000-0000-0000-000000000001","net":"splithttp"}"#;
        let config = format!("vmess://{}", STANDARD.encode(payload));
        assert_eq!(light_backend(&config), LightBackend::Xray);
    }

    #[test]
    fn routes_vmess_kcp_to_xray_only() {
        let payload = r#"{"v":"2","add":"example.com","port":"443","id":"00000000-0000-0000-0000-000000000001","net":"kcp","type":"none"}"#;
        let config = format!("vmess://{}", STANDARD.encode(payload));
        assert_eq!(light_backend(&config), LightBackend::Xray);
    }

    #[test]
    fn routes_url_splithttp_to_xray_only() {
        let config = "vless://uuid@example.com:443?security=tls&type=splithttp";
        assert_eq!(light_backend(config), LightBackend::Xray);
    }

    #[test]
    fn routes_url_kcp_to_xray_only() {
        let config = "vless://uuid@example.com:443?security=tls&type=kcp";
        assert_eq!(light_backend(config), LightBackend::Xray);
    }

    #[test]
    fn routes_vmess_quic_to_singbox() {
        let payload = r#"{"v":"2","add":"example.com","port":"443","id":"00000000-0000-0000-0000-000000000001","net":"quic","type":"none"}"#;
        let config = format!("vmess://{}", STANDARD.encode(payload));
        assert_eq!(light_backend(&config), LightBackend::SingBox);
    }

    #[test]
    fn routes_url_quic_to_singbox() {
        let config = "vless://uuid@example.com:443?security=none&type=quic";
        assert_eq!(light_backend(config), LightBackend::SingBox);
    }

    #[test]
    fn routes_vmess_grpc_host_to_xray() {
        let payload = r#"{"v":"2","add":"example.com","port":"443","id":"00000000-0000-0000-0000-000000000001","net":"grpc","type":"gun","host":"grpc.example.com"}"#;
        let config = format!("vmess://{}", STANDARD.encode(payload));
        assert_eq!(light_backend(&config), LightBackend::Xray);
    }

    #[test]
    fn routes_grpc_multi_to_xray() {
        let config =
            "trojan://pass@example.com:443?security=tls&type=grpc&serviceName=Tun&mode=multi";
        assert_eq!(light_backend(config), LightBackend::Xray);
    }

    #[test]
    fn routes_xhttp_to_xray_only() {
        let config = "vless://uuid@example.com:443?security=none&type=xhttp";
        assert_eq!(light_backend(config), LightBackend::Xray);
    }

    #[test]
    fn routes_non_vless_xhttp_to_xray() {
        let config = "trojan://pass@example.com:443?security=tls&type=xhttp";
        assert_eq!(light_backend(config), LightBackend::Xray);
    }

    #[test]
    fn routes_reality_xhttp_to_xray_only() {
        let config =
            "vless://uuid@example.com:443?security=reality&type=xhttp&pbk=public&sni=example.com";
        assert_eq!(light_backend(config), LightBackend::Xray);
    }

    #[test]
    fn routes_reality_vision_udp443_to_xray() {
        let config =
            "vless://uuid@example.com:443?security=reality&type=tcp&flow=xtls-rprx-vision-udp443";
        assert_eq!(light_backend(config), LightBackend::Xray);
    }

    #[test]
    fn routes_vision_udp443_to_xray() {
        let config =
            "vless://uuid@example.com:443?security=tls&type=tcp&flow=xtls-rprx-vision-udp443";
        assert_eq!(light_backend(config), LightBackend::Xray);
    }

    #[test]
    fn routes_vless_ech_dns_resolver_to_xray() {
        let config =
            "vless://uuid@example.com:443?security=tls&type=ws&ech=example.com%2Bhttps%3A%2F%2Fdns.example%2Fdns-query";
        assert_eq!(light_backend(config), LightBackend::Xray);
    }

    #[test]
    fn routes_vless_certificate_pinning_to_xray() {
        let config =
            "vless://uuid@example.com:443?security=tls&type=ws&pcs=0000000000000000000000000000000000000000000000000000000000000000";
        assert_eq!(light_backend(config), LightBackend::Xray);

        let config = "vless://uuid@example.com:443?security=tls&type=ws&vcn=example.com";
        assert_eq!(light_backend(config), LightBackend::Xray);
    }

    #[test]
    fn keeps_raw_vless_ech_on_singbox() {
        let config = "vless://uuid@example.com:443?security=tls&type=ws&ech=YWJj";
        assert_eq!(light_backend(config), LightBackend::SingBox);
    }

    #[test]
    fn routes_hysteria2_pin_sha256_to_xray() {
        let config = "hysteria2://password@example.com:443?pinSHA256=AA%3ABB%3ACC%3ADD";
        assert_eq!(light_backend(config), LightBackend::Xray);
    }

    #[test]
    fn routes_normal_vless_to_singbox() {
        let config = "vless://uuid@example.com:443?security=tls&type=ws&path=%2F&sni=example.com";
        assert_eq!(light_backend(config), LightBackend::SingBox);
    }

    #[test]
    fn routes_tuic_to_singbox() {
        assert_eq!(
            light_backend("tuic://00000000-0000-0000-0000-000000000001:password@example.com:443"),
            LightBackend::SingBox
        );
    }

    #[test]
    fn routes_socks4_to_singbox() {
        assert_eq!(
            light_backend("socks4://127.0.0.1:1080"),
            LightBackend::SingBox
        );
        assert_eq!(
            light_backend("socks4a://127.0.0.1:1080"),
            LightBackend::SingBox
        );
    }

    #[test]
    fn explicit_tcp_transport_is_supported_by_light_parser() {
        let config =
            "vless://00000000-0000-0000-0000-000000000001@example.com:443?security=tls&type=tcp";
        assert_eq!(light_backend(config), LightBackend::SingBox);
    }

    #[test]
    fn defaults_trojan_security_in_published_light_links() {
        assert_eq!(
            normalize_light_config("trojan://pass@example.com:443?sni=example.com#Trojan"),
            "trojan://pass@example.com:443?sni=example.com&security=tls#Trojan"
        );
        assert_eq!(
            normalize_light_config("trojan://pass@example.com:443?#Trojan"),
            "trojan://pass@example.com:443?security=tls#Trojan"
        );
        assert_eq!(
            normalize_light_config("trojan://pass@example.com:443?security=tls"),
            "trojan://pass@example.com:443?security=tls"
        );
        assert_eq!(
            normalize_light_config("trojan://pass@example.com:443?security="),
            "trojan://pass@example.com:443?security=tls"
        );
        assert_eq!(
            normalize_light_config("trojan://pass@example.com:443?path=%2Fa%3Fb&security="),
            "trojan://pass@example.com:443?path=%2Fa%3Fb&security=tls"
        );
    }

    #[test]
    fn light_training_features_are_precheck_only() {
        let metrics = ProxyMetrics {
            successes: 2,
            attempts: 3,
            median_ms: 120.0,
            min_ms: 80.0,
            jitter_ms: 10.0,
            throughput_kbps: 900.0,
            successful_targets: Vec::new(),
        };

        let features = super::light_training_features(
            "vless://uuid@example.com:443?security=tls&type=ws&sni=example.com&path=%2F",
            Some(&metrics),
            0.75,
            4,
        );

        assert_eq!(features.len(), proxyrift::light_training::FEATURE_COUNT);
        assert_eq!(
            features.get("protocol"),
            Some(&serde_json::Value::String("vless".to_string()))
        );
        assert_eq!(
            features
                .get("transport")
                .and_then(serde_json::Value::as_str),
            Some("ws")
        );
        assert_eq!(
            features.get("security").and_then(serde_json::Value::as_str),
            Some("tls")
        );
        assert_eq!(
            features
                .get("early_attempts")
                .and_then(serde_json::Value::as_u64),
            Some(3)
        );
        assert_eq!(
            features
                .get("history_checks")
                .and_then(serde_json::Value::as_u64),
            Some(4)
        );
        assert!(!features.values().any(|value| {
            value
                .as_str()
                .is_some_and(|text| text.contains("uuid@example.com"))
        }));
    }

    #[test]
    fn light_training_features_recognize_vmess_tls_string() {
        let payload = serde_json::json!({
            "v": "2",
            "add": "example.com",
            "port": "443",
            "id": "00000000-0000-0000-0000-000000000001",
            "net": "ws",
            "tls": "tls",
        });
        let encoded = STANDARD.encode(payload.to_string());
        let config = format!("vmess://{encoded}");

        let features = light_training_features(&config, None, 0.5, 0);

        assert_eq!(
            features.get("security").and_then(serde_json::Value::as_str),
            Some("tls")
        );
        assert_eq!(
            features
                .get("tls_enabled")
                .and_then(serde_json::Value::as_bool),
            Some(true)
        );
    }

    #[test]
    fn only_sing_box_verified_configs_are_publishable() {
        let xray = HashMap::from([(
            "xray-only".to_string(),
            ProxyMetrics {
                successes: 5,
                attempts: 8,
                median_ms: 10.0,
                min_ms: 4.0,
                jitter_ms: 2.0,
                throughput_kbps: 80.0,
                successful_targets: Vec::new(),
            },
        )]);
        let singbox = HashMap::from([(
            "singbox-only".to_string(),
            ProxyMetrics {
                successes: 5,
                attempts: 6,
                median_ms: 12.0,
                min_ms: 6.0,
                jitter_ms: 1.5,
                throughput_kbps: 70.0,
                successful_targets: Vec::new(),
            },
        )]);

        let publishable = singbox_qualified_metadata(xray, singbox);

        assert!(!publishable.contains_key("xray-only"));
        assert!(publishable.contains_key("singbox-only"));
    }
    #[test]
    fn recheck_diversity_limits_are_not_relaxed_by_fallback() {
        let configs = vec![
            "vless://a@example.com:443".to_string(),
            "vless://b@example.com:443".to_string(),
            "vless://c@example.net:443".to_string(),
        ];

        let selected = super::diversify_recheck_candidates(&configs, 3, 1);

        assert_eq!(
            selected,
            vec![
                "vless://a@example.com:443".to_string(),
                "vless://c@example.net:443".to_string(),
            ]
        );
    }

    #[test]
    fn quality_first_preserves_rank_and_endpoint_limit() {
        let configs = vec![
            "vless://a@example.com:443".to_string(),
            "vless://b@example.com:443".to_string(),
            "trojan://c@example.net:8443".to_string(),
            "vmess://encoded@example.org:9443".to_string(),
        ];

        let selected = select_verified_configs(&configs, 4, 1, 3);

        assert_eq!(
            selected,
            vec![configs[0].clone(), configs[2].clone(), configs[3].clone()]
        );
    }

    #[test]
    fn light_precheck_evidence_merge_reindexes_fallback_attempts() {
        use proxyrift::observation_v2::FailureCategory;
        use proxyrift::validator::ProbeAttemptEvidence;

        let config = "socks5://user:password@proxy.example:1080";
        let primary = CandidateValidationEvidence {
            metrics: None,
            passed: false,
            failure_category: Some(FailureCategory::TargetRateLimited),
            attempts: 1,
            successes: 0,
            bytes_transferred: 0,
            duration_ms: 10.0,
            reconnect_attempted: false,
            reconnect_metrics: None,
            reconnect_failure_category: None,
            reconnect_bytes_transferred: 0,
            reconnect_duration_ms: 0.0,
            probe_attempts: vec![ProbeAttemptEvidence {
                attempt_index: 1,
                target: "https://primary.example/probe".to_string(),
                reconnect: false,
                passed: false,
                failure_category: Some(FailureCategory::TargetRateLimited),
                latency_ms: None,
                bytes_transferred: 0,
                duration_ms: 10.0,
            }],
        };
        let fallback = CandidateValidationEvidence {
            metrics: Some(ProxyMetrics {
                successes: 1,
                attempts: 1,
                median_ms: 20.0,
                min_ms: 20.0,
                jitter_ms: 0.0,
                throughput_kbps: 0.0,
                successful_targets: vec!["https://fallback.example/probe".to_string()],
            }),
            passed: true,
            failure_category: None,
            attempts: 1,
            successes: 1,
            bytes_transferred: 256,
            duration_ms: 20.0,
            reconnect_attempted: false,
            reconnect_metrics: None,
            reconnect_failure_category: None,
            reconnect_bytes_transferred: 0,
            reconnect_duration_ms: 0.0,
            probe_attempts: vec![ProbeAttemptEvidence {
                attempt_index: 1,
                target: "https://fallback.example/probe".to_string(),
                reconnect: false,
                passed: true,
                failure_category: None,
                latency_ms: Some(20.0),
                bytes_transferred: 256,
                duration_ms: 20.0,
            }],
        };
        let mut merged = HashMap::from([(config.to_string(), primary)]);
        super::merge_light_validation_evidence(
            &mut merged,
            HashMap::from([(config.to_string(), fallback)]),
        )
        .unwrap();

        let evidence = merged.get(config).unwrap();
        assert!(evidence.passed);
        assert_eq!(evidence.failure_category, None);
        assert_eq!(evidence.attempts, 2);
        assert_eq!(evidence.successes, 1);
        assert_eq!(
            evidence
                .probe_attempts
                .iter()
                .map(|attempt| attempt.attempt_index)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(
            evidence
                .probe_attempts
                .iter()
                .map(|attempt| attempt.target.as_str())
                .collect::<Vec<_>>(),
            vec![
                "https://primary.example/probe",
                "https://fallback.example/probe"
            ]
        );
        assert_eq!(
            super::light_metadata_from_validation_evidence(&merged).len(),
            1
        );
    }

    #[test]
    fn light_stage_outcomes_keep_all_five_states_distinct() {
        let healthy = TargetHealthEvidence {
            health: TargetHealth::Healthy,
            target_count: 2,
            target_success_count: 2,
            unavailable_count: 0,
            unknown_count: 0,
            rate_limited_count: 0,
            target_identity: Some([1; 32]),
        };
        let unavailable = TargetHealthEvidence {
            health: TargetHealth::Unavailable,
            target_count: 2,
            target_success_count: 0,
            unavailable_count: 2,
            unknown_count: 0,
            rate_limited_count: 1,
            target_identity: Some([2; 32]),
        };
        let unknown = TargetHealthEvidence {
            health: TargetHealth::Unknown,
            target_count: 2,
            target_success_count: 0,
            unavailable_count: 1,
            unknown_count: 1,
            rate_limited_count: 0,
            target_identity: Some([3; 32]),
        };

        assert_eq!(
            super::classify_light_stage(true, true, &healthy).outcome,
            ObservationOutcome::Pass
        );
        assert_eq!(
            super::classify_light_stage(true, false, &healthy),
            super::LightStageOutcome {
                outcome: ObservationOutcome::Fail,
                failure_category: Some(FailureCategory::HardValidationFailed),
                evidence_kind: Some(EvidenceKind::DirectProbe),
            }
        );
        assert_eq!(
            super::classify_light_stage(false, false, &healthy).outcome,
            ObservationOutcome::NotTested
        );
        assert_eq!(
            super::classify_light_stage(true, false, &unknown),
            super::LightStageOutcome {
                outcome: ObservationOutcome::Unknown,
                failure_category: Some(FailureCategory::MeasurementError),
                evidence_kind: Some(EvidenceKind::DirectProbe),
            }
        );
        assert_eq!(
            super::classify_light_stage(true, false, &unavailable),
            super::LightStageOutcome {
                outcome: ObservationOutcome::TargetUnavailable,
                failure_category: Some(FailureCategory::TargetUnavailable),
                evidence_kind: Some(EvidenceKind::DirectProbe),
            }
        );
    }

    #[test]
    fn observation_v2_light_records_are_redacted_and_adapt_selection_evidence() {
        use proxyrift::observation_v2::{
            EvidenceKind, FailureCategory, ObservationKey, ObservationOutcome, ObservationStage,
            ObservationStore, ProbeProfile, TargetHealth, TargetProfile,
        };
        use proxyrift::validator::ProbeAttemptEvidence;
        use std::path::PathBuf;
        use std::time::{SystemTime, UNIX_EPOCH};

        let controlled_artifact =
            std::env::var_os("PROXYRIFT_OBSERVATION_TEST_ARTIFACT").map(PathBuf::from);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let base_path = controlled_artifact
            .as_ref()
            .map(|path| path.with_extension("store"))
            .unwrap_or_else(|| {
                std::env::temp_dir().join(format!(
                    "proxyrift-light-observation-v2-{}-{nonce}.jsonl",
                    std::process::id()
                ))
            });
        let key = ObservationKey::from_secret(&"observation-test-key-".repeat(3)).unwrap();
        let store = ObservationStore::with_key(&base_path, key).unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let config =
            "vless://private-user:private-password@proxy-secret.internal:443?security=tls#private-label";
        let run_id = "observation-test-run_1";
        let source_map_path = std::env::temp_dir().join(format!(
            "proxyrift-light-source-map-{}-{nonce}.json",
            std::process::id()
        ));
        let source_a = "https://source-a.invalid/subscriptions.txt";
        let source_b = "https://source-b.invalid/subscriptions.txt";
        let mut source_map = serde_json::Map::new();
        source_map.insert(
            config.to_string(),
            Value::Array(vec![
                Value::String(source_b.to_string()),
                Value::String(source_a.to_string()),
            ]),
        );
        std::fs::write(
            &source_map_path,
            serde_json::to_vec(&Value::Object(source_map)).unwrap(),
        )
        .unwrap();
        let source_identity = super::load_light_source_identities(&source_map_path)
            .remove(config)
            .unwrap();
        let _ = std::fs::remove_file(&source_map_path);
        assert_eq!(source_identity.len(), 64);
        assert!(!source_identity.contains("source-a"));
        assert!(!source_identity.contains("source-b"));
        let precheck_metrics = ProxyMetrics {
            successes: 2,
            attempts: 2,
            median_ms: 55.0,
            min_ms: 50.0,
            jitter_ms: 2.0,
            throughput_kbps: 0.0,
            successful_targets: vec!["https://precheck-secret.invalid/204".to_string()],
        };
        let stability_metrics = ProxyMetrics {
            successes: 2,
            attempts: 2,
            median_ms: 900.0,
            min_ms: 850.0,
            jitter_ms: 20.0,
            throughput_kbps: 0.0,
            successful_targets: vec![
                "https://stability-secret-a.invalid/".to_string(),
                "https://stability-secret-b.invalid/".to_string(),
            ],
        };
        let stream_metrics = ProxyMetrics {
            successes: 1,
            attempts: 1,
            median_ms: 1_800.0,
            min_ms: 1_800.0,
            jitter_ms: 0.0,
            throughput_kbps: 42_000.0,
            successful_targets: vec!["https://stream-secret.invalid/".to_string()],
        };

        let consumer_compatibility_record = super::create_light_observation_record_with_source(
            &store,
            config,
            Some(&source_identity),
            run_id,
            now,
            super::ObservationBackend::SingBox,
            ObservationStage::LightConsumerCompatibility,
            TargetProfile::None,
            None,
            ObservationOutcome::Pass,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();
        assert_eq!(
            consumer_compatibility_record.stage,
            ObservationStage::LightConsumerCompatibility
        );
        assert_eq!(consumer_compatibility_record.evidence_kind, None);
        store
            .key()
            .verify_record(&consumer_compatibility_record)
            .unwrap();

        let mut records = vec![
            consumer_compatibility_record,
            super::create_light_observation_record_with_source(
                &store,
                config,
                Some(&source_identity),
                run_id,
                now,
                super::ObservationBackend::SingBox,
                ObservationStage::LightPrecheck,
                TargetProfile::LightPrecheckPrimary,
                Some(ProbeProfile::LightPrecheck),
                ObservationOutcome::Pass,
                Some(EvidenceKind::DirectProbe),
                Some(&precheck_metrics),
                None,
                None,
                None,
            )
            .unwrap(),
            super::create_light_observation_record_with_source(
                &store,
                config,
                Some(&source_identity),
                run_id,
                now,
                super::ObservationBackend::SingBox,
                ObservationStage::Stability1MiB,
                TargetProfile::TransferStabilityPool,
                Some(ProbeProfile::Stability1MiB),
                ObservationOutcome::Pass,
                Some(EvidenceKind::DirectProbe),
                Some(&stability_metrics),
                None,
                None,
                None,
            )
            .unwrap(),
            super::create_light_observation_record_with_source(
                &store,
                config,
                Some(&source_identity),
                run_id,
                now,
                super::ObservationBackend::SingBox,
                ObservationStage::SustainedStream9MiB,
                TargetProfile::SustainedStreamTargetPool,
                Some(ProbeProfile::SustainedStream9MiB),
                ObservationOutcome::Pass,
                Some(EvidenceKind::DirectProbe),
                Some(&stream_metrics),
                None,
                None,
                None,
            )
            .unwrap(),
            super::create_light_observation_record_with_source(
                &store,
                config,
                Some(&source_identity),
                run_id,
                now,
                super::ObservationBackend::SingBox,
                ObservationStage::PublicationEligibility,
                TargetProfile::None,
                None,
                ObservationOutcome::Fail,
                Some(EvidenceKind::DerivedSelection),
                None,
                None,
                Some(FailureCategory::SelectionPolicyRejected),
                None,
            )
            .unwrap(),
        ];

        let unknown_config = "socks5://unknown-outcome.invalid:1080";
        let unknown_target_health = super::TargetHealthEvidence {
            health: TargetHealth::Unknown,
            target_count: 2,
            target_success_count: 0,
            unavailable_count: 1,
            unknown_count: 1,
            rate_limited_count: 0,
            target_identity: Some([4; 32]),
        };
        let unknown = super::create_light_observation_record(
            &store,
            unknown_config,
            run_id,
            now,
            super::ObservationBackend::SingBox,
            ObservationStage::LightPrecheck,
            TargetProfile::LightPrecheckPrimary,
            Some(ProbeProfile::LightPrecheck),
            ObservationOutcome::Unknown,
            Some(EvidenceKind::DirectProbe),
            None,
            Some(&unknown_target_health),
            Some(FailureCategory::MeasurementError),
            None,
        )
        .unwrap();
        let not_tested = super::create_light_observation_record(
            &store,
            unknown_config,
            run_id,
            now,
            super::ObservationBackend::SingBox,
            ObservationStage::Stability1MiB,
            TargetProfile::TransferStabilityPool,
            Some(ProbeProfile::Stability1MiB),
            ObservationOutcome::NotTested,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        let failed_config =
            "vless://failed-user:failed-password@failed-secret.invalid:443?token=failed-token";
        let healthy_target_health = super::TargetHealthEvidence {
            health: TargetHealth::Healthy,
            target_count: 4,
            target_success_count: 4,
            unavailable_count: 0,
            unknown_count: 0,
            rate_limited_count: 0,
            target_identity: Some([5; 32]),
        };

        let strict_partial_metrics = ProxyMetrics {
            successes: 1,
            attempts: 3,
            median_ms: 95.0,
            min_ms: 90.0,
            jitter_ms: 4.0,
            throughput_kbps: 0.0,
            successful_targets: vec!["https://strict-target.invalid/".to_string()],
        };
        let strict_partial = super::create_light_observation_record_with_source_and_override(
            &store,
            config,
            Some(&source_identity),
            run_id,
            now,
            super::ObservationBackend::SingBox,
            ObservationStage::StrictValidation,
            TargetProfile::None,
            None,
            ObservationOutcome::Fail,
            Some(EvidenceKind::DirectProbe),
            Some(&strict_partial_metrics),
            Some(&healthy_target_health),
            Some(FailureCategory::TlsFailure),
            None,
            Some(super::ObservationMeasurementOverride {
                attempts: Some(3),
                successes: Some(1),
                bytes_transferred: Some(2_048),
                duration_ms: Some(250.0),
            }),
        )
        .unwrap();

        let reconnect_metrics = ProxyMetrics {
            successes: 1,
            attempts: 1,
            median_ms: 110.0,
            min_ms: 110.0,
            jitter_ms: 0.0,
            throughput_kbps: 0.0,
            successful_targets: vec!["https://reconnect-target.invalid/".to_string()],
        };
        let reconnect_pass = super::create_light_observation_record_with_source_and_override(
            &store,
            config,
            Some(&source_identity),
            run_id,
            now,
            super::ObservationBackend::SingBox,
            ObservationStage::Reconnect,
            TargetProfile::None,
            Some(ProbeProfile::Reconnect),
            ObservationOutcome::Pass,
            Some(EvidenceKind::DirectProbe),
            Some(&reconnect_metrics),
            Some(&healthy_target_health),
            None,
            None,
            Some(super::ObservationMeasurementOverride {
                attempts: Some(1),
                successes: Some(1),
                bytes_transferred: Some(1_024),
                duration_ms: Some(120.0),
            }),
        )
        .unwrap();
        records.extend([strict_partial, reconnect_pass]);
        let failed = super::create_light_observation_record(
            &store,
            failed_config,
            run_id,
            now,
            super::ObservationBackend::SingBox,
            ObservationStage::LightPrecheck,
            TargetProfile::LightPrecheckPrimary,
            Some(ProbeProfile::LightPrecheck),
            ObservationOutcome::Fail,
            Some(EvidenceKind::DirectProbe),
            None,
            Some(&healthy_target_health),
            Some(FailureCategory::HardValidationFailed),
            None,
        )
        .unwrap();
        let failed_not_tested = super::create_light_observation_record(
            &store,
            failed_config,
            run_id,
            now,
            super::ObservationBackend::SingBox,
            ObservationStage::Stability1MiB,
            TargetProfile::TransferStabilityPool,
            Some(ProbeProfile::Stability1MiB),
            ObservationOutcome::NotTested,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        let unavailable_config =
            "socks5://unavailable-user:unavailable-password@unavailable-secret.invalid:1080?token=unavailable-token";
        let unavailable_target_health = super::TargetHealthEvidence {
            health: TargetHealth::Unavailable,
            target_count: 4,
            target_success_count: 0,
            unavailable_count: 4,
            unknown_count: 0,
            rate_limited_count: 1,
            target_identity: Some([6; 32]),
        };
        let target_unavailable = super::create_light_observation_record(
            &store,
            unavailable_config,
            run_id,
            now,
            super::ObservationBackend::SingBox,
            ObservationStage::LightPrecheck,
            TargetProfile::LightPrecheckPrimary,
            Some(ProbeProfile::LightPrecheck),
            ObservationOutcome::TargetUnavailable,
            Some(EvidenceKind::DirectProbe),
            None,
            Some(&unavailable_target_health),
            Some(FailureCategory::TargetUnavailable),
            None,
        )
        .unwrap();
        let unavailable_not_tested = super::create_light_observation_record(
            &store,
            unavailable_config,
            run_id,
            now,
            super::ObservationBackend::SingBox,
            ObservationStage::Stability1MiB,
            TargetProfile::TransferStabilityPool,
            Some(ProbeProfile::Stability1MiB),
            ObservationOutcome::NotTested,
            None,
            None,
            None,
            None,
            None,
        )
        .unwrap();

        let attempt_config =
            "vless://attempt-user:attempt-password@attempt-proxy-secret.invalid:443?token=attempt-token";
        let attempt_evidence = CandidateValidationEvidence {
            metrics: None,
            passed: false,
            failure_category: Some(FailureCategory::TlsFailure),
            attempts: 3,
            successes: 2,
            bytes_transferred: 1_536,
            duration_ms: 52.5,
            reconnect_attempted: true,
            reconnect_metrics: None,
            reconnect_failure_category: None,
            reconnect_bytes_transferred: 512,
            reconnect_duration_ms: 24.0,
            probe_attempts: vec![
                ProbeAttemptEvidence {
                    attempt_index: 1,
                    target: "https://attempt-pass-secret.invalid/probe?key=raw-attempt-pass-token".to_string(),
                    reconnect: false,
                    passed: true,
                    failure_category: None,
                    latency_ms: Some(12.5),
                    bytes_transferred: 1_024,
                    duration_ms: 20.0,
                },
                ProbeAttemptEvidence {
                    attempt_index: 2,
                    target: "https://attempt-fail-secret.invalid/probe?key=raw-attempt-fail-token".to_string(),
                    reconnect: false,
                    passed: false,
                    failure_category: Some(FailureCategory::TlsFailure),
                    latency_ms: None,
                    bytes_transferred: 0,
                    duration_ms: 8.5,
                },
                ProbeAttemptEvidence {
                    attempt_index: 3,
                    target: "https://attempt-reconnect-secret.invalid/probe?key=raw-attempt-reconnect-token".to_string(),
                    reconnect: true,
                    passed: true,
                    failure_category: None,
                    latency_ms: Some(21.0),
                    bytes_transferred: 512,
                    duration_ms: 24.0,
                },
            ],
        };
        let mut attempt_records = Vec::new();
        super::append_light_probe_attempt_observations(
            &store,
            &mut attempt_records,
            attempt_config,
            Some(&source_identity),
            run_id,
            now,
            super::ObservationBackend::SingBox,
            &attempt_evidence,
            ObservationStage::StrictValidation,
            None,
            None,
        )
        .unwrap();

        let precheck_attempt_config =
            "socks5://precheck-user:precheck-password@precheck-proxy-secret.invalid:1080?token=precheck-token";
        let precheck_attempt_evidence = CandidateValidationEvidence {
            metrics: None,
            passed: true,
            failure_category: None,
            attempts: 2,
            successes: 1,
            bytes_transferred: 512,
            duration_ms: 35.0,
            reconnect_attempted: false,
            reconnect_metrics: None,
            reconnect_failure_category: None,
            reconnect_bytes_transferred: 0,
            reconnect_duration_ms: 0.0,
            probe_attempts: vec![
                ProbeAttemptEvidence {
                    attempt_index: 1,
                    target:
                        "https://precheck-pass-secret.invalid/probe?key=raw-precheck-pass-token"
                            .to_string(),
                    reconnect: false,
                    passed: true,
                    failure_category: None,
                    latency_ms: Some(15.0),
                    bytes_transferred: 512,
                    duration_ms: 15.0,
                },
                ProbeAttemptEvidence {
                    attempt_index: 2,
                    target:
                        "https://precheck-fail-secret.invalid/probe?key=raw-precheck-fail-token"
                            .to_string(),
                    reconnect: false,
                    passed: false,
                    failure_category: Some(FailureCategory::ConnectionTimeout),
                    latency_ms: None,
                    bytes_transferred: 0,
                    duration_ms: 20.0,
                },
            ],
        };
        let mut precheck_attempt_records = Vec::new();
        super::append_light_probe_attempt_observations(
            &store,
            &mut precheck_attempt_records,
            precheck_attempt_config,
            Some(&source_identity),
            run_id,
            now,
            super::ObservationBackend::SingBox,
            &precheck_attempt_evidence,
            ObservationStage::LightPrecheck,
            Some(ProbeProfile::LightPrecheck),
            None,
        )
        .unwrap();

        let stability_attempt_config =
            "socks5://stability-user:stability-password@stability-proxy-secret.invalid:1080?token=stability-token";
        let stability_attempt_evidence = CandidateValidationEvidence {
            metrics: None,
            passed: true,
            failure_category: None,
            attempts: 2,
            successes: 1,
            bytes_transferred: 1_048_576,
            duration_ms: 3_500.0,
            reconnect_attempted: false,
            reconnect_metrics: None,
            reconnect_failure_category: None,
            reconnect_bytes_transferred: 0,
            reconnect_duration_ms: 0.0,
            probe_attempts: vec![
                ProbeAttemptEvidence {
                    attempt_index: 1,
                    target:
                        "https://stability-pass-secret.invalid/1MiB?key=raw-stability-pass-token"
                            .to_string(),
                    reconnect: false,
                    passed: true,
                    failure_category: None,
                    latency_ms: Some(1_500.0),
                    bytes_transferred: 1_048_576,
                    duration_ms: 1_500.0,
                },
                ProbeAttemptEvidence {
                    attempt_index: 2,
                    target:
                        "https://stability-fail-secret.invalid/1MiB?key=raw-stability-fail-token"
                            .to_string(),
                    reconnect: false,
                    passed: false,
                    failure_category: Some(FailureCategory::MeasurementIncomplete),
                    latency_ms: None,
                    bytes_transferred: 64_000,
                    duration_ms: 2_000.0,
                },
            ],
        };
        let mut stability_attempt_records = Vec::new();
        super::append_light_probe_attempt_observations(
            &store,
            &mut stability_attempt_records,
            stability_attempt_config,
            Some(&source_identity),
            run_id,
            now,
            super::ObservationBackend::SingBox,
            &stability_attempt_evidence,
            ObservationStage::Stability1MiB,
            Some(ProbeProfile::Stability1MiB),
            None,
        )
        .unwrap();

        let stream_attempt_config =
            "socks5://stream-user:stream-password@stream-proxy-secret.invalid:1080?token=stream-token";
        let stream_attempt_evidence = CandidateValidationEvidence {
            metrics: None,
            passed: true,
            failure_category: None,
            attempts: 2,
            successes: 1,
            bytes_transferred: 9_437_184,
            duration_ms: 6_500.0,
            reconnect_attempted: false,
            reconnect_metrics: None,
            reconnect_failure_category: None,
            reconnect_bytes_transferred: 0,
            reconnect_duration_ms: 0.0,
            probe_attempts: vec![
                ProbeAttemptEvidence {
                    attempt_index: 1,
                    target: "https://stream-pass-secret.invalid/9MiB?key=raw-stream-pass-token"
                        .to_string(),
                    reconnect: false,
                    passed: true,
                    failure_category: None,
                    latency_ms: Some(6_000.0),
                    bytes_transferred: 9_437_184,
                    duration_ms: 6_000.0,
                },
                ProbeAttemptEvidence {
                    attempt_index: 2,
                    target: "https://stream-fail-secret.invalid/9MiB?key=raw-stream-fail-token"
                        .to_string(),
                    reconnect: false,
                    passed: false,
                    failure_category: Some(FailureCategory::MeasurementIncomplete),
                    latency_ms: None,
                    bytes_transferred: 0,
                    duration_ms: 500.0,
                },
            ],
        };
        let mut stream_attempt_records = Vec::new();
        super::append_light_probe_attempt_observations(
            &store,
            &mut stream_attempt_records,
            stream_attempt_config,
            Some(&source_identity),
            run_id,
            now,
            super::ObservationBackend::SingBox,
            &stream_attempt_evidence,
            ObservationStage::SustainedStream9MiB,
            Some(ProbeProfile::SustainedStream9MiB),
            None,
        )
        .unwrap();

        let mut all_records = records.clone();
        all_records.extend(attempt_records);
        all_records.extend(precheck_attempt_records);
        all_records.extend(stability_attempt_records);
        all_records.extend(stream_attempt_records);
        all_records.extend([
            unknown,
            not_tested,
            failed,
            failed_not_tested,
            target_unavailable,
            unavailable_not_tested,
        ]);
        assert_eq!(store.append(all_records, now).unwrap(), 22);

        let stored = store.read(now).unwrap();
        assert_eq!(stored.len(), 22);
        proxyrift::observation_v2::validate_stage_transitions(&stored).unwrap();
        let stored_consumer_compatibility = stored
            .iter()
            .find(|record| {
                record.stage == ObservationStage::LightConsumerCompatibility
                    && record.attempt_index == 0
            })
            .unwrap();
        assert_eq!(
            stored_consumer_compatibility.outcome,
            ObservationOutcome::Pass
        );
        assert_eq!(stored_consumer_compatibility.evidence_kind, None);
        assert_eq!(stored_consumer_compatibility.probe_profile, None);
        assert_eq!(stored_consumer_compatibility.target_count, None);
        let precheck_record = stored
            .iter()
            .find(|record| {
                record.stage == ObservationStage::LightPrecheck
                    && record.outcome == ObservationOutcome::Pass
                    && record.attempt_index == 0
            })
            .unwrap();
        assert_eq!(precheck_record.target_count, Some(2));
        assert_eq!(precheck_record.target_success_count, Some(2));
        assert!(precheck_record.source_fingerprint.is_some());
        assert_eq!(
            precheck_record.source_fingerprint,
            Some(store.key().source_fingerprint(&source_identity).unwrap())
        );
        let stability_record = stored
            .iter()
            .find(|record| {
                record.stage == ObservationStage::Stability1MiB
                    && record.outcome == ObservationOutcome::Pass
                    && record.attempt_index == 0
            })
            .unwrap();
        assert_eq!(stability_record.target_count, Some(2));
        assert_eq!(stability_record.target_success_count, Some(2));
        let stream_record = stored
            .iter()
            .find(|record| {
                record.stage == ObservationStage::SustainedStream9MiB
                    && record.outcome == ObservationOutcome::Pass
                    && record.attempt_index == 0
            })
            .unwrap();
        assert_eq!(stream_record.target_count, Some(1));
        assert_eq!(stream_record.target_success_count, Some(1));
        let strict_record = stored
            .iter()
            .find(|record| {
                record.stage == ObservationStage::StrictValidation && record.attempt_index == 0
            })
            .unwrap();
        assert_eq!(strict_record.outcome, ObservationOutcome::Fail);
        assert_eq!(
            strict_record.failure_category,
            Some(FailureCategory::TlsFailure)
        );
        assert_eq!(strict_record.target_health, TargetHealth::Healthy);
        assert_eq!(strict_record.target_count, Some(4));
        assert_eq!(strict_record.target_success_count, Some(4));
        assert_eq!(strict_record.attempts, 3);
        assert_eq!(strict_record.successes, 0);
        assert_eq!(strict_record.bytes_transferred, Some(2_048));
        assert_eq!(strict_record.duration_ms, Some(250.0));

        let reconnect_record = stored
            .iter()
            .find(|record| record.stage == ObservationStage::Reconnect && record.attempt_index == 0)
            .unwrap();
        assert_eq!(reconnect_record.outcome, ObservationOutcome::Pass);
        assert_eq!(
            reconnect_record.probe_profile,
            Some(ProbeProfile::Reconnect)
        );
        assert_eq!(reconnect_record.attempts, 1);
        assert_eq!(reconnect_record.successes, 1);
        assert_eq!(reconnect_record.bytes_transferred, Some(1_024));
        assert_eq!(reconnect_record.duration_ms, Some(120.0));

        let attempt_fingerprint = store.key().candidate_fingerprint(attempt_config);
        let attempt_records = stored
            .iter()
            .filter(|record| {
                record.candidate_fingerprint == attempt_fingerprint && record.attempt_index > 0
            })
            .collect::<Vec<_>>();
        assert_eq!(attempt_records.len(), 3);
        let attempt_pass = attempt_records
            .iter()
            .find(|record| record.attempt_index == 1)
            .unwrap();
        assert_eq!(attempt_pass.stage, ObservationStage::StrictValidation);
        assert_eq!(attempt_pass.outcome, ObservationOutcome::Pass);
        assert_eq!(attempt_pass.bytes_transferred, Some(1_024));
        let attempt_fail = attempt_records
            .iter()
            .find(|record| record.attempt_index == 2)
            .unwrap();
        assert_eq!(attempt_fail.outcome, ObservationOutcome::Unknown);
        assert_eq!(
            attempt_fail.failure_category,
            Some(FailureCategory::TlsFailure)
        );
        let attempt_reconnect = attempt_records
            .iter()
            .find(|record| record.attempt_index == 3)
            .unwrap();
        assert_eq!(attempt_reconnect.stage, ObservationStage::Reconnect);
        assert_eq!(
            attempt_reconnect.probe_profile,
            Some(ProbeProfile::Reconnect)
        );
        assert_eq!(attempt_reconnect.outcome, ObservationOutcome::Pass);
        assert_eq!(attempt_reconnect.bytes_transferred, Some(512));
        assert_eq!(
            attempt_pass.target_fingerprint,
            Some(
                store
                    .key()
                    .target_fingerprint(
                        "https://attempt-pass-secret.invalid/probe?key=raw-attempt-pass-token"
                    )
                    .unwrap()
            )
        );

        let precheck_fingerprint = store.key().candidate_fingerprint(precheck_attempt_config);
        let precheck_attempt_records = stored
            .iter()
            .filter(|record| {
                record.candidate_fingerprint == precheck_fingerprint && record.attempt_index > 0
            })
            .collect::<Vec<_>>();
        assert_eq!(precheck_attempt_records.len(), 2);
        let precheck_pass = precheck_attempt_records
            .iter()
            .find(|record| record.attempt_index == 1)
            .unwrap();
        assert_eq!(precheck_pass.stage, ObservationStage::LightPrecheck);
        assert_eq!(
            precheck_pass.probe_profile,
            Some(ProbeProfile::LightPrecheck)
        );
        assert_eq!(precheck_pass.outcome, ObservationOutcome::Pass);
        assert_eq!(precheck_pass.bytes_transferred, Some(512));
        let precheck_fail = precheck_attempt_records
            .iter()
            .find(|record| record.attempt_index == 2)
            .unwrap();
        assert_eq!(precheck_fail.stage, ObservationStage::LightPrecheck);
        assert_eq!(
            precheck_fail.probe_profile,
            Some(ProbeProfile::LightPrecheck)
        );
        assert_eq!(precheck_fail.outcome, ObservationOutcome::Unknown);
        assert_eq!(
            precheck_fail.failure_category,
            Some(FailureCategory::ConnectionTimeout)
        );
        assert_eq!(
            precheck_pass.target_fingerprint,
            Some(
                store
                    .key()
                    .target_fingerprint(
                        "https://precheck-pass-secret.invalid/probe?key=raw-precheck-pass-token"
                    )
                    .unwrap()
            )
        );

        let stability_fingerprint = store.key().candidate_fingerprint(stability_attempt_config);
        let stability_attempt_records = stored
            .iter()
            .filter(|record| {
                record.candidate_fingerprint == stability_fingerprint && record.attempt_index > 0
            })
            .collect::<Vec<_>>();
        assert_eq!(stability_attempt_records.len(), 2);
        let stability_pass = stability_attempt_records
            .iter()
            .find(|record| record.attempt_index == 1)
            .unwrap();
        assert_eq!(stability_pass.stage, ObservationStage::Stability1MiB);
        assert_eq!(
            stability_pass.probe_profile,
            Some(ProbeProfile::Stability1MiB)
        );
        assert_eq!(stability_pass.outcome, ObservationOutcome::Pass);
        assert_eq!(stability_pass.bytes_transferred, Some(1_048_576));
        let stability_fail = stability_attempt_records
            .iter()
            .find(|record| record.attempt_index == 2)
            .unwrap();
        assert_eq!(stability_fail.stage, ObservationStage::Stability1MiB);
        assert_eq!(
            stability_fail.probe_profile,
            Some(ProbeProfile::Stability1MiB)
        );
        assert_eq!(stability_fail.outcome, ObservationOutcome::Unknown);
        assert_eq!(
            stability_fail.failure_category,
            Some(FailureCategory::MeasurementIncomplete)
        );
        assert_eq!(stability_fail.bytes_transferred, Some(64_000));
        assert_eq!(
            stability_pass.target_fingerprint,
            Some(
                store
                    .key()
                    .target_fingerprint(
                        "https://stability-pass-secret.invalid/1MiB?key=raw-stability-pass-token"
                    )
                    .unwrap()
            )
        );

        let stream_fingerprint = store.key().candidate_fingerprint(stream_attempt_config);
        let stream_attempt_records = stored
            .iter()
            .filter(|record| {
                record.candidate_fingerprint == stream_fingerprint && record.attempt_index > 0
            })
            .collect::<Vec<_>>();
        assert_eq!(stream_attempt_records.len(), 2);
        let stream_pass = stream_attempt_records
            .iter()
            .find(|record| record.attempt_index == 1)
            .unwrap();
        assert_eq!(stream_pass.stage, ObservationStage::SustainedStream9MiB);
        assert_eq!(
            stream_pass.probe_profile,
            Some(ProbeProfile::SustainedStream9MiB)
        );
        assert_eq!(stream_pass.outcome, ObservationOutcome::Pass);
        assert_eq!(stream_pass.bytes_transferred, Some(9_437_184));
        let stream_fail = stream_attempt_records
            .iter()
            .find(|record| record.attempt_index == 2)
            .unwrap();
        assert_eq!(stream_fail.stage, ObservationStage::SustainedStream9MiB);
        assert_eq!(
            stream_fail.probe_profile,
            Some(ProbeProfile::SustainedStream9MiB)
        );
        assert_eq!(stream_fail.outcome, ObservationOutcome::Unknown);
        assert_eq!(
            stream_fail.failure_category,
            Some(FailureCategory::MeasurementIncomplete)
        );
        assert_eq!(stream_fail.bytes_transferred, Some(0));
        assert_eq!(
            stream_pass.target_fingerprint,
            Some(
                store
                    .key()
                    .target_fingerprint(
                        "https://stream-pass-secret.invalid/9MiB?key=raw-stream-pass-token"
                    )
                    .unwrap()
            )
        );

        let unknown_record = stored
            .iter()
            .find(|record| {
                record.candidate_fingerprint == store.key().candidate_fingerprint(unknown_config)
                    && record.stage == ObservationStage::LightPrecheck
            })
            .unwrap();
        assert_eq!(unknown_record.outcome, ObservationOutcome::Unknown);
        assert_eq!(unknown_record.target_health, TargetHealth::Unknown);
        assert_eq!(
            unknown_record.failure_category,
            Some(FailureCategory::MeasurementError)
        );
        assert_eq!(unknown_record.attempts, 1);
        assert_eq!(unknown_record.target_count, Some(2));
        assert_eq!(unknown_record.target_success_count, Some(0));
        assert!(unknown_record.target_fingerprint.is_some());

        let failed_record = stored
            .iter()
            .find(|record| {
                record.candidate_fingerprint == store.key().candidate_fingerprint(failed_config)
                    && record.stage == ObservationStage::LightPrecheck
            })
            .unwrap();
        assert_eq!(failed_record.outcome, ObservationOutcome::Fail);
        assert_eq!(failed_record.target_health, TargetHealth::Healthy);
        assert_eq!(
            failed_record.failure_category,
            Some(FailureCategory::HardValidationFailed)
        );
        assert_eq!(failed_record.target_count, Some(4));
        assert_eq!(failed_record.target_success_count, Some(4));
        assert!(failed_record.target_fingerprint.is_some());

        let unavailable_record = stored
            .iter()
            .find(|record| {
                record.candidate_fingerprint
                    == store.key().candidate_fingerprint(unavailable_config)
                    && record.stage == ObservationStage::LightPrecheck
            })
            .unwrap();
        assert_eq!(
            unavailable_record.outcome,
            ObservationOutcome::TargetUnavailable
        );
        assert_eq!(unavailable_record.target_health, TargetHealth::Unavailable);
        assert_eq!(
            unavailable_record.failure_category,
            Some(FailureCategory::TargetUnavailable)
        );
        assert_eq!(unavailable_record.attempts, 0);
        assert_eq!(unavailable_record.target_count, Some(4));
        assert_eq!(unavailable_record.target_success_count, Some(0));
        assert!(unavailable_record.target_fingerprint.is_some());
        assert!(stored
            .iter()
            .filter(|record| {
                matches!(
                    record.stage,
                    ObservationStage::LightPrecheck
                        | ObservationStage::Stability1MiB
                        | ObservationStage::SustainedStream9MiB
                ) && record.outcome == ObservationOutcome::Pass
            })
            .all(|record| record.target_fingerprint.is_some()));
        assert!(stored.iter().any(|record| {
            record.outcome == ObservationOutcome::NotTested
                && record.target_health == TargetHealth::NotEvaluated
                && record.attempts == 0
        }));
        let rejected = stored
            .iter()
            .find(|record| record.stage == ObservationStage::PublicationEligibility)
            .unwrap();
        assert_eq!(rejected.outcome, ObservationOutcome::Fail);
        assert_eq!(
            rejected.failure_category,
            Some(FailureCategory::SelectionPolicyRejected)
        );
        assert_eq!(rejected.target_health, TargetHealth::NotEvaluated);

        let candidate_fingerprint = store.key().candidate_fingerprint(config);
        let candidate_records = stored
            .iter()
            .filter(|record| record.candidate_fingerprint == candidate_fingerprint)
            .cloned()
            .collect::<Vec<_>>();
        let features = super::light_training_features(config, Some(&precheck_metrics), 0.5, 5);
        let legacy_candidate_fingerprint = super::history_fingerprint(config);
        let row = super::adapt_observation_v2_speed_row(
            store.key(),
            &candidate_records,
            features,
            &legacy_candidate_fingerprint,
            2,
        )
        .unwrap()
        .unwrap();
        assert_eq!(row.features.len(), 19);
        assert_eq!(row.candidate_fingerprint, legacy_candidate_fingerprint);
        assert!(row.strict_pass);
        assert_eq!(row.transfer_pass, Some(true));
        assert_eq!(row.stream_pass, Some(true));
        assert_eq!(row.stream_throughput_kbps, 42_000.0);

        let failed_records = stored
            .iter()
            .filter(|record| {
                record.candidate_fingerprint == store.key().candidate_fingerprint(failed_config)
            })
            .cloned()
            .collect::<Vec<_>>();
        let failed_features = super::light_training_features(failed_config, None, 0.5, 5);
        assert!(super::adapt_observation_v2_speed_row(
            store.key(),
            &failed_records,
            failed_features,
            &super::history_fingerprint(failed_config),
            2,
        )
        .unwrap()
        .is_none());

        let unavailable_records = stored
            .iter()
            .filter(|record| {
                record.candidate_fingerprint
                    == store.key().candidate_fingerprint(unavailable_config)
            })
            .cloned()
            .collect::<Vec<_>>();
        let unavailable_features = super::light_training_features(unavailable_config, None, 0.5, 5);
        assert!(super::adapt_observation_v2_speed_row(
            store.key(),
            &unavailable_records,
            unavailable_features,
            &super::history_fingerprint(unavailable_config),
            2,
        )
        .unwrap()
        .is_none());

        let serialized = serde_json::to_string(&stored).unwrap()
            + &serde_json::to_string(&row.features).unwrap();
        let store_contents = std::fs::read_to_string(store.path()).unwrap();
        for secret in [
            "vless://",
            "private-user",
            "private-password",
            "proxy-secret.internal",
            "private-label",
            "precheck-secret.invalid",
            "stability-secret-a.invalid",
            "stream-secret.invalid",
            "strict-target.invalid",
            "reconnect-target.invalid",
            "https://source-a.invalid/subscriptions.txt",
            "https://source-b.invalid/subscriptions.txt",
            "failed-user",
            "failed-password",
            "failed-secret.invalid",
            "failed-token",
            "unavailable-user",
            "unavailable-password",
            "unavailable-secret.invalid",
            "unavailable-token",
            "attempt-user",
            "attempt-password",
            "attempt-token",
            "attempt-proxy-secret.invalid",
            "attempt-pass-secret.invalid",
            "raw-attempt-pass-token",
            "attempt-fail-secret.invalid",
            "raw-attempt-fail-token",
            "attempt-reconnect-secret.invalid",
            "raw-attempt-reconnect-token",
            "precheck-user",
            "precheck-password",
            "precheck-token",
            "precheck-proxy-secret.invalid",
            "precheck-pass-secret.invalid",
            "raw-precheck-pass-token",
            "precheck-fail-secret.invalid",
            "raw-precheck-fail-token",
            "stability-user",
            "stability-password",
            "stability-token",
            "stability-proxy-secret.invalid",
            "stability-pass-secret.invalid",
            "raw-stability-pass-token",
            "stability-fail-secret.invalid",
            "raw-stability-fail-token",
            "stream-user",
            "stream-password",
            "stream-token",
            "stream-proxy-secret.invalid",
            "stream-pass-secret.invalid",
            "raw-stream-pass-token",
            "stream-fail-secret.invalid",
            "raw-stream-fail-token",
        ] {
            assert!(!serialized.contains(secret));
            assert!(!store_contents.contains(secret));
        }

        if let Some(path) = controlled_artifact.as_ref() {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::copy(store.path(), path).unwrap();
            let artifact_contents = std::fs::read_to_string(path).unwrap();
            assert_eq!(artifact_contents, store_contents);
            for secret in [
                "vless://",
                "private-user",
                "private-password",
                "proxy-secret.internal",
                "failed-secret.invalid",
                "unavailable-secret.invalid",
                "attempt-proxy-secret.invalid",
                "attempt-pass-secret.invalid",
                "raw-attempt-pass-token",
                "attempt-fail-secret.invalid",
                "raw-attempt-fail-token",
                "attempt-reconnect-secret.invalid",
                "raw-attempt-reconnect-token",
                "precheck-proxy-secret.invalid",
                "precheck-pass-secret.invalid",
                "raw-precheck-pass-token",
                "precheck-fail-secret.invalid",
                "raw-precheck-fail-token",
                "stability-proxy-secret.invalid",
                "stability-pass-secret.invalid",
                "raw-stability-pass-token",
                "stability-fail-secret.invalid",
                "raw-stability-fail-token",
                "stream-proxy-secret.invalid",
                "stream-pass-secret.invalid",
                "raw-stream-pass-token",
                "stream-fail-secret.invalid",
                "raw-stream-fail-token",
            ] {
                assert!(!artifact_contents.contains(secret));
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

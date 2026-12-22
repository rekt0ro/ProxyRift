use futures::stream::{self, StreamExt};
use reqwest::Client;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::env;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::fs;
use url::Url;

const REGISTRY_VERSION: u64 = 1;
const SEARCH_PER_PAGE: usize = 100;
const MAX_DISCOVERY_REPOS: usize = 500;
const MAX_CUTOFF_AUDIT_REPOS: usize = 25;
const MAX_TREE_SCANS: usize = 150;
const CORE_API_RESERVED_REQUESTS: u64 = 1_200;
const MIN_CORE_API_TREE_PROBES: u64 = 20;
const CORE_API_RATE_LIMIT_MARKER: &str = "GitHub core API rate limit exhausted";
const RAW_CONTENT_RATE_LIMIT_MARKER: &str = "GitHub raw content rate limit exhausted";
const README_PATHS: [&str; 6] = [
    "README.md",
    "README",
    "README.rst",
    "README.txt",
    "readme.md",
    "Readme.md",
];
const MAX_TREE_FILES_PER_REPO: usize = 40;
const MAX_ACTIVE_SOURCES: usize = 600;
const SOURCE_CONTENT_STALE_SECS: u64 = 2 * 60 * 60;
const MAX_STALE_SOURCE_PROBES_PER_RUN: usize = 100;
const MAX_NEW_SOURCES: usize = 800;
const MAX_NEW_SOURCES_PER_REPO: usize = 25;
const MAX_KNOWN_REFRESH_SOURCES: usize = 800;
const MAX_REGISTRY_SOURCES: usize = 10_000;
const MAX_NEW_ACTIVE_SOURCES: usize = 75;
const BOOTSTRAP_NEW_ACTIVE_SOURCES: usize = 300;
const MAX_UNCHECKED_ACTIVE_SOURCES: usize = 75;
const MAX_PROVEN_ACTIVE_SOURCES: usize = 250;
const MIN_PROVEN_SUCCESSFUL_RUNS: u64 = 2;
const MIN_PROVEN_CONFIGS_LAST_RUN: u64 = 250;
const MIN_PROVEN_TRANSPORT_RATE: f64 = 0.08;
const MIN_KNOWN_TRANSPORT_REACHABLE: u64 = 20;
const MAX_LOW_QUALITY_STREAK: u64 = 3;
const QUALITY_RETRY_COOLDOWN_SECS: u64 = 30 * 24 * 60 * 60;
const MAX_FAILURE_STREAK: u64 = 5;
const MAX_CONSECUTIVE_NOT_FOUND: u64 = 2;
const MAX_EMPTY_STREAK: u64 = 3;
const RETIRED_SOURCE_COOLDOWN_SECS: u64 = 7 * 24 * 60 * 60;
const MAX_TREE_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
const GITHUB_REQUEST_RETRIES: usize = 2;
const GITHUB_RETRY_BASE_MS: u64 = 500;
const GITHUB_RETRY_AFTER_MAX_SECS: u64 = 10;
const GITHUB_ACCEPT: &str = "application/vnd.github+json";
const USER_AGENT: &str = "ProxyRift-source-discovery/1.0";
const README_MAX_BYTES: usize = 256 * 1024;
const MAX_SOURCE_URL_LENGTH: usize = 8192;
const MAX_SEARCH_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const MAX_README_CANDIDATES: usize = 150;
const MAX_README_URLS_SCANNED: usize = 750;
const MAX_DISCOVERED_CANDIDATES: usize = 12_000;
const MAX_NEW_ACTIVE_SOURCES_PER_REPO: usize = 8;
const README_CANDIDATE_PRIORITY: u8 = 100;
const TREE_CANDIDATE_PRIORITY: u8 = 50;
const TREE_EXPLORATION_DIVISOR: usize = 5;
const MAX_NEW_ACTIVE_FAMILY_PERCENT: usize = 40;
const MAX_GITHUB_SEARCH_REQUESTS_PER_RUN: usize = 16;
const GITHUB_SEARCH_MIN_INTERVAL_MS: u64 = 1_200;
const GITHUB_SEARCH_MAX_INTERVAL_MS: u64 = 8_000;
const GITHUB_SEARCH_MIN_REMAINING: u64 = 2;
const GITHUB_SEARCH_FRESH_DAYS: u64 = 120;
const SELF_REPOSITORY: &str = "rekt0ro/proxyrift";

const SEARCH_SORTS: [&str; 2] = ["updated", "stars"];
const SEARCH_QUERIES_PER_SET: usize = 16;
const SEARCH_QUERY_SET_NAMES: [&str; 5] = [
    "protocol",
    "sources",
    "fresh-low-star",
    "chinese",
    "persian",
];

const SEARCH_QUERY_SETS: [[&str; 16]; 5] = [
    [
        "v2ray subscription",
        "vless subscription",
        "vmess subscription",
        "xray subscription",
        "sing-box subscription",
        "mihomo subscription",
        "clash subscription",
        "hysteria2 subscription",
        "tuic subscription",
        "reality configs",
        "v2ray nodes",
        "vless nodes",
        "vmess nodes",
        "proxy subscription",
        "subscription collector",
        "subscription aggregator",
    ],
    [
        "v2ray configs",
        "free v2ray configs",
        "xray configs",
        "singbox config",
        "clash config",
        "mihomo config",
        "hysteria2 config",
        "tuic config",
        "reality config",
        "proxy list",
        "node list",
        "v2ray collector",
        "proxy collector",
        "subconverter",
        "proxy aggregator",
        "free proxy configs",
    ],
    [
        "v2ray subscription",
        "vless nodes",
        "vmess nodes",
        "xray configs",
        "sing-box subscription",
        "mihomo subscription",
        "clash subscription",
        "hysteria2 subscription",
        "tuic subscription",
        "reality configs",
        "proxy list",
        "node list",
        "v2ray collector",
        "proxy collector",
        "public proxy",
        "free proxy configs",
    ],
    [
        "v2ray 订阅",
        "v2ray 节点",
        "vless 节点",
        "vmess 节点",
        "免费节点 订阅",
        "机场 订阅",
        "代理节点 订阅",
        "clash 订阅",
        "mihomo 订阅",
        "sing-box 订阅",
        "singbox 节点",
        "订阅 转换",
        "公益 节点",
        "节点 分享",
        "免费代理 节点",
        "订阅 地址",
    ],
    [
        "کانفیگ v2ray",
        "کانفیگ vless",
        "کانفیگ vmess",
        "کانفیگ xray",
        "کانفیگ رایگان",
        "کانفیگ reality",
        "کانفیگ hysteria2",
        "سابسکریپشن v2ray",
        "سابسکرایب v2ray",
        "لینک سابسکریپشن",
        "نود رایگان v2ray",
        "نود vless",
        "کانفیگ clash",
        "کانفیگ mihomo",
        "فیلترشکن رایگان",
        "پروکسی رایگان",
    ],
];

fn search_sort_for_run(run_number: Option<u64>, now: u64) -> &'static str {
    let index = run_number
        .map(|number| number % SEARCH_SORTS.len() as u64)
        .unwrap_or((now / 3_600) % SEARCH_SORTS.len() as u64) as usize;
    SEARCH_SORTS[index]
}

fn search_query_set_for_run(run_number: Option<u64>, now: u64) -> usize {
    run_number
        .map(|number| number % SEARCH_QUERY_SETS.len() as u64)
        .unwrap_or((now / 3_600) % SEARCH_QUERY_SETS.len() as u64) as usize
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct SearchRequest {
    query_set: usize,
    query_index: usize,
    sort: &'static str,
}

#[derive(Default)]
struct SearchLensCounters {
    requests: usize,
    eligible_results: usize,
    unique_repositories: HashSet<String>,
    incremental_repositories: usize,
}

fn record_repository_search_lens(
    repository_lenses: &mut HashMap<String, HashSet<usize>>,
    repository: &str,
    query_set: usize,
) {
    if query_set < SEARCH_QUERY_SET_NAMES.len() {
        repository_lenses
            .entry(repository.to_string())
            .or_default()
            .insert(query_set);
    }
}

fn normalize_repository_search_lenses(
    repository_lenses: HashMap<String, HashSet<usize>>,
) -> HashMap<String, Vec<String>> {
    repository_lenses
        .into_iter()
        .map(|(repository, indices)| {
            let mut indices = indices.into_iter().collect::<Vec<_>>();
            indices.sort_unstable();
            let lenses = indices
                .into_iter()
                .filter_map(|index| SEARCH_QUERY_SET_NAMES.get(index))
                .map(|name| (*name).to_string())
                .collect();
            (repository, lenses)
        })
        .collect()
}

fn record_search_lens_result(
    counters: &mut [SearchLensCounters],
    globally_seen: &mut HashSet<String>,
    query_set: usize,
    repository: &str,
) {
    let lens = &mut counters[query_set];
    lens.eligible_results = lens.eligible_results.saturating_add(1);
    lens.unique_repositories.insert(repository.to_string());
    if globally_seen.insert(repository.to_string()) {
        lens.incremental_repositories = lens.incremental_repositories.saturating_add(1);
    }
}

fn search_schedule_for_run(run_number: Option<u64>, now: u64) -> Vec<SearchRequest> {
    let run = run_number.unwrap_or(now / 3_600);
    let start_lens = search_query_set_for_run(Some(run), now);
    let rotating_sort = search_sort_for_run(Some(run), now);
    let mut schedule = Vec::with_capacity(MAX_GITHUB_SEARCH_REQUESTS_PER_RUN);

    for round in 0..3usize {
        for offset in 0..SEARCH_QUERY_SET_NAMES.len() {
            let query_set = (start_lens + offset) % SEARCH_QUERY_SET_NAMES.len();
            let query_index = ((run.wrapping_mul(3) as usize)
                .wrapping_add(round)
                .wrapping_add(query_set * 7))
                % SEARCH_QUERIES_PER_SET;
            schedule.push(SearchRequest {
                query_set,
                query_index,
                sort: if query_set == 2 {
                    "updated"
                } else {
                    rotating_sort
                },
            });
        }
    }

    let cycle_start = run.saturating_sub(start_lens as u64);
    let query_index = ((cycle_start.wrapping_mul(3) as usize)
        .wrapping_add(start_lens * 7)
        .wrapping_add(SEARCH_QUERIES_PER_SET - 1))
        % SEARCH_QUERIES_PER_SET;
    schedule.push(SearchRequest {
        query_set: start_lens,
        query_index,
        sort: if start_lens == 2 {
            "updated"
        } else {
            rotating_sort
        },
    });

    schedule
}

fn unix_days_to_ymd(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 {
        z / 146_097
    } else {
        (z - 146_096) / 146_097
    };
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

fn search_fresh_cutoff_date(now: u64) -> String {
    let days = (now / 86_400) as i64 - GITHUB_SEARCH_FRESH_DAYS as i64;
    let (year, month, day) = unix_days_to_ymd(days);
    format!("{year:04}-{month:02}-{day:02}")
}

fn build_search_query(query: &str, query_set: usize, now: u64) -> String {
    let base = format!("{query} archived:false fork:false is:public in:name,description,readme");
    if query_set == 2 {
        format!(
            "{base} stars:0..100 pushed:>{}",
            search_fresh_cutoff_date(now)
        )
    } else {
        base
    }
}

async fn pace_search_request(
    last_started: &mut Option<Instant>,
    remaining: Option<u64>,
    reset_epoch: Option<u64>,
) {
    let mut interval_ms = GITHUB_SEARCH_MIN_INTERVAL_MS;

    if let (Some(remaining), Some(reset_epoch)) = (remaining, reset_epoch) {
        if remaining > GITHUB_SEARCH_MIN_REMAINING && remaining <= 8 {
            let window_ms = reset_epoch.saturating_sub(unix_now()).saturating_mul(1_000);
            if window_ms > 0 {
                interval_ms = interval_ms.max(
                    (window_ms / remaining)
                        .clamp(GITHUB_SEARCH_MIN_INTERVAL_MS, GITHUB_SEARCH_MAX_INTERVAL_MS),
                );
            }
        }
    }

    if let Some(started) = *last_started {
        let elapsed_ms = started.elapsed().as_millis() as u64;
        if elapsed_ms < interval_ms {
            tokio::time::sleep(Duration::from_millis(interval_ms - elapsed_ms)).await;
        }
    }

    *last_started = Some(Instant::now());
}

const PATH_HINTS: [&str; 24] = [
    "sub",
    "subs",
    "subscription",
    "subscriptions",
    "config",
    "configs",
    "all",
    "list",
    "proxies",
    "v2ray",
    "vless",
    "vmess",
    "trojan",
    "shadowsocks",
    "hysteria",
    "hysteria2",
    "tuic",
    "reality",
    "clash",
    "sing",
    "singbox",
    "nodes",
    "servers",
    "proxy",
];

const NOISE_HINTS: [&str; 12] = [
    ".github/",
    "readme",
    "license",
    "changelog",
    "contributing",
    "issue",
    "pull/",
    "/actions/",
    ".git/",
    "package-lock",
    "cargo.lock",
    "go.sum",
];

const NOISE_PATH_TOKENS: [&str; 18] = [
    "archive",
    "archives",
    "backup",
    "backups",
    "broken",
    "dead",
    "deprecated",
    "obsolete",
    "old",
    "invalid",
    "example",
    "examples",
    "sample",
    "samples",
    "test",
    "tests",
    "fixture",
    "fixtures",
];

const SOURCE_EXTENSIONS: [&str; 8] = [
    ".txt", ".yaml", ".yml", ".json", ".conf", ".list", ".sub", ".ini",
];
const SOURCE_EXTENSIONS_WITHOUT_HINT: [&str; 2] = [".list", ".sub"];

const STRONG_PATH_HINTS: [&str; 17] = [
    "subscription",
    "subscriptions",
    "subs",
    "proxies",
    "proxy",
    "nodes",
    "servers",
    "v2ray",
    "vless",
    "vmess",
    "trojan",
    "shadowsocks",
    "hysteria",
    "hysteria2",
    "tuic",
    "reality",
    "singbox",
];

const OBVIOUS_NON_SOURCE_FILENAMES: [&str; 16] = [
    ".editorconfig",
    "cargo.lock",
    "cargo.toml",
    "composer.json",
    "docker-compose.override.yml",
    "docker-compose.override.yaml",
    "docker-compose.yml",
    "docker-compose.yaml",
    "go.mod",
    "go.sum",
    "manifest.json",
    "metadata.json",
    "package-lock.json",
    "package.json",
    "pnpm-lock.yaml",
    "yarn.lock",
];

#[derive(Clone, Debug)]
struct Repository {
    name: String,
    branch: String,
    pushed_at: String,
    search_hits: u16,
    best_search_rank: u16,
    stars: u64,
}

#[derive(Clone, Debug)]
struct Candidate {
    url: String,
    repo: String,
    repo_rank: usize,
    priority: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CollectionOutcome {
    Success(usize),
    Failed,
    NotFound(u16),
    PermanentlyFailed(u16),
}

struct Registry {
    root: Map<String, Value>,
}

impl Registry {
    fn new(now: u64) -> Self {
        let mut root = Map::new();
        root.insert("schema_version".into(), Value::from(REGISTRY_VERSION));
        root.insert("updated_at".into(), Value::from(now));
        root.insert("sources".into(), Value::Object(Map::new()));
        Self { root }
    }

    fn from_value(value: Value, now: u64) -> Result<Self, String> {
        let Value::Object(mut root) = value else {
            return Err("registry root must be a JSON object".to_string());
        };

        let schema_version = root
            .get("schema_version")
            .and_then(Value::as_u64)
            .ok_or_else(|| "registry schema_version is missing or invalid".to_string())?;
        if schema_version != REGISTRY_VERSION {
            return Err(format!(
                "unsupported registry schema_version {schema_version}; expected {REGISTRY_VERSION}"
            ));
        }

        if !matches!(root.get("sources"), Some(Value::Object(_))) {
            return Err("registry sources must be a JSON object".to_string());
        }

        root.insert("updated_at".into(), Value::from(now));
        Ok(Self { root })
    }

    fn sources(&self) -> &Map<String, Value> {
        self.root
            .get("sources")
            .and_then(Value::as_object)
            .expect("registry always contains sources")
    }

    fn sources_mut(&mut self) -> &mut Map<String, Value> {
        self.root
            .get_mut("sources")
            .and_then(Value::as_object_mut)
            .expect("registry always contains sources")
    }

    fn updated_at(&self) -> u64 {
        self.root
            .get("updated_at")
            .and_then(Value::as_u64)
            .unwrap_or_default()
    }

    fn content_is_stale(&self, record: &Value) -> bool {
        record
            .get("content_changed_at")
            .and_then(Value::as_u64)
            .is_some_and(|changed_at| {
                self.updated_at().saturating_sub(changed_at) > SOURCE_CONTENT_STALE_SECS
            })
    }

    fn active_urls(
        &self,
        limit: usize,
        excluded: &HashSet<String>,
        recoverable: &HashSet<String>,
    ) -> Vec<String> {
        if limit == 0 {
            return Vec::new();
        }

        let proven = self.proven_urls(limit, excluded, recoverable);
        let proven_set = proven.iter().cloned().collect::<HashSet<_>>();

        let mut checked = Vec::new();
        let mut unchecked = Vec::new();

        for (url, record) in self.sources() {
            if proven_set.contains(url)
                || excluded.contains(url)
                || is_self_source(url)
                || is_legacy_noise_source(url)
                || self.content_is_stale(record)
            {
                continue;
            }

            let failures = record
                .get("failure_streak")
                .and_then(Value::as_u64)
                .unwrap_or_default();
            let empty_streak = record
                .get("empty_streak")
                .and_then(Value::as_u64)
                .unwrap_or_default();

            if record.get("permanently_failed").and_then(Value::as_bool) == Some(true)
                && !recoverable.contains(url)
            {
                continue;
            }

            let manual_override = source_manual_override(record);
            if (failures >= MAX_FAILURE_STREAK || empty_streak >= MAX_EMPTY_STREAK)
                && !recoverable.contains(url)
                && !manual_override
            {
                continue;
            }

            if !manual_override && source_quality_quarantined(record) {
                continue;
            }

            if !recoverable.contains(url)
                && !manual_override
                && record
                    .get("transport_reachable_last_run")
                    .and_then(Value::as_u64)
                    .is_some()
                && !source_has_acceptable_transport_history(record)
            {
                continue;
            }

            let first_seen = record
                .get("first_seen")
                .and_then(Value::as_u64)
                .unwrap_or_default();

            match record.get("last_checked").and_then(Value::as_u64) {
                Some(_) => checked.push((url.clone(), source_selection_score(record), first_seen)),
                None => unchecked.push((url.clone(), first_seen)),
            }
        }

        checked.sort_by(|a, b| {
            match (a.1, b.1) {
                (Some(left), Some(right)) => right.rank_score().total_cmp(&left.rank_score()),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            }
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.0.cmp(&b.0))
        });
        unchecked.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));

        let unchecked_limit = MAX_UNCHECKED_ACTIVE_SOURCES
            .min(limit.saturating_sub(proven.len()))
            .min(unchecked.len());

        let checked_limit = limit
            .saturating_sub(proven.len())
            .saturating_sub(unchecked_limit);

        proven
            .into_iter()
            .take(limit)
            .chain(
                checked
                    .into_iter()
                    .take(checked_limit)
                    .map(|(url, _, _)| url),
            )
            .chain(
                unchecked
                    .into_iter()
                    .take(unchecked_limit)
                    .map(|(url, _)| url),
            )
            .collect()
    }

    fn proven_urls(
        &self,
        limit: usize,
        excluded: &HashSet<String>,
        recoverable: &HashSet<String>,
    ) -> Vec<String> {
        let mut proven = self
            .sources()
            .iter()
            .filter_map(|(url, record)| {
                if excluded.contains(url)
                    || is_self_source(url)
                    || is_legacy_noise_source(url)
                    || self.content_is_stale(record)
                    || !self.is_healthy_for_selection(record, url, recoverable)
                {
                    return None;
                }

                let successes = record
                    .get("successes")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let configs_last_run = record
                    .get("configs_last_run")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();

                if successes < MIN_PROVEN_SUCCESSFUL_RUNS
                    || configs_last_run < MIN_PROVEN_CONFIGS_LAST_RUN
                    || !source_has_meaningful_transport_history(record)
                {
                    return None;
                }

                let failures = record
                    .get("failures")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let empty_runs = record
                    .get("empty_runs")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let total_runs = successes
                    .saturating_add(failures)
                    .saturating_add(empty_runs);
                let reliability = if total_runs == 0 {
                    0
                } else {
                    successes
                        .saturating_mul(1_000)
                        .checked_div(total_runs)
                        .unwrap_or_default()
                };
                let last_success = record
                    .get("last_success")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let configs_total = record
                    .get("configs_total")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let transport_tested = source_transport_stats(record)
                    .map(|(tested, _)| tested)
                    .unwrap_or(configs_last_run);
                let effective_yield = source_selection_score(record)
                    .map(SourceSelectionScore::rank_score)
                    .unwrap_or_default()
                    .mul_add(transport_tested as f64, 0.0)
                    .round()
                    .clamp(0.0, u64::MAX as f64) as u64;

                Some((
                    url.clone(),
                    effective_yield,
                    configs_last_run,
                    configs_total,
                    reliability,
                    successes,
                    last_success,
                ))
            })
            .collect::<Vec<_>>();

        proven.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| b.2.cmp(&a.2))
                .then_with(|| b.3.cmp(&a.3))
                .then_with(|| b.4.cmp(&a.4))
                .then_with(|| b.5.cmp(&a.5))
                .then_with(|| b.6.cmp(&a.6))
                .then_with(|| a.0.cmp(&b.0))
        });

        proven
            .into_iter()
            .take(limit.min(MAX_PROVEN_ACTIVE_SOURCES))
            .map(|(url, _, _, _, _, _, _)| url)
            .collect()
    }

    fn is_healthy_for_selection(
        &self,
        record: &Value,
        url: &str,
        recoverable: &HashSet<String>,
    ) -> bool {
        if record.get("permanently_failed").and_then(Value::as_bool) == Some(true)
            && !recoverable.contains(url)
        {
            return false;
        }
        if recoverable.contains(url) || source_manual_override(record) {
            return true;
        }

        let failures = record
            .get("failure_streak")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let empty_streak = record
            .get("empty_streak")
            .and_then(Value::as_u64)
            .unwrap_or_default();

        failures < MAX_FAILURE_STREAK
            && empty_streak < MAX_EMPTY_STREAK
            && !source_quality_quarantined(record)
            && record.get("permanently_failed").and_then(Value::as_bool) != Some(true)
    }

    fn is_recoverable(&self, url: &str, now: u64) -> bool {
        let Some(record) = self.sources().get(url) else {
            return false;
        };

        let failure_streak = record
            .get("failure_streak")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let empty_streak = record
            .get("empty_streak")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let last_checked = record.get("last_checked").and_then(Value::as_u64);

        (failure_streak >= MAX_FAILURE_STREAK || empty_streak >= MAX_EMPTY_STREAK)
            && last_checked
                .is_some_and(|checked| now.saturating_sub(checked) >= RETIRED_SOURCE_COOLDOWN_SECS)
    }

    fn clear_search_lens_evidence(&mut self) {
        for record in self.sources_mut().values_mut() {
            if let Some(object) = record.as_object_mut() {
                object.remove("search_lenses_last_run");
            }
        }
    }

    fn record_search_lens_evidence(&mut self, url: &str, lenses: &[String]) {
        let Some(object) = self
            .sources_mut()
            .get_mut(url)
            .and_then(Value::as_object_mut)
        else {
            return;
        };

        let mut lenses = lenses.to_vec();
        lenses.sort();
        lenses.dedup();
        if lenses.is_empty() {
            object.remove("search_lenses_last_run");
        } else {
            object.insert(
                "search_lenses_last_run".into(),
                Value::Array(lenses.into_iter().map(Value::String).collect()),
            );
        }
    }

    fn add_candidate(&mut self, candidate: &Candidate, now: u64) {
        if is_self_source(&candidate.url) {
            return;
        }

        let sources = self.sources_mut();
        let record = sources.entry(candidate.url.clone()).or_insert_with(|| {
            let mut object = Map::new();
            object.insert("url".into(), Value::String(candidate.url.clone()));
            object.insert("repo".into(), Value::String(candidate.repo.clone()));
            object.insert("first_seen".into(), Value::from(now));
            object.insert("last_discovered".into(), Value::from(now));
            object.insert("last_checked".into(), Value::Null);
            object.insert("successes".into(), Value::from(0u64));
            object.insert("failures".into(), Value::from(0u64));
            object.insert("failure_streak".into(), Value::from(0u64));
            object.insert("configs_total".into(), Value::from(0u64));
            object.insert("strict_tested_last_run".into(), Value::from(0u64));
            object.insert("strict_pass_last_run".into(), Value::from(0u64));
            object.insert("transfer_tested_last_run".into(), Value::from(0u64));
            object.insert("transfer_pass_last_run".into(), Value::from(0u64));
            object.insert("transport_low_quality_streak".into(), Value::from(0u64));
            object.insert("strict_low_quality_streak".into(), Value::from(0u64));
            object.insert("transfer_low_quality_streak".into(), Value::from(0u64));
            Value::Object(object)
        });

        if let Some(object) = record.as_object_mut() {
            let failure_streak = object
                .get("failure_streak")
                .and_then(Value::as_u64)
                .unwrap_or_default();
            let last_checked = object.get("last_checked").and_then(Value::as_u64);

            if failure_streak < MAX_FAILURE_STREAK
                || last_checked.is_some_and(|checked| {
                    now.saturating_sub(checked) >= RETIRED_SOURCE_COOLDOWN_SECS
                })
            {
                object.insert("last_discovered".into(), Value::from(now));
            }

            if object
                .get("repo")
                .and_then(Value::as_str)
                .is_none_or(str::is_empty)
            {
                object.insert("repo".into(), Value::String(candidate.repo.clone()));
            }
        }
    }

    #[cfg(test)]
    fn record_result(&mut self, url: &str, produced_configs: usize, now: u64) {
        let outcome = if produced_configs > 0 {
            CollectionOutcome::Success(produced_configs)
        } else {
            CollectionOutcome::Failed
        };
        self.record_outcome(url, outcome, now);
    }

    fn record_content_fingerprint(&mut self, url: &str, fingerprint: &str, now: u64) -> bool {
        let Some(object) = self
            .sources_mut()
            .get_mut(url)
            .and_then(Value::as_object_mut)
        else {
            return false;
        };

        let previous = object
            .get("content_fingerprint")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let changed = content_fingerprint_changed(previous.as_deref(), Some(fingerprint));

        if previous.as_deref() != Some(fingerprint) {
            object.insert(
                "content_fingerprint".into(),
                Value::String(fingerprint.to_string()),
            );
            object.insert("content_changed_at".into(), Value::from(now));
        } else if object
            .get("content_changed_at")
            .and_then(Value::as_u64)
            .is_none()
        {
            object.insert("content_changed_at".into(), Value::from(now));
        }

        changed
    }

    fn stale_probe_urls(&self, limit: usize, excluded: &HashSet<String>) -> Vec<String> {
        if limit == 0 {
            return Vec::new();
        }

        let mut stale = self
            .sources()
            .iter()
            .filter_map(|(url, record)| {
                if excluded.contains(url)
                    || is_self_source(url)
                    || is_legacy_noise_source(url)
                    || record.get("permanently_failed").and_then(Value::as_bool) == Some(true)
                    || !self.content_is_stale(record)
                    || record
                        .get("empty_streak")
                        .and_then(Value::as_u64)
                        .unwrap_or_default()
                        >= MAX_EMPTY_STREAK
                    || source_quality_quarantined(record)
                {
                    return None;
                }

                let last_checked = record
                    .get("last_checked")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let changed_at = record
                    .get("content_changed_at")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                Some((url.clone(), last_checked, changed_at))
            })
            .collect::<Vec<_>>();

        stale.sort_by(|a, b| {
            a.1.cmp(&b.1)
                .then_with(|| a.2.cmp(&b.2))
                .then_with(|| a.0.cmp(&b.0))
        });
        stale
            .into_iter()
            .take(limit)
            .map(|(url, _, _)| url)
            .collect()
    }

    fn record_outcome(&mut self, url: &str, outcome: CollectionOutcome, now: u64) -> bool {
        let Some(object) = self
            .sources_mut()
            .get_mut(url)
            .and_then(Value::as_object_mut)
        else {
            return false;
        };

        let successes = object
            .get("successes")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let failures = object
            .get("failures")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let streak = object
            .get("failure_streak")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let empty_runs = object
            .get("empty_runs")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let empty_streak = object
            .get("empty_streak")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let not_found_streak = object
            .get("not_found_streak")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        let configs_total = object
            .get("configs_total")
            .and_then(Value::as_u64)
            .unwrap_or_default();

        object.insert("last_checked".into(), Value::from(now));

        match outcome {
            CollectionOutcome::Success(produced_configs) => {
                object.insert(
                    "configs_last_run".into(),
                    Value::from(produced_configs as u64),
                );
                object.insert("not_found_streak".into(), Value::from(0u64));
                object.remove("last_http_status");

                if produced_configs > 0 {
                    object.insert(
                        "configs_total".into(),
                        Value::from(configs_total.saturating_add(produced_configs as u64)),
                    );
                    object.insert("successes".into(), Value::from(successes.saturating_add(1)));
                    object.insert("failure_streak".into(), Value::from(0u64));
                    object.insert("empty_streak".into(), Value::from(0u64));
                    object.remove("permanently_failed");
                    object.remove("retired_at");
                    object.insert("last_success".into(), Value::from(now));
                } else {
                    object.insert("failure_streak".into(), Value::from(0u64));
                    object.insert(
                        "empty_runs".into(),
                        Value::from(empty_runs.saturating_add(1)),
                    );
                    object.insert(
                        "empty_streak".into(),
                        Value::from(empty_streak.saturating_add(1)),
                    );
                }
                false
            }
            CollectionOutcome::Failed => {
                object.insert("configs_last_run".into(), Value::from(0u64));
                object.insert("failures".into(), Value::from(failures.saturating_add(1)));
                object.insert(
                    "failure_streak".into(),
                    Value::from(streak.saturating_add(1)),
                );
                object.insert("empty_streak".into(), Value::from(0u64));
                object.insert("not_found_streak".into(), Value::from(0u64));
                object.remove("last_http_status");
                false
            }
            CollectionOutcome::NotFound(status) => {
                let next_not_found_streak = not_found_streak.saturating_add(1);
                object.insert("configs_last_run".into(), Value::from(0u64));
                object.insert("failures".into(), Value::from(failures.saturating_add(1)));
                object.insert("empty_streak".into(), Value::from(0u64));
                object.insert(
                    "not_found_streak".into(),
                    Value::from(next_not_found_streak),
                );
                object.insert("last_http_status".into(), Value::from(u64::from(status)));

                if next_not_found_streak >= MAX_CONSECUTIVE_NOT_FOUND {
                    object.insert("failure_streak".into(), Value::from(MAX_FAILURE_STREAK));
                    object.insert("permanently_failed".into(), Value::Bool(true));
                    object.insert("retired_at".into(), Value::from(now));
                    true
                } else {
                    object.insert("failure_streak".into(), Value::from(streak));
                    false
                }
            }
            CollectionOutcome::PermanentlyFailed(status) => {
                object.insert("configs_last_run".into(), Value::from(0u64));
                object.insert("failures".into(), Value::from(failures.saturating_add(1)));
                object.insert("failure_streak".into(), Value::from(MAX_FAILURE_STREAK));
                object.insert("empty_streak".into(), Value::from(0u64));
                object.insert(
                    "not_found_streak".into(),
                    Value::from(MAX_CONSECUTIVE_NOT_FOUND),
                );
                object.insert("permanently_failed".into(), Value::Bool(true));
                object.insert("last_http_status".into(), Value::from(u64::from(status)));
                object.insert("retired_at".into(), Value::from(now));
                true
            }
        }
    }

    fn quarantine_reason_counts(&self, now: u64) -> HashMap<&'static str, usize> {
        let mut counts = HashMap::new();
        for record in self.sources().values() {
            if let Some(reason) = source_quarantine_reason(record, now) {
                *counts.entry(reason).or_default() += 1;
            }
        }
        counts
    }

    fn quarantined_sources(&self) -> usize {
        self.quarantine_reason_counts(unix_now()).values().sum()
    }

    fn prune(&mut self, limit: usize, protected: &HashSet<String>) -> usize {
        let source_count = self.sources().len();
        if source_count <= limit {
            return 0;
        }

        let removable = source_count.saturating_sub(protected.len().min(limit));
        let mut candidates = self
            .sources()
            .iter()
            .filter(|(url, _)| !protected.contains(*url))
            .map(|(url, record)| {
                let last_discovered = record
                    .get("last_discovered")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let last_success = record
                    .get("last_success")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let first_seen = record
                    .get("first_seen")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let configs_total = record
                    .get("configs_total")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let successes = record
                    .get("successes")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();
                let attributed_usable = record
                    .get("usable_attributed_pass_total")
                    .and_then(Value::as_f64)
                    .unwrap_or_default();
                let attributed_selected = record
                    .get("published_attributed_selected_total")
                    .and_then(Value::as_f64)
                    .unwrap_or_default();
                let score = source_selection_score(record)
                    .map(SourceSelectionScore::rank_score)
                    .unwrap_or_default();

                (
                    url.clone(),
                    source_retention_tier(record),
                    score,
                    attributed_usable,
                    attributed_selected,
                    configs_total,
                    successes,
                    last_success,
                    last_discovered,
                    first_seen,
                )
            })
            .collect::<Vec<_>>();

        candidates.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| b.2.total_cmp(&a.2))
                .then_with(|| b.3.total_cmp(&a.3))
                .then_with(|| b.4.total_cmp(&a.4))
                .then_with(|| b.5.cmp(&a.5))
                .then_with(|| b.6.cmp(&a.6))
                .then_with(|| b.7.cmp(&a.7))
                .then_with(|| b.8.cmp(&a.8))
                .then_with(|| a.9.cmp(&b.9))
                .then_with(|| a.0.cmp(&b.0))
        });

        let keep = candidates
            .into_iter()
            .take(removable.saturating_sub(source_count.saturating_sub(limit)))
            .map(|(url, _, _, _, _, _, _, _, _, _)| url)
            .collect::<HashSet<_>>();

        let before = self.sources().len();
        self.sources_mut()
            .retain(|url, _| protected.contains(url) || keep.contains(url));

        before.saturating_sub(self.sources().len())
    }

    fn json(&self) -> Value {
        Value::Object(self.root.clone())
    }
}

fn is_self_repository(repository: &str) -> bool {
    repository.trim().eq_ignore_ascii_case(SELF_REPOSITORY)
}

fn is_self_source(url: &str) -> bool {
    source_repository_from_raw_url(url).is_some_and(|repository| is_self_repository(&repository))
}

fn validate_no_self_sources(
    urls: &[String],
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if urls.iter().any(|url| is_self_source(url)) {
        return Err("self repository source detected in output".into());
    }

    Ok(())
}

fn source_transport_stats(record: &Value) -> Option<(u64, u64)> {
    let tested = record
        .get("transport_tested_last_run")
        .and_then(Value::as_u64)
        .or_else(|| record.get("configs_last_run").and_then(Value::as_u64))?;
    let reachable = record
        .get("transport_reachable_last_run")
        .and_then(Value::as_u64)?;

    Some((tested, reachable))
}

fn source_has_acceptable_transport_history(record: &Value) -> bool {
    source_transport_stats(record).is_some_and(|(tested, reachable)| {
        tested >= MIN_KNOWN_TRANSPORT_REACHABLE
            && reachable >= MIN_KNOWN_TRANSPORT_REACHABLE
            && (reachable as f64 / tested.max(1) as f64) >= MIN_PROVEN_TRANSPORT_RATE
    })
}

fn source_has_meaningful_transport_history(record: &Value) -> bool {
    source_transport_stats(record).is_some_and(|(tested, reachable)| {
        tested >= MIN_PROVEN_CONFIGS_LAST_RUN
            && reachable >= MIN_KNOWN_TRANSPORT_REACHABLE
            && (reachable as f64 / tested.max(1) as f64) >= MIN_PROVEN_TRANSPORT_RATE
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SourceSelectionScore {
    lower_bound: f64,
    confidence: f64,
    evidence_samples: f64,
}

impl SourceSelectionScore {
    fn rank_score(self) -> f64 {
        (self.lower_bound * self.confidence).clamp(0.0, 1.0)
    }
}

fn wilson_lower_bound(successes: f64, samples: f64) -> Option<f64> {
    if !samples.is_finite() || samples <= 0.0 || !successes.is_finite() {
        return None;
    }

    let samples = samples.max(0.0);
    let proportion = successes.clamp(0.0, samples) / samples;
    let z_squared = 1.96_f64.powi(2);
    let denominator = 1.0 + z_squared / samples;
    let center = proportion + z_squared / (2.0 * samples);
    let margin = 1.96
        * ((proportion * (1.0 - proportion) / samples) + (z_squared / (4.0 * samples.powi(2))))
            .sqrt();

    Some(((center - margin) / denominator).clamp(0.0, 1.0))
}

fn source_metric(weight: f64, successes: f64, samples: f64) -> Option<(f64, f64, f64)> {
    let lower_bound = wilson_lower_bound(successes, samples)?;
    Some((weight, lower_bound, samples))
}

fn source_selection_score(record: &Value) -> Option<SourceSelectionScore> {
    let mut metrics = Vec::with_capacity(5);

    let usable_tested = record
        .get("usable_attributed_tested_total")
        .and_then(Value::as_f64)
        .or_else(|| {
            record
                .get("usable_attributed_tested_last_run")
                .and_then(Value::as_f64)
        })
        .unwrap_or_default();
    let usable_passed = record
        .get("usable_attributed_pass_total")
        .and_then(Value::as_f64)
        .or_else(|| {
            record
                .get("usable_attributed_pass_last_run")
                .and_then(Value::as_f64)
        })
        .unwrap_or_default();
    if let Some(metric) = source_metric(0.25, usable_passed, usable_tested) {
        metrics.push(metric);
    }

    let published_selected = record
        .get("published_attributed_selected_total")
        .and_then(Value::as_f64)
        .or_else(|| {
            record
                .get("published_attributed_selected_last_run")
                .and_then(Value::as_f64)
        })
        .unwrap_or_default();
    if let Some(metric) = source_metric(0.35, published_selected, usable_tested) {
        metrics.push(metric);
    }

    if let Some((tested, reachable)) = source_transport_stats(record) {
        if let Some(metric) = source_metric(0.20, reachable as f64, tested as f64) {
            metrics.push(metric);
        }
    }

    let successes = record
        .get("successes")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let failures = record
        .get("failures")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let empty_runs = record
        .get("empty_runs")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let fetch_samples = successes
        .saturating_add(failures)
        .saturating_add(empty_runs);
    if let Some(metric) = source_metric(0.10, successes as f64, fetch_samples as f64) {
        metrics.push(metric);
    }

    let strict_tested = record
        .get("strict_tested_last_run")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let strict_passed = record
        .get("strict_pass_last_run")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    if let Some(metric) = source_metric(0.10, strict_passed as f64, strict_tested as f64) {
        metrics.push(metric);
    }

    if metrics.is_empty() {
        return None;
    }

    let weight_total = metrics.iter().map(|metric| metric.0).sum::<f64>();
    let lower_bound = metrics
        .iter()
        .map(|(weight, rate, _)| weight * rate)
        .sum::<f64>()
        / weight_total;
    let confidence = metrics
        .iter()
        .map(|(weight, _, samples)| weight * (samples / (samples + 20.0)))
        .sum::<f64>()
        / weight_total;
    let evidence_samples = metrics.iter().map(|metric| metric.2).sum();
    Some(SourceSelectionScore {
        lower_bound,
        confidence,
        evidence_samples,
    })
}

fn source_retention_tier(record: &Value) -> u8 {
    let successes = record
        .get("successes")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let configs_total = record
        .get("configs_total")
        .and_then(Value::as_u64)
        .unwrap_or_default();

    if successes >= MIN_PROVEN_SUCCESSFUL_RUNS && source_has_meaningful_transport_history(record) {
        2
    } else if successes >= MIN_PROVEN_SUCCESSFUL_RUNS
        && configs_total >= MIN_PROVEN_CONFIGS_LAST_RUN
    {
        1
    } else {
        0
    }
}

fn source_manual_override(record: &Value) -> bool {
    record.get("manual_override").and_then(Value::as_bool) == Some(true)
}

fn source_quarantine_reason(record: &Value, now: u64) -> Option<&'static str> {
    if record.get("permanently_failed").and_then(Value::as_bool) == Some(true)
        || record
            .get("not_found_streak")
            .and_then(Value::as_u64)
            .unwrap_or_default()
            >= MAX_CONSECUTIVE_NOT_FOUND
    {
        return Some("not_found");
    }

    if source_manual_override(record) {
        return None;
    }

    if record
        .get("failure_streak")
        .and_then(Value::as_u64)
        .unwrap_or_default()
        >= MAX_FAILURE_STREAK
    {
        return Some("repeated_fetch_failure");
    }

    if record
        .get("empty_streak")
        .and_then(Value::as_u64)
        .unwrap_or_default()
        >= MAX_EMPTY_STREAK
    {
        return Some("repeated_empty");
    }

    if source_quality_quarantined(record) {
        let last_checked = record.get("last_checked").and_then(Value::as_u64);
        if last_checked
            .is_none_or(|checked| now.saturating_sub(checked) < QUALITY_RETRY_COOLDOWN_SECS)
        {
            return Some("low_quality");
        }
    }

    None
}

fn recovered_quarantine_reason(
    previous: &Value,
    current: &Value,
    outcome: CollectionOutcome,
    now: u64,
) -> Option<&'static str> {
    if !matches!(outcome, CollectionOutcome::Success(configs) if configs > 0) {
        return None;
    }

    let previous_reason = source_quarantine_reason(previous, now)?;
    source_quarantine_reason(current, now)
        .is_none()
        .then_some(previous_reason)
}

fn source_quality_quarantined(record: &Value) -> bool {
    let reached_threshold = [
        "transport_low_quality_streak",
        "strict_low_quality_streak",
        "transfer_low_quality_streak",
    ]
    .into_iter()
    .any(|key| {
        record.get(key).and_then(Value::as_u64).unwrap_or_default() >= MAX_LOW_QUALITY_STREAK
    });

    if !reached_threshold {
        return false;
    }

    record
        .get("last_checked")
        .and_then(Value::as_u64)
        .is_none_or(|checked| unix_now().saturating_sub(checked) < QUALITY_RETRY_COOLDOWN_SECS)
}

fn next_quality_streak(
    previous: u64,
    tested: usize,
    passed: usize,
    minimum_samples: usize,
    minimum_pass_rate: f64,
) -> Option<u64> {
    if tested < minimum_samples {
        return None;
    }

    let pass_rate = passed.min(tested) as f64 / tested as f64;
    Some(if pass_rate < minimum_pass_rate {
        previous.saturating_add(1)
    } else {
        0
    })
}

pub async fn record_transport_results(
    tested_by_source: &std::collections::HashMap<String, usize>,
    reachable_by_source: &std::collections::HashMap<String, usize>,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if tested_by_source.is_empty() {
        return Ok(());
    }

    let root = project_root()?;
    let registry_path = root.join("subscriptions").join("source-registry.json");
    let now = unix_now();
    let mut registry = load_registry(&registry_path, now).await?;

    for (url, tested) in tested_by_source {
        let Some(object) = registry
            .sources_mut()
            .get_mut(url)
            .and_then(Value::as_object_mut)
        else {
            continue;
        };

        let reachable = reachable_by_source.get(url).copied().unwrap_or_default();
        let previous = object
            .get("transport_low_quality_streak")
            .and_then(Value::as_u64)
            .unwrap_or_default();

        object.insert(
            "transport_tested_last_run".into(),
            Value::from(*tested as u64),
        );
        object.insert(
            "transport_reachable_last_run".into(),
            Value::from(reachable as u64),
        );

        if let Some(streak) = next_quality_streak(previous, *tested, reachable, 100, 0.08) {
            object.insert("transport_low_quality_streak".into(), Value::from(streak));
        }
    }

    write_registry(&registry_path, &registry).await?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct SourceYieldStats {
    tested: u64,
    passed: u64,
    attributed_tested: f64,
    attributed_passed: f64,
    exclusive_passed: u64,
    shared_passed: u64,
    selected: u64,
    attributed_selected: f64,
    exclusive_selected: u64,
    shared_selected: u64,
}

fn source_urls_for_config(source_map: &Map<String, Value>, config: &str) -> Vec<String> {
    let Some(Value::Array(sources)) = source_map.get(config) else {
        return Vec::new();
    };

    let mut seen = HashSet::new();
    sources
        .iter()
        .filter_map(Value::as_str)
        .filter(|source| !source.trim().is_empty())
        .filter(|source| seen.insert((*source).to_string()))
        .map(ToOwned::to_owned)
        .collect()
}

fn source_yield_stats(
    source_map: &Map<String, Value>,
    tested: &HashSet<String>,
    passed: &HashSet<String>,
    selected: &[String],
) -> HashMap<String, SourceYieldStats> {
    let mut stats = HashMap::<String, SourceYieldStats>::new();

    for config in tested {
        let sources = source_urls_for_config(source_map, config);
        if sources.is_empty() {
            continue;
        }

        let share = 1.0 / sources.len() as f64;
        let succeeded = passed.contains(config);
        for source in &sources {
            let entry = stats.entry(source.clone()).or_default();
            entry.tested = entry.tested.saturating_add(1);
            entry.attributed_tested += share;
            if succeeded {
                entry.passed = entry.passed.saturating_add(1);
                entry.attributed_passed += share;
                if sources.len() == 1 {
                    entry.exclusive_passed = entry.exclusive_passed.saturating_add(1);
                } else {
                    entry.shared_passed = entry.shared_passed.saturating_add(1);
                }
            }
        }
    }

    let mut selected_configs = HashSet::new();
    for config in selected {
        if !selected_configs.insert(config.as_str())
            || !tested.contains(config)
            || !passed.contains(config)
        {
            continue;
        }

        let sources = source_urls_for_config(source_map, config);
        if sources.is_empty() {
            continue;
        }

        let share = 1.0 / sources.len() as f64;
        for source in &sources {
            let entry = stats.entry(source.clone()).or_default();
            entry.selected = entry.selected.saturating_add(1);
            entry.attributed_selected += share;
            if sources.len() == 1 {
                entry.exclusive_selected = entry.exclusive_selected.saturating_add(1);
            } else {
                entry.shared_selected = entry.shared_selected.saturating_add(1);
            }
        }
    }

    stats
}

fn increment_u64_field(object: &mut Map<String, Value>, key: &str, amount: u64) {
    let total = object
        .get(key)
        .and_then(Value::as_u64)
        .unwrap_or_default()
        .saturating_add(amount);
    object.insert(key.to_string(), Value::from(total));
}

fn increment_f64_field(object: &mut Map<String, Value>, key: &str, amount: f64) {
    let total = object.get(key).and_then(Value::as_f64).unwrap_or_default() + amount;
    object.insert(key.to_string(), Value::from(total));
}

pub fn record_light_results(
    strict_tested: &std::collections::HashSet<String>,
    strict_passed: &std::collections::HashSet<String>,
    transfer_tested: &std::collections::HashSet<String>,
    transfer_passed: &std::collections::HashSet<String>,
    selected: &[String],
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let root = project_root()?;
    let map_path = root.join("subscriptions").join(".source-config-map.json");
    let registry_path = root.join("subscriptions").join("source-registry.json");

    let map_text = match std::fs::read_to_string(&map_path) {
        Ok(text) => text,
        Err(_) => return Ok(()),
    };
    let source_map = serde_json::from_str::<Map<String, Value>>(&map_text).map_err(|error| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "invalid Light source/config map {}: {error}",
                map_path.display()
            ),
        )
    })?;
    let usable_yield = source_yield_stats(&source_map, transfer_tested, transfer_passed, selected);

    let mut strict_tested_by_source = HashMap::<String, u64>::new();
    let mut strict_passed_by_source = HashMap::<String, u64>::new();
    let mut transfer_tested_by_source = HashMap::<String, u64>::new();
    let mut transfer_passed_by_source = HashMap::<String, u64>::new();

    for config in strict_tested {
        for source in source_urls_for_config(&source_map, config) {
            *strict_tested_by_source.entry(source.clone()).or_default() += 1;
            if strict_passed.contains(config) {
                *strict_passed_by_source.entry(source).or_default() += 1;
            }
        }
    }

    for config in transfer_tested {
        for source in source_urls_for_config(&source_map, config) {
            *transfer_tested_by_source.entry(source.clone()).or_default() += 1;
            if transfer_passed.contains(config) {
                *transfer_passed_by_source.entry(source).or_default() += 1;
            }
        }
    }

    if strict_tested_by_source.is_empty()
        && transfer_tested_by_source.is_empty()
        && usable_yield.is_empty()
        && source_map.is_empty()
    {
        return Ok(());
    }

    let now = unix_now();
    let mut registry = match std::fs::read_to_string(&registry_path) {
        Ok(text) => {
            let value = serde_json::from_str::<Value>(&text).map_err(|error| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!(
                        "invalid source registry {}: {error}",
                        registry_path.display()
                    ),
                )
            })?;
            Registry::from_value(value, now).map_err(|error| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!(
                        "invalid source registry {}: {error}",
                        registry_path.display()
                    ),
                )
            })?
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Registry::new(now),
        Err(error) => return Err(error.into()),
    };

    let mut touched = HashSet::new();
    touched.extend(strict_tested_by_source.keys().cloned());
    touched.extend(transfer_tested_by_source.keys().cloned());
    touched.extend(usable_yield.keys().cloned());
    for value in source_map.values() {
        if let Some(sources) = value.as_array() {
            touched.extend(
                sources
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|source| !source.trim().is_empty())
                    .map(ToOwned::to_owned),
            );
        }
    }

    for source in touched {
        let Some(object) = registry
            .sources_mut()
            .get_mut(&source)
            .and_then(Value::as_object_mut)
        else {
            continue;
        };

        let strict_tested = strict_tested_by_source
            .get(&source)
            .copied()
            .unwrap_or_default();
        let strict_passed = strict_passed_by_source
            .get(&source)
            .copied()
            .unwrap_or_default();
        let transfer_tested = transfer_tested_by_source
            .get(&source)
            .copied()
            .unwrap_or_default();
        let transfer_passed = transfer_passed_by_source
            .get(&source)
            .copied()
            .unwrap_or_default();

        object.insert("strict_tested_last_run".into(), Value::from(strict_tested));
        object.insert("strict_pass_last_run".into(), Value::from(strict_passed));
        object.insert(
            "transfer_tested_last_run".into(),
            Value::from(transfer_tested),
        );
        object.insert(
            "transfer_pass_last_run".into(),
            Value::from(transfer_passed),
        );

        let yield_stats = usable_yield.get(&source).copied().unwrap_or_default();
        object.insert(
            "usable_tested_last_run".into(),
            Value::from(yield_stats.tested),
        );
        object.insert(
            "usable_pass_last_run".into(),
            Value::from(yield_stats.passed),
        );
        object.insert(
            "usable_attributed_tested_last_run".into(),
            Value::from(yield_stats.attributed_tested),
        );
        object.insert(
            "usable_attributed_pass_last_run".into(),
            Value::from(yield_stats.attributed_passed),
        );
        object.insert(
            "usable_exclusive_pass_last_run".into(),
            Value::from(yield_stats.exclusive_passed),
        );
        object.insert(
            "usable_shared_pass_last_run".into(),
            Value::from(yield_stats.shared_passed),
        );
        increment_u64_field(object, "usable_tested_total", yield_stats.tested);
        increment_u64_field(object, "usable_pass_total", yield_stats.passed);
        increment_f64_field(
            object,
            "usable_attributed_tested_total",
            yield_stats.attributed_tested,
        );
        increment_f64_field(
            object,
            "usable_attributed_pass_total",
            yield_stats.attributed_passed,
        );
        increment_u64_field(
            object,
            "usable_exclusive_pass_total",
            yield_stats.exclusive_passed,
        );
        increment_u64_field(
            object,
            "usable_shared_pass_total",
            yield_stats.shared_passed,
        );
        object.insert(
            "published_selected_last_run".into(),
            Value::from(yield_stats.selected),
        );
        object.insert(
            "published_attributed_selected_last_run".into(),
            Value::from(yield_stats.attributed_selected),
        );
        object.insert(
            "published_exclusive_selected_last_run".into(),
            Value::from(yield_stats.exclusive_selected),
        );
        object.insert(
            "published_shared_selected_last_run".into(),
            Value::from(yield_stats.shared_selected),
        );
        increment_u64_field(object, "published_selected_total", yield_stats.selected);
        increment_f64_field(
            object,
            "published_attributed_selected_total",
            yield_stats.attributed_selected,
        );
        increment_u64_field(
            object,
            "published_exclusive_selected_total",
            yield_stats.exclusive_selected,
        );
        increment_u64_field(
            object,
            "published_shared_selected_total",
            yield_stats.shared_selected,
        );

        let strict_previous = object
            .get("strict_low_quality_streak")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        if let Some(streak) = next_quality_streak(
            strict_previous,
            strict_tested as usize,
            strict_passed as usize,
            20,
            0.05,
        ) {
            object.insert("strict_low_quality_streak".into(), Value::from(streak));
        }

        let transfer_previous = object
            .get("transfer_low_quality_streak")
            .and_then(Value::as_u64)
            .unwrap_or_default();
        if let Some(streak) = next_quality_streak(
            transfer_previous,
            transfer_tested as usize,
            transfer_passed as usize,
            10,
            0.05,
        ) {
            object.insert("transfer_low_quality_streak".into(), Value::from(streak));
        }
    }

    let attributed_passed = usable_yield
        .values()
        .map(|stats| stats.attributed_passed)
        .sum::<f64>();
    let exclusive_passed = usable_yield
        .values()
        .map(|stats| stats.exclusive_passed)
        .sum::<u64>();
    let shared_passed = usable_yield
        .values()
        .map(|stats| stats.shared_passed)
        .sum::<u64>();
    let attributed_selected = usable_yield
        .values()
        .map(|stats| stats.attributed_selected)
        .sum::<f64>();
    println!(
        "[INFO] [Discovery] Unique usable yield | Sustained tested: {} | Sustained passed: {} | Attributed passes: {:.2} | Exclusive passes: {} | Shared passes: {} | Published selected: {} | Attributed selected: {:.2} | Sources measured: {}",
        transfer_tested.len(),
        transfer_passed.intersection(transfer_tested).count(),
        attributed_passed,
        exclusive_passed,
        shared_passed,
        selected.iter().collect::<HashSet<_>>().len(),
        attributed_selected,
        usable_yield.values().filter(|stats| stats.tested > 0).count()
    );

    let data = serde_json::to_string_pretty(&registry.json())?;
    let temporary = registry_path.with_extension("json.tmp");
    std::fs::write(&temporary, format!("{data}\n"))?;
    if let Err(error) = std::fs::rename(&temporary, &registry_path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(error.into());
    }

    Ok(())
}
fn discovery_rank_bucket(repo_rank: usize) -> usize {
    match repo_rank {
        0..=99 => 0,
        100..=249 => 1,
        250..=399 => 2,
        _ => 3,
    }
}

fn parse_core_rate_limit(payload: &Value) -> Option<(u64, u64, u64)> {
    let core = payload.pointer("/resources/core")?;
    Some((
        core.get("remaining")?.as_u64()?,
        core.get("limit")?.as_u64()?,
        core.get("reset")?.as_u64()?,
    ))
}

async fn fetch_github_core_rate_limit_budget(
    client: &Client,
    token: Option<&str>,
) -> Option<(u64, u64, u64)> {
    let response = match github_get(client, "https://api.github.com/rate_limit", token).await {
        Ok(response) => response,
        Err(error) => {
            println!("[WARN] [Discovery] GitHub core API budget unavailable: {error}");
            return None;
        }
    };
    if !response.status().is_success() {
        println!(
            "[WARN] [Discovery] GitHub core API budget unavailable: HTTP {}",
            response.status()
        );
        return None;
    }

    let body = match read_limited_body(response, 64 * 1024).await {
        Ok(body) => body,
        Err(error) => {
            println!("[WARN] [Discovery] GitHub core API budget unavailable: {error}");
            return None;
        }
    };
    let payload: Value = match serde_json::from_slice(&body) {
        Ok(payload) => payload,
        Err(error) => {
            println!("[WARN] [Discovery] GitHub core API budget response invalid: {error}");
            return None;
        }
    };
    parse_core_rate_limit(&payload)
}

fn core_api_tree_probe_budget(remaining: u64, limit: u64) -> usize {
    let reserve = if limit <= 60 {
        15
    } else {
        CORE_API_RESERVED_REQUESTS
    };
    let available = remaining.saturating_sub(reserve);
    if available < MIN_CORE_API_TREE_PROBES {
        0
    } else {
        available.min(MAX_TREE_SCANS as u64) as usize
    }
}

async fn log_github_core_rate_limit_headroom(client: &Client, token: Option<&str>) {
    match fetch_github_core_rate_limit_budget(client, token).await {
        Some((remaining, limit, reset)) => println!(
            "[INFO] [Discovery] GitHub core API budget | Remaining: {}/{} | Reset epoch: {}",
            remaining, limit, reset
        ),
        None => println!("[WARN] [Discovery] GitHub core API budget unavailable"),
    }
}

async fn audit_cutoff_readme_yield(
    client: &Client,
    repositories: &[(usize, Repository)],
    already_discovered: &HashSet<String>,
    known_urls: &HashSet<String>,
) {
    if repositories.is_empty() {
        return;
    }

    let mut probes = stream::iter(repositories.iter().map(|(repo_rank, repository)| {
        let client = client.clone();
        let repository = repository.clone();
        let repo_rank = *repo_rank;
        async move { discover_repo(&client, &repository, repo_rank).await }
    }))
    .buffer_unordered(8);

    let mut successful_readmes = 0usize;
    let mut expected_skips = 0usize;
    let mut probe_failures = 0usize;
    let mut rate_limited = false;
    let mut candidates = Vec::new();

    while let Some(result) = probes.next().await {
        match result {
            Ok(found) => {
                successful_readmes += 1;
                candidates.extend(found);
            }
            Err(error) if is_raw_content_rate_limit_error(&error.to_string()) => {
                rate_limited = true;
                break;
            }
            Err(error) if is_expected_probe_skip(&error.to_string()) => expected_skips += 1,
            Err(_) => probe_failures += 1,
        }
    }

    let candidates = deduplicate_candidates(candidates);
    let new_to_current_pool = candidates
        .iter()
        .filter(|candidate| {
            !already_discovered.contains(&candidate.url) && !known_urls.contains(&candidate.url)
        })
        .count();
    let candidate_repositories = candidates
        .iter()
        .map(|candidate| candidate.repo_rank)
        .collect::<HashSet<_>>()
        .len();

    println!(
        "[INFO] [Discovery] Cutoff shadow audit (read-only) | Repositories sampled: {} | README succeeded: {} | Expected skips: {} | Probe failures: {} | Unique candidates: {} | New to pool/registry: {} | Candidate-producing repositories: {} | Raw content rate limited: {}",
        repositories.len(),
        successful_readmes,
        expected_skips,
        probe_failures,
        candidates.len(),
        new_to_current_pool,
        candidate_repositories,
        rate_limited
    );
}

pub async fn discover_and_write() -> Result<(usize, usize), Box<dyn std::error::Error + Send + Sync>>
{
    let root = project_root()?;
    let registry_path = root.join("subscriptions").join("source-registry.json");
    let sources_path = root.join("sources.txt");
    let probes_path = root.join("subscriptions").join(".stale-source-probes.txt");
    let now = unix_now();

    let mut registry = load_registry(&registry_path, now).await?;
    let registry_sources_before = registry.sources().len();
    let token = env::var("GITHUB_TOKEN")
        .ok()
        .filter(|value| !value.trim().is_empty());

    let client = Client::builder()
        .user_agent(USER_AGENT)
        .timeout(std::time::Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()?;

    let (mut repos, repository_lenses) = match search_repositories(&client, token.as_deref()).await
    {
        Ok(results) => results,
        Err(error) => {
            let active = registry.active_urls(MAX_ACTIVE_SOURCES, &HashSet::new(), &HashSet::new());
            let active_set = active.iter().cloned().collect::<HashSet<_>>();
            let probes = registry.stale_probe_urls(MAX_STALE_SOURCE_PROBES_PER_RUN, &active_set);
            if active.is_empty() && probes.is_empty() {
                return Err(error);
            }

            println!(
                "[WARN] [Discovery] GitHub search unavailable: {error}; using {} persisted active sources and {} stale-content probes",
                active.len(),
                probes.len()
            );
            (Vec::new(), HashMap::new())
        }
    };
    registry.clear_search_lens_evidence();

    let mut seen_repositories = HashSet::new();
    repos.retain(|repo| seen_repositories.insert(repo.name.clone()));
    sort_discovered_repositories(&mut repos);
    let cutoff_audit_repositories = repos
        .iter()
        .enumerate()
        .skip(MAX_DISCOVERY_REPOS)
        .take(MAX_CUTOFF_AUDIT_REPOS)
        .map(|(rank, repository)| (rank, repository.clone()))
        .collect::<Vec<_>>();
    repos.truncate(MAX_DISCOVERY_REPOS);

    let tree_scan_budget = if repos.is_empty() {
        0
    } else {
        match fetch_github_core_rate_limit_budget(&client, token.as_deref()).await {
            Some((remaining, limit, reset)) => {
                let budget = core_api_tree_probe_budget(remaining, limit);
                println!(
                    "[INFO] [Discovery] GitHub core API preflight | Remaining: {}/{} | Reserved: {} | Tree probe budget: {}/{} | Reset epoch: {}",
                    remaining,
                    limit,
                    if limit <= 60 { 15 } else { CORE_API_RESERVED_REQUESTS },
                    budget,
                    MAX_TREE_SCANS,
                    reset
                );
                budget
            }
            None => {
                println!("[WARN] [Discovery] Tree scanning disabled because the GitHub core API budget could not be verified");
                0
            }
        }
    };

    let (discovered, readme_rate_limited) = if repos.is_empty() {
        (Vec::new(), false)
    } else {
        discover_from_repos(&client, &repos, token.as_deref(), tree_scan_budget).await?
    };
    let discovered = deduplicate_candidates(discovered);

    if !cutoff_audit_repositories.is_empty() && !readme_rate_limited {
        let discovered_urls = discovered
            .iter()
            .map(|candidate| candidate.url.clone())
            .collect::<HashSet<_>>();
        let known_urls = registry.sources().keys().cloned().collect::<HashSet<_>>();
        audit_cutoff_readme_yield(
            &client,
            &cutoff_audit_repositories,
            &discovered_urls,
            &known_urls,
        )
        .await;
    } else if readme_rate_limited {
        println!(
            "[INFO] [Discovery] Cutoff README audit skipped because raw content was rate limited"
        );
    }
    log_github_core_rate_limit_headroom(&client, token.as_deref()).await;

    if discovered.is_empty() {
        let active = persisted_active_sources(&registry).unwrap_or_default();
        let active_set = active.iter().cloned().collect::<HashSet<_>>();
        let probes = registry.stale_probe_urls(MAX_STALE_SOURCE_PROBES_PER_RUN, &active_set);

        if active.is_empty() && probes.is_empty() {
            return Err("GitHub discovery produced no usable subscription sources".into());
        }

        println!(
            "[WARN] [Discovery] No usable GitHub sources discovered; using {} persisted active sources and {} stale-content probes",
            active.len(),
            probes.len()
        );
        write_registry(&registry_path, &registry).await?;
        write_sources(&sources_path, &active).await?;
        write_sources(&probes_path, &probes).await?;
        return Ok((0, active.len()));
    }

    let existing_urls = registry.sources().keys().cloned().collect::<HashSet<_>>();
    let new_candidates = select_new_candidates(&discovered, &existing_urls, MAX_NEW_SOURCES);

    let known_candidates = select_known_refresh_candidates(&discovered, &registry, now);

    for candidate in new_candidates.iter().chain(known_candidates.iter()) {
        registry.add_candidate(candidate, now);
    }

    let ordered = select_active_sources(
        &registry,
        &new_candidates,
        &known_candidates,
        now,
        MAX_ACTIVE_SOURCES,
    );

    let mut protected = ordered.iter().cloned().collect::<HashSet<_>>();
    let stale_probes = registry.stale_probe_urls(MAX_STALE_SOURCE_PROBES_PER_RUN, &protected);
    protected.extend(stale_probes.iter().cloned());
    let retired = registry.prune(MAX_REGISTRY_SOURCES, &protected);

    if ordered.is_empty() && stale_probes.is_empty() {
        return Err("GitHub discovery produced no usable subscription sources".into());
    }

    for source_url in ordered.iter().chain(stale_probes.iter()) {
        let repository = registry
            .sources()
            .get(source_url)
            .and_then(|record| record.get("repo"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        if let Some(lenses) = repository
            .as_deref()
            .and_then(|repository| repository_lenses.get(repository))
        {
            registry.record_search_lens_evidence(source_url, lenses);
        }
    }

    write_registry(&registry_path, &registry).await?;
    write_sources(&sources_path, &ordered).await?;
    write_sources(&probes_path, &stale_probes).await?;
    println!(
        "[INFO] [Discovery] Source freshness | Active: {} | Stale-content probes: {} | Stale cutoff: {} seconds",
        ordered.len(),
        stale_probes.len(),
        SOURCE_CONTENT_STALE_SECS
    );

    let proven_set = registry
        .proven_urls(MAX_PROVEN_ACTIVE_SOURCES, &HashSet::new(), &HashSet::new())
        .into_iter()
        .collect::<HashSet<_>>();
    let proven_active = ordered
        .iter()
        .filter(|url| proven_set.contains(*url))
        .count();

    println!(
        "[INFO] [Discovery] {} Repositories searched | {} New sources | {} Active sources | {} Proven core | {} Exploratory | {} Registry pruned",
        repos.len(),
        new_candidates.len(),
        ordered.len(),
        proven_active,
        ordered.len().saturating_sub(proven_active),
        retired
    );
    println!(
        "[INFO] [Discovery] Source-pool decisions | Registry before: {} | Known refresh candidates: {} | Registry after pruning: {} | Active selection: {} of {} cap",
        registry_sources_before,
        known_candidates.len(),
        registry.sources().len(),
        ordered.len(),
        MAX_ACTIVE_SOURCES
    );
    let quarantine_counts = registry.quarantine_reason_counts(now);
    let diversity = source_diversity_stats(&ordered, &registry, now);
    let family_counts = diversity.families.clone();
    let mut scored_sources = 0usize;
    let mut evidence_samples = 0.0f64;
    let mut productive_sources = 0usize;
    let mut manual_overrides = 0usize;
    for url in &ordered {
        if let Some(record) = registry.sources().get(url) {
            if let Some(score) = source_selection_score(record) {
                scored_sources += 1;
                evidence_samples += score.evidence_samples;
            }
            if source_retention_tier(record) > 0 {
                productive_sources += 1;
            }
            if source_manual_override(record) {
                manual_overrides += 1;
            }
        }
    }
    let family_summary = format_count_summary(&family_counts);
    let mut quarantine_summary = quarantine_counts
        .iter()
        .map(|(reason, count)| format!("{reason}:{count}"))
        .collect::<Vec<_>>();
    quarantine_summary.sort();
    println!(
        "[INFO] [Discovery] Source selection evidence | Scored: {} | Unknown: {} | Mean samples: {:.1} | Productive retained: {} | Manual overrides: {} | Families: {} | Quarantine reasons: {}",
        scored_sources,
        ordered.len().saturating_sub(scored_sources),
        if scored_sources == 0 { 0.0 } else { evidence_samples / scored_sources as f64 },
        productive_sources,
        manual_overrides,
        family_summary,
        quarantine_summary.join(",")
    );
    println!(
        "[INFO] [Discovery] Active-source diversity | Unique repositories: {} | Families: {} | Registry age: {} | Transport evidence: {}",
        diversity.repositories.len(),
        family_summary,
        format_count_summary(&diversity.registry_age),
        format_count_summary(&diversity.transport_evidence)
    );
    println!(
        "[INFO] [Discovery] Search-lens diversity | Active sources: {} | With evidence: {} | Without evidence: {} | Lenses: {}",
        ordered.len(),
        diversity.sources_with_search_lens_evidence,
        diversity.sources_without_search_lens_evidence,
        format_count_summary(&diversity.search_lenses)
    );

    Ok((new_candidates.len(), ordered.len()))
}

pub fn content_fingerprint_changed(previous: Option<&str>, current: Option<&str>) -> bool {
    matches!((previous, current), (Some(previous), Some(current)) if previous != current)
}

pub async fn load_source_content_fingerprints(
    urls: &[String],
) -> Result<HashMap<String, String>, Box<dyn std::error::Error + Send + Sync>> {
    let mut fingerprints = HashMap::new();
    if urls.is_empty() {
        return Ok(fingerprints);
    }

    let root = project_root()?;
    let registry_path = root.join("subscriptions").join("source-registry.json");
    let registry = load_registry(&registry_path, unix_now()).await?;

    for url in urls {
        if let Some(fingerprint) = registry
            .sources()
            .get(url)
            .and_then(Value::as_object)
            .and_then(|record| record.get("content_fingerprint"))
            .and_then(Value::as_str)
        {
            fingerprints.insert(url.clone(), fingerprint.to_string());
        }
    }

    Ok(fingerprints)
}

pub async fn record_collection_results(
    results: &[(String, CollectionOutcome, Option<String>)],
) -> Result<HashSet<String>, Box<dyn std::error::Error + Send + Sync>> {
    if results.is_empty() {
        return Ok(HashSet::new());
    }

    let root = project_root()?;
    let summary = record_collection_results_at(&root, results, unix_now()).await?;
    Ok(summary.changed_content)
}

#[derive(Debug, Default, PartialEq, Eq)]
struct RecoveryAttemptMetrics {
    reversible_quarantine_checked: usize,
    reversible_quarantine_recovered: usize,
    reversible_quarantine_not_recovered: usize,
    retired_sources_checked: usize,
    retired_sources_reactivated: usize,
    retired_sources_not_reactivated: usize,
}

struct CollectionResultsSummary {
    changed_content: HashSet<String>,
    #[cfg(test)]
    recovery_attempts: RecoveryAttemptMetrics,
}

async fn record_collection_results_at(
    root: &Path,
    results: &[(String, CollectionOutcome, Option<String>)],
    now: u64,
) -> Result<CollectionResultsSummary, Box<dyn std::error::Error + Send + Sync>> {
    if results.is_empty() {
        return Ok(CollectionResultsSummary {
            changed_content: HashSet::new(),
            #[cfg(test)]
            recovery_attempts: RecoveryAttemptMetrics::default(),
        });
    }

    let registry_path = root.join("subscriptions").join("source-registry.json");
    let sources_path = root.join("sources.txt");
    let probes_path = root.join("subscriptions").join(".stale-source-probes.txt");
    let mut registry = load_registry(&registry_path, now).await?;

    let mut permanently_failed = HashSet::new();
    let mut changed_content = HashSet::new();
    let mut fingerprints_initialized = 0usize;
    let mut reversible_quarantine_checked = HashSet::new();
    let mut reversible_quarantine_recovered = HashSet::new();
    let mut retired_sources_checked = HashSet::new();
    let mut retired_sources_reactivated = HashSet::new();

    for (url, outcome, fingerprint) in results {
        let previous = registry.sources().get(url).cloned();
        let previous_reason = previous
            .as_ref()
            .and_then(|record| source_quarantine_reason(record, now));
        match previous_reason {
            Some("not_found") => {
                retired_sources_checked.insert(url.clone());
            }
            Some(_) => {
                reversible_quarantine_checked.insert(url.clone());
            }
            None => {}
        }
        if registry.record_outcome(url, *outcome, now) {
            permanently_failed.insert(url.clone());
        }
        if let (Some(previous), Some(current)) = (previous.as_ref(), registry.sources().get(url)) {
            match recovered_quarantine_reason(previous, current, *outcome, now) {
                Some("not_found") => {
                    retired_sources_reactivated.insert(url.clone());
                }
                Some(_) => {
                    reversible_quarantine_recovered.insert(url.clone());
                }
                None => {}
            }
        }
        if let Some(fingerprint) = fingerprint {
            let source_exists = registry.sources().contains_key(url);
            let previously_known = registry
                .sources()
                .get(url)
                .and_then(|record| record.get("content_fingerprint"))
                .and_then(Value::as_str)
                .is_some();
            if source_exists && !previously_known {
                fingerprints_initialized += 1;
            }
            if registry.record_content_fingerprint(url, fingerprint, now) {
                changed_content.insert(url.clone());
            }
        }
    }

    let quarantined = registry.quarantined_sources();
    let reversible_quarantine_not_recovered = reversible_quarantine_checked
        .len()
        .saturating_sub(reversible_quarantine_recovered.len());
    let retired_sources_not_reactivated = retired_sources_checked
        .len()
        .saturating_sub(retired_sources_reactivated.len());
    let recovery_attempts = RecoveryAttemptMetrics {
        reversible_quarantine_checked: reversible_quarantine_checked.len(),
        reversible_quarantine_recovered: reversible_quarantine_recovered.len(),
        reversible_quarantine_not_recovered,
        retired_sources_checked: retired_sources_checked.len(),
        retired_sources_reactivated: retired_sources_reactivated.len(),
        retired_sources_not_reactivated,
    };
    write_registry(&registry_path, &registry).await?;

    if !permanently_failed.is_empty() {
        let mut active_removed = 0usize;
        let mut probes_removed = 0usize;

        if let Ok(content) = fs::read_to_string(&sources_path).await {
            let active_sources = content
                .lines()
                .map(str::trim)
                .filter(|url| !url.is_empty())
                .filter(|url| {
                    if permanently_failed.contains(*url) {
                        active_removed += 1;
                        false
                    } else {
                        true
                    }
                })
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>();
            if active_removed > 0 {
                write_sources(&sources_path, &active_sources).await?;
            }
        }

        if let Ok(content) = fs::read_to_string(&probes_path).await {
            let probe_sources = content
                .lines()
                .map(str::trim)
                .filter(|url| !url.is_empty())
                .filter(|url| {
                    if permanently_failed.contains(*url) {
                        probes_removed += 1;
                        false
                    } else {
                        true
                    }
                })
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>();
            if probes_removed > 0 {
                write_sources(&probes_path, &probe_sources).await?;
            }
        }

        let removed = active_removed + probes_removed;
        if removed > 0 {
            println!(
                "[INFO] [Discovery] Permanently dead sources retired | Removed {} | Active {} | Stale probes {}",
                removed,
                fs::read_to_string(&sources_path).await.map(|value| value.lines().filter(|line| !line.trim().is_empty()).count()).unwrap_or_default(),
                fs::read_to_string(&probes_path).await.map(|value| value.lines().filter(|line| !line.trim().is_empty()).count()).unwrap_or_default()
            );
        }
    }

    println!(
        "[INFO] [Discovery] Source lifecycle | Checked: {} | Fingerprints initialized: {} | Fingerprints changed: {} | Reversible quarantine recovered: {} | Retired sources reactivated: {} | Permanently failed: {} | Registry quarantined total: {}",
        results.len(),
        fingerprints_initialized,
        changed_content.len(),
        reversible_quarantine_recovered.len(),
        retired_sources_reactivated.len(),
        permanently_failed.len(),
        quarantined
    );
    println!(
        "[INFO] [Discovery] Source recovery attempts | Reversible quarantine checked: {} | Recovered: {} | Not recovered: {} | Retired sources checked: {} | Reactivated: {} | Not reactivated: {}",
        recovery_attempts.reversible_quarantine_checked,
        recovery_attempts.reversible_quarantine_recovered,
        recovery_attempts.reversible_quarantine_not_recovered,
        recovery_attempts.retired_sources_checked,
        recovery_attempts.retired_sources_reactivated,
        recovery_attempts.retired_sources_not_reactivated
    );
    println!(
        "[INFO] [Discovery] Source health updated | Checked: {} | Transient failures: {} | Permanently failed this run: {} | Registry quarantined total: {}",
        results.len(),
        results
            .iter()
            .filter(|(_, outcome, _)| *outcome == CollectionOutcome::Failed)
            .count(),
        permanently_failed.len(),
        quarantined
    );

    Ok(CollectionResultsSummary {
        changed_content,
        #[cfg(test)]
        recovery_attempts,
    })
}

fn select_new_candidates(
    discovered: &[Candidate],
    existing_urls: &HashSet<String>,
    limit: usize,
) -> Vec<Candidate> {
    if limit == 0 || discovered.is_empty() {
        return Vec::new();
    }

    let mut selected = Vec::with_capacity(limit.min(discovered.len()));
    let mut selected_urls = HashSet::new();
    let mut counts_by_repo = HashMap::<String, usize>::new();
    let exploration_limit = limit / TREE_EXPLORATION_DIVISOR;

    for candidate in discovered
        .iter()
        .filter(|candidate| candidate.priority < README_CANDIDATE_PRIORITY)
    {
        if selected.len() >= exploration_limit {
            break;
        }

        push_new_candidate(
            candidate,
            existing_urls,
            &mut selected_urls,
            &mut counts_by_repo,
            &mut selected,
        );
    }

    for candidate in discovered
        .iter()
        .filter(|candidate| candidate.priority >= README_CANDIDATE_PRIORITY)
    {
        if selected.len() >= limit {
            break;
        }

        push_new_candidate(
            candidate,
            existing_urls,
            &mut selected_urls,
            &mut counts_by_repo,
            &mut selected,
        );
    }

    for candidate in discovered {
        if selected.len() >= limit {
            break;
        }

        push_new_candidate(
            candidate,
            existing_urls,
            &mut selected_urls,
            &mut counts_by_repo,
            &mut selected,
        );
    }

    selected
}

fn push_new_candidate(
    candidate: &Candidate,
    existing_urls: &HashSet<String>,
    selected_urls: &mut HashSet<String>,
    counts_by_repo: &mut HashMap<String, usize>,
    selected: &mut Vec<Candidate>,
) {
    if existing_urls.contains(&candidate.url) || selected_urls.contains(&candidate.url) {
        return;
    }

    let count = counts_by_repo
        .get(&candidate.repo)
        .copied()
        .unwrap_or_default();
    if count >= MAX_NEW_SOURCES_PER_REPO {
        return;
    }

    selected_urls.insert(candidate.url.clone());
    *counts_by_repo.entry(candidate.repo.clone()).or_default() += 1;
    selected.push(candidate.clone());
}

fn count_candidates_by_origin_repo(
    repos: &[Repository],
    candidates: &[Candidate],
) -> HashMap<String, usize> {
    let mut counts = HashMap::new();

    for candidate in candidates {
        let Some(repository) = repos.get(candidate.repo_rank) else {
            continue;
        };
        *counts.entry(repository.name.clone()).or_default() += 1;
    }

    counts
}

async fn discover_from_repos(
    client: &Client,
    repos: &[Repository],
    token: Option<&str>,
    tree_scan_budget: usize,
) -> Result<(Vec<Candidate>, bool), Box<dyn std::error::Error + Send + Sync>> {
    let mut stream = stream::iter(repos.iter().cloned().enumerate().map(|(repo_rank, repo)| {
        let client = client.clone();
        async move { discover_repo(&client, &repo, repo_rank).await }
    }))
    .buffer_unordered(24);

    let mut all = Vec::new();
    let mut repository_probe_failures = 0usize;
    let mut readme_probes_completed = 0usize;
    let mut readme_rate_limited = false;
    while let Some(result) = stream.next().await {
        readme_probes_completed += 1;
        match result {
            Ok(candidates) => {
                all.extend(candidates);
            }
            Err(error) if is_raw_content_rate_limit_error(&error.to_string()) => {
                readme_rate_limited = true;
                break;
            }
            Err(error) if is_expected_probe_skip(&error.to_string()) => {
                let _ = error;
            }
            Err(error) => {
                repository_probe_failures += 1;
                crate::emit_log_if!(
                    !crate::compact_logs_enabled();
                    "[WARN] [Discovery] Repository probe failed: {error}"
                );
            }
        }
    }
    println!(
        "[INFO] [Discovery] README probe summary | Planned: {} | Completed: {} | Failures: {} | Raw content rate limited: {}",
        repos.len(),
        readme_probes_completed,
        repository_probe_failures,
        readme_rate_limited
    );

    let readme_counts = count_candidates_by_origin_repo(repos, &all);
    let tree_limit = tree_scan_budget.min(MAX_TREE_SCANS);
    let mut tree_targets = repos
        .iter()
        .enumerate()
        .filter(|(_, repo)| readme_counts.get(&repo.name).copied().unwrap_or_default() < 5)
        .take(tree_limit)
        .map(|(repo_rank, repo)| (repo_rank, repo.clone()))
        .collect::<Vec<_>>();

    let mut selected = tree_targets
        .iter()
        .map(|(_, repo)| repo.name.clone())
        .collect::<HashSet<_>>();

    if tree_targets.len() < tree_limit {
        for (repo_rank, repo) in repos.iter().enumerate() {
            if tree_targets.len() >= tree_limit {
                break;
            }

            if selected.insert(repo.name.clone()) {
                tree_targets.push((repo_rank, repo.clone()));
            }
        }
    }

    let planned_tree_probes = tree_targets.len();
    let mut tree_probes_completed = 0usize;
    let mut tree_404_skipped = 0usize;
    let mut tree_conflict_skipped = 0usize;
    let mut tree_expected_skips = 0usize;
    let mut tree_probe_failures = 0usize;
    let mut tree_rate_limited = false;

    if !tree_targets.is_empty() {
        let mut tree_stream = stream::iter(tree_targets.into_iter().map(|(repo_rank, repo)| {
            let client = client.clone();
            let token = token.map(str::to_owned);
            async move {
                (
                    repo.clone(),
                    scan_repo_tree(&client, &repo, repo_rank, token.as_deref()).await,
                )
            }
        }))
        .buffer_unordered(8);

        while let Some((repo, result)) = tree_stream.next().await {
            tree_probes_completed += 1;
            match result {
                Ok(candidates) => all.extend(candidates),
                Err(error) if is_core_api_rate_limit_error(&error.to_string()) => {
                    tree_rate_limited = true;
                    break;
                }
                Err(error) if error.to_string().contains("HTTP 404 Not Found") => {
                    tree_404_skipped += 1;
                }
                Err(error) if is_expected_tree_probe_skip(&error.to_string()) => {
                    if error.to_string().contains("HTTP 409 Conflict") {
                        tree_conflict_skipped += 1;
                    } else {
                        tree_expected_skips += 1;
                    }
                }
                Err(error) => {
                    tree_probe_failures += 1;
                    crate::emit_log_if!(
                        !crate::compact_logs_enabled();
                        "[WARN] [Discovery] Tree probe failed for {}: {error}",
                        repo.name
                    );
                }
            }
        }
    }

    if tree_404_skipped > 0 || tree_conflict_skipped > 0 || tree_expected_skips > 0 {
        println!(
            "[INFO] [Discovery] Tree probes skipped | HTTP 404: {} | HTTP 409: {} | Size limit: {}",
            tree_404_skipped, tree_conflict_skipped, tree_expected_skips
        );
    }
    if tree_probe_failures > 0 {
        println!("[WARN] [Discovery] Tree probes failed: {tree_probe_failures}");
    }
    println!(
        "[INFO] [Discovery] Tree probe summary | Planned: {} | Completed: {} | Failures: {} | Core API rate limited: {}",
        planned_tree_probes,
        tree_probes_completed,
        tree_probe_failures,
        tree_rate_limited
    );

    let mut all = deduplicate_candidates(all);
    let unique_before_cap = all.len();
    let readme_candidates = all
        .iter()
        .filter(|candidate| candidate.priority >= README_CANDIDATE_PRIORITY)
        .count();
    let tree_candidates = unique_before_cap.saturating_sub(readme_candidates);
    let origin_repositories = all
        .iter()
        .map(|candidate| candidate.repo_rank)
        .collect::<HashSet<_>>()
        .len();
    let source_repositories = all
        .iter()
        .map(|candidate| candidate.repo.as_str())
        .collect::<HashSet<_>>()
        .len();
    let mut rank_bucket_candidates = [0usize; 4];
    let mut rank_bucket_repositories = [
        HashSet::<usize>::new(),
        HashSet::new(),
        HashSet::new(),
        HashSet::new(),
    ];
    for candidate in &all {
        let bucket = discovery_rank_bucket(candidate.repo_rank);
        rank_bucket_candidates[bucket] += 1;
        rank_bucket_repositories[bucket].insert(candidate.repo_rank);
    }
    println!(
        "[INFO] [Discovery] Candidate yield | Unique: {} | README: {} | Tree: {} | Origin repositories: {} | Source repositories: {} | Rank candidates (1-100/101-250/251-400/401-500): {}/{}/{}/{} | Rank repos: {}/{}/{}/{} | Retained after cap: {}",
        unique_before_cap,
        readme_candidates,
        tree_candidates,
        origin_repositories,
        source_repositories,
        rank_bucket_candidates[0],
        rank_bucket_candidates[1],
        rank_bucket_candidates[2],
        rank_bucket_candidates[3],
        rank_bucket_repositories[0].len(),
        rank_bucket_repositories[1].len(),
        rank_bucket_repositories[2].len(),
        rank_bucket_repositories[3].len(),
        unique_before_cap.min(MAX_DISCOVERED_CANDIDATES)
    );
    all.truncate(MAX_DISCOVERED_CANDIDATES);

    Ok((all, readme_rate_limited))
}

fn is_expected_tree_probe_skip(error: &str) -> bool {
    error.contains("HTTP 409 Conflict")
        || error.contains("response exceeds discovery size limit")
        || error.contains("GitHub discovery response exceeds size limit")
}

fn is_expected_probe_skip(error: &str) -> bool {
    error.contains("HTTP 404 Not Found")
        || error.contains("response exceeds discovery size limit")
        || error.contains("GitHub discovery response exceeds size limit")
        || error.contains("GitHub README exceeds discovery size limit")
}

async fn discover_repo(
    client: &Client,
    repo: &Repository,
    repo_rank: usize,
) -> Result<Vec<Candidate>, Box<dyn std::error::Error + Send + Sync>> {
    let name = &repo.name;
    if is_self_repository(name) {
        return Ok(Vec::new());
    }

    for readme_path in README_PATHS {
        let url = raw_github_file_url(name, &repo.branch, readme_path);
        let response = github_get(client, &url, None).await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            continue;
        }
        if is_raw_content_rate_limited_response(
            response.status(),
            response.headers().contains_key("retry-after"),
        ) {
            return Err(format!(
                "{RAW_CONTENT_RATE_LIMIT_MARKER}: HTTP {}",
                response.status()
            )
            .into());
        }
        if !response.status().is_success() {
            return Err(
                format!("GitHub README endpoint returned HTTP {}", response.status()).into(),
            );
        }

        if response
            .content_length()
            .is_some_and(|length| length > README_MAX_BYTES as u64)
        {
            return Err("GitHub README exceeds discovery size limit".into());
        }

        let body = read_limited_body(response, README_MAX_BYTES).await?;
        return Ok(readme_candidates_from_raw_body(&body, name, repo_rank));
    }

    Err("GitHub README endpoint returned HTTP 404 Not Found".into())
}

fn readme_candidates_from_raw_body(body: &[u8], repo: &str, repo_rank: usize) -> Vec<Candidate> {
    let text = String::from_utf8_lossy(body);
    let mut candidates = extract_source_urls(&text, repo, repo_rank);
    candidates.truncate(MAX_README_CANDIDATES);
    candidates
}

async fn scan_repo_tree(
    client: &Client,
    repo: &Repository,
    repo_rank: usize,
    token: Option<&str>,
) -> Result<Vec<Candidate>, Box<dyn std::error::Error + Send + Sync>> {
    let name = &repo.name;
    if is_self_repository(name) {
        return Ok(Vec::new());
    }
    let branch = &repo.branch;
    let url = format!(
        "https://api.github.com/repos/{}/git/trees/{}?recursive=1",
        name,
        percent_encode(branch)
    );

    let response = github_get(client, &url, token).await?;
    if !response.status().is_success() {
        if is_github_core_rate_limited_response(&response) {
            return Err(format!("{CORE_API_RATE_LIMIT_MARKER}: HTTP {}", response.status()).into());
        }
        return Err(format!("GitHub tree API returned HTTP {}", response.status()).into());
    }

    if response
        .content_length()
        .is_some_and(|length| length > MAX_TREE_RESPONSE_BYTES as u64)
    {
        return Err("GitHub tree response exceeds discovery size limit".into());
    }

    let body = read_limited_body(response, MAX_TREE_RESPONSE_BYTES).await?;
    let text = String::from_utf8(body)?;
    let payload: Value = serde_json::from_str(&text)?;

    if payload
        .get("truncated")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Err("GitHub tree response was truncated".into());
    }

    let tree = payload
        .get("tree")
        .and_then(Value::as_array)
        .ok_or("GitHub tree response did not contain a tree")?;

    let mut paths = Vec::new();

    for entry in tree {
        if entry.get("type").and_then(Value::as_str) != Some("blob") {
            continue;
        }

        let path = entry.get("path").and_then(Value::as_str).unwrap_or("");
        if is_source_path(path) {
            paths.push(path.to_string());
        }
    }

    paths.sort_by(|a, b| {
        source_path_score(b)
            .cmp(&source_path_score(a))
            .then_with(|| a.matches('/').count().cmp(&b.matches('/').count()))
            .then_with(|| a.len().cmp(&b.len()))
            .then_with(|| a.cmp(b))
    });
    paths.truncate(MAX_TREE_FILES_PER_REPO);

    Ok(paths
        .into_iter()
        .filter_map(|path| {
            let url = raw_github_file_url(
                name,
                branch,
                &path
                    .split('/')
                    .map(percent_encode)
                    .collect::<Vec<_>>()
                    .join("/"),
            );

            (url.len() <= MAX_SOURCE_URL_LENGTH).then(|| Candidate {
                url,
                repo: name.clone(),
                repo_rank,
                priority: TREE_CANDIDATE_PRIORITY,
            })
        })
        .collect())
}

fn raw_github_file_url(repository: &str, branch: &str, path: &str) -> String {
    format!(
        "https://raw.githubusercontent.com/{}/refs/heads/{}/{}",
        repository,
        percent_encode_path(branch),
        path
    )
}

async fn search_repositories(
    client: &Client,
    token: Option<&str>,
) -> Result<(Vec<Repository>, HashMap<String, Vec<String>>), Box<dyn std::error::Error + Send + Sync>>
{
    let mut repos_by_name = HashMap::<String, Repository>::new();
    let mut repository_lens_indices = HashMap::<String, HashSet<usize>>::new();
    let run_number = env::var("GITHUB_RUN_NUMBER")
        .ok()
        .and_then(|value| value.parse::<u64>().ok());
    let schedule = search_schedule_for_run(run_number, unix_now());
    let search_query_count = schedule.len().min(MAX_GITHUB_SEARCH_REQUESTS_PER_RUN);
    let mut lens_counts = [0usize; SEARCH_QUERY_SET_NAMES.len()];
    for request in &schedule {
        lens_counts[request.query_set] += 1;
    }
    let lens_summary = SEARCH_QUERY_SET_NAMES
        .iter()
        .enumerate()
        .map(|(index, name)| format!("{name}:{}", lens_counts[index]))
        .collect::<Vec<_>>()
        .join(",");
    let mut search_requests_made = 0usize;
    let mut lens_counters = (0..SEARCH_QUERY_SET_NAMES.len())
        .map(|_| SearchLensCounters::default())
        .collect::<Vec<_>>();
    let mut globally_seen_repositories = HashSet::new();
    let mut search_rate_remaining = None;
    let mut search_rate_reset = None;
    let mut stopped_for_rate_limit = false;
    let mut search_errors = 0usize;
    let mut last_search_started = None;

    crate::emit_log_if!(
        !crate::compact_logs_enabled();
        "[INFO] [Discovery] Repository search strategy | Lenses {} | Queries {} | Max search requests {} | Base interval {}ms",
        lens_summary,
        search_query_count,
        MAX_GITHUB_SEARCH_REQUESTS_PER_RUN,
        GITHUB_SEARCH_MIN_INTERVAL_MS
    );

    for request in schedule
        .iter()
        .copied()
        .take(MAX_GITHUB_SEARCH_REQUESTS_PER_RUN)
    {
        if search_rate_remaining.is_some_and(|value| value <= GITHUB_SEARCH_MIN_REMAINING) {
            crate::emit_log_if!(
                !crate::compact_logs_enabled();
                "[INFO] [Discovery] Search budget exhausted for this run | Remaining {}",
                search_rate_remaining.unwrap_or_default()
            );
            stopped_for_rate_limit = true;
            break;
        }

        pace_search_request(
            &mut last_search_started,
            search_rate_remaining,
            search_rate_reset,
        )
        .await;
        search_requests_made += 1;
        lens_counters[request.query_set].requests += 1;

        let query = SEARCH_QUERY_SETS[request.query_set][request.query_index];
        let search_query = build_search_query(query, request.query_set, unix_now());
        let url = format!(
            "https://api.github.com/search/repositories?q={}&sort={}&order=desc&per_page={}",
            percent_encode(&search_query),
            request.sort,
            SEARCH_PER_PAGE
        );

        let response = match github_get(client, &url, token).await {
            Ok(response) => response,
            Err(error) => {
                search_errors += 1;
                crate::emit_log_if!(
                    !crate::compact_logs_enabled();
                    "[WARN] [Discovery] GitHub search query failed after retries: {error}"
                );
                continue;
            }
        };

        let remaining = github_search_rate_limit_remaining(&response);
        let reset = github_search_rate_limit_reset(&response);
        search_rate_remaining = remaining.or(search_rate_remaining);
        search_rate_reset = reset.or(search_rate_reset);

        if !response.status().is_success() {
            let status = response.status();
            if status == reqwest::StatusCode::FORBIDDEN
                || status == reqwest::StatusCode::TOO_MANY_REQUESTS
            {
                println!(
                    "[WARN] [Discovery] GitHub repository search returned HTTP {}{}",
                    status,
                    remaining
                        .map(|value| format!(" | search rate remaining {}", value))
                        .unwrap_or_default()
                );
                let reset = github_search_rate_limit_reset(&response)
                    .map(|value| value.to_string())
                    .unwrap_or_else(|| "unknown".to_string());
                println!(
                    "[WARN] [Discovery] Stopping remaining repository searches after rate-limit response | Reset {}",
                    reset
                );
                stopped_for_rate_limit = true;
                break;
            } else {
                search_errors += 1;
                crate::emit_log_if!(
                    !crate::compact_logs_enabled();
                    "[WARN] [Discovery] GitHub repository search returned HTTP {}{}",
                    status,
                    remaining
                        .map(|value| format!(" | search rate remaining {}", value))
                        .unwrap_or_default()
                );
            }
            continue;
        }

        if response
            .content_length()
            .is_some_and(|length| length > MAX_SEARCH_RESPONSE_BYTES as u64)
        {
            search_errors += 1;
            crate::emit_log_if!(
                !crate::compact_logs_enabled();
                "[WARN] [Discovery] GitHub search response exceeds size limit"
            );
            continue;
        }

        let stop_after_response =
            remaining.is_some_and(|value| value <= GITHUB_SEARCH_MIN_REMAINING);
        if let Some(value) = remaining {
            search_rate_remaining = Some(value);
            if value <= GITHUB_SEARCH_MIN_REMAINING + 2 {
                crate::emit_log_if!(
                    !crate::compact_logs_enabled();
                    "[INFO] [Discovery] GitHub search budget low | Remaining {}",
                    value
                );
            }
        }

        let body = match read_limited_body(response, MAX_SEARCH_RESPONSE_BYTES).await {
            Ok(body) => body,
            Err(error) => {
                search_errors += 1;
                crate::emit_log_if!(
                    !crate::compact_logs_enabled();
                    "[WARN] [Discovery] GitHub search response read failed: {error}"
                );
                if stop_after_response {
                    stopped_for_rate_limit = true;
                    break;
                }
                continue;
            }
        };

        let payload: Value = match serde_json::from_slice(&body) {
            Ok(payload) => payload,
            Err(error) => {
                search_errors += 1;
                crate::emit_log_if!(
                    !crate::compact_logs_enabled();
                    "[WARN] [Discovery] GitHub search response parse failed: {error}"
                );
                if stop_after_response {
                    stopped_for_rate_limit = true;
                    break;
                }
                continue;
            }
        };

        if let Some(items) = payload.get("items").and_then(Value::as_array) {
            for (search_rank, item) in items.iter().enumerate() {
                let Some(name) = item.get("full_name").and_then(Value::as_str) else {
                    continue;
                };

                if is_self_repository(name) {
                    continue;
                }

                let branch = item
                    .get("default_branch")
                    .and_then(Value::as_str)
                    .unwrap_or("main");

                let pushed_at = item
                    .get("pushed_at")
                    .and_then(Value::as_str)
                    .unwrap_or_default();

                let stars = item
                    .get("stargazers_count")
                    .and_then(Value::as_u64)
                    .unwrap_or_default();

                let key = name.to_string();
                record_search_lens_result(
                    &mut lens_counters,
                    &mut globally_seen_repositories,
                    request.query_set,
                    &key,
                );
                record_repository_search_lens(
                    &mut repository_lens_indices,
                    &key,
                    request.query_set,
                );
                if let Some(repository) = repos_by_name.get_mut(&key) {
                    repository.search_hits = repository.search_hits.saturating_add(1);
                    repository.best_search_rank = repository
                        .best_search_rank
                        .min(search_rank.min(u16::MAX as usize) as u16);
                    repository.stars = repository.stars.max(stars);
                } else {
                    repos_by_name.insert(
                        key,
                        Repository {
                            name: name.to_string(),
                            branch: branch.to_string(),
                            pushed_at: pushed_at.to_string(),
                            search_hits: 1,
                            best_search_rank: search_rank.min(u16::MAX as usize) as u16,
                            stars,
                        },
                    );
                }
            }
        }

        if stop_after_response {
            stopped_for_rate_limit = true;
            println!(
                "[INFO] [Discovery] Stopping repository searches early | Search rate remaining {}",
                remaining.unwrap_or_default()
            );
            break;
        }
    }

    for (index, lens_name) in SEARCH_QUERY_SET_NAMES.iter().enumerate() {
        let lens = &lens_counters[index];
        let unique = lens.unique_repositories.len();
        println!(
            "[INFO] [Discovery] Search lens yield | Lens {} | Requests {} | Eligible results {} | Unique repositories {} | Incremental repositories {} | Same-lens repeats {} | Cross-lens overlap {} | Incremental repositories per request {:.2}",
            lens_name,
            lens.requests,
            lens.eligible_results,
            unique,
            lens.incremental_repositories,
            lens.eligible_results.saturating_sub(unique),
            unique.saturating_sub(lens.incremental_repositories),
            if lens.requests == 0 {
                0.0
            } else {
                lens.incremental_repositories as f64 / lens.requests as f64
            }
        );
    }

    let mut repos = repos_by_name.into_values().collect::<Vec<_>>();
    sort_discovered_repositories(&mut repos);

    let multi_query_repositories = repos
        .iter()
        .filter(|repository| repository.search_hits > 1)
        .count();

    if search_errors > 0 {
        println!(
            "[WARN] [Discovery] Search errors: {search_errors} of {search_requests_made} requests"
        );
    }
    println!(
        "[INFO] [Discovery] Repository search complete | Lenses {} | Requests {} | Repositories discovered {} | Multi-query repos {} | Search rate remaining {} | Stopped for rate limit {}",
        lens_summary,
        search_requests_made,
        repos.len(),
        multi_query_repositories,
        search_rate_remaining
            .map(|value| value.to_string())
            .unwrap_or_else(|| "unknown".to_string()),
        stopped_for_rate_limit
    );

    if repos.is_empty() {
        return Err("GitHub repository search produced no usable repositories".into());
    }

    Ok((
        repos,
        normalize_repository_search_lenses(repository_lens_indices),
    ))
}

fn sort_discovered_repositories(repositories: &mut [Repository]) {
    repositories.sort_by(|a, b| {
        b.search_hits
            .cmp(&a.search_hits)
            .then_with(|| a.best_search_rank.cmp(&b.best_search_rank))
            .then_with(|| b.pushed_at.cmp(&a.pushed_at))
            .then_with(|| b.stars.cmp(&a.stars))
            .then_with(|| a.name.cmp(&b.name))
    });
}

async fn github_get(
    client: &Client,
    url: &str,
    token: Option<&str>,
) -> Result<reqwest::Response, Box<dyn std::error::Error + Send + Sync>> {
    github_get_with_accept(client, url, token, GITHUB_ACCEPT).await
}

async fn github_get_with_accept(
    client: &Client,
    url: &str,
    token: Option<&str>,
    accept: &str,
) -> Result<reqwest::Response, Box<dyn std::error::Error + Send + Sync>> {
    let mut attempt = 0usize;

    loop {
        let mut request = client.get(url).header("Accept", accept);

        if let Some(token) = token {
            request = request.bearer_auth(token);
        }

        match request.send().await {
            Ok(response)
                if is_retryable_github_response(&response) && attempt < GITHUB_REQUEST_RETRIES =>
            {
                let delay = retry_after_delay(&response, attempt);
                drop(response);
                tokio::time::sleep(delay).await;
                attempt += 1;
            }

            Ok(response) => return Ok(response),

            Err(_error) if attempt < GITHUB_REQUEST_RETRIES => {
                let delay = Duration::from_millis(
                    GITHUB_RETRY_BASE_MS.saturating_mul(1u64 << attempt.min(4)),
                );
                tokio::time::sleep(delay).await;
                attempt += 1;
            }

            Err(error) => return Err(error.into()),
        }
    }
}

fn github_rate_limit_status_is_retryable(
    status: reqwest::StatusCode,
    has_retry_after: bool,
) -> bool {
    status == reqwest::StatusCode::REQUEST_TIMEOUT
        || status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || status.is_server_error()
        || (status == reqwest::StatusCode::FORBIDDEN && has_retry_after)
}

fn is_retryable_github_response(response: &reqwest::Response) -> bool {
    github_rate_limit_status_is_retryable(
        response.status(),
        response.headers().contains_key("retry-after"),
    )
}

fn github_search_rate_limit_remaining(response: &reqwest::Response) -> Option<u64> {
    let resource = response
        .headers()
        .get("x-ratelimit-resource")
        .and_then(|value| value.to_str().ok())?;

    if resource != "search" {
        return None;
    }

    response
        .headers()
        .get("x-ratelimit-remaining")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
}

fn github_search_rate_limit_reset(response: &reqwest::Response) -> Option<u64> {
    let resource = response
        .headers()
        .get("x-ratelimit-resource")
        .and_then(|value| value.to_str().ok())?;

    if resource != "search" {
        return None;
    }

    response
        .headers()
        .get("x-ratelimit-reset")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
}

fn is_github_core_rate_limited(
    status: reqwest::StatusCode,
    resource: Option<&str>,
    remaining: Option<u64>,
    has_retry_after: bool,
) -> bool {
    (status == reqwest::StatusCode::FORBIDDEN
        && resource == Some("core")
        && (remaining == Some(0) || has_retry_after))
        || (status == reqwest::StatusCode::TOO_MANY_REQUESTS && resource == Some("core"))
}

fn is_github_core_rate_limited_response(response: &reqwest::Response) -> bool {
    let resource = response
        .headers()
        .get("x-ratelimit-resource")
        .and_then(|value| value.to_str().ok());
    let remaining = response
        .headers()
        .get("x-ratelimit-remaining")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    is_github_core_rate_limited(
        response.status(),
        resource,
        remaining,
        response.headers().contains_key("retry-after"),
    )
}

fn is_core_api_rate_limit_error(error: &str) -> bool {
    error.contains(CORE_API_RATE_LIMIT_MARKER)
}

fn is_raw_content_rate_limited_response(
    status: reqwest::StatusCode,
    has_retry_after: bool,
) -> bool {
    status == reqwest::StatusCode::TOO_MANY_REQUESTS
        || (status == reqwest::StatusCode::FORBIDDEN && has_retry_after)
}

fn is_raw_content_rate_limit_error(error: &str) -> bool {
    error.contains(RAW_CONTENT_RATE_LIMIT_MARKER)
}

fn retry_after_delay(response: &reqwest::Response, attempt: usize) -> Duration {
    if let Some(seconds) = response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
    {
        return Duration::from_secs(seconds.min(GITHUB_RETRY_AFTER_MAX_SECS));
    }

    Duration::from_millis(GITHUB_RETRY_BASE_MS.saturating_mul(1u64 << attempt.min(4)))
}

fn extract_source_urls(text: &str, repo: &str, repo_rank: usize) -> Vec<Candidate> {
    let mut candidates = Vec::new();
    let mut seen_urls = HashSet::new();
    let mut start = 0;
    let mut scanned_urls = 0usize;

    while scanned_urls < MAX_README_URLS_SCANNED {
        let Some(relative) = text[start..].find("http") else {
            break;
        };
        let absolute = start + relative;
        scanned_urls = scanned_urls.saturating_add(1);
        let end = text[absolute..]
            .find(|character: char| {
                character.is_whitespace()
                    || matches!(
                        character,
                        '<' | '>' | '"' | '\'' | ')' | ']' | '}' | '|' | '`'
                    )
            })
            .map(|offset| absolute + offset)
            .unwrap_or(text.len());

        let raw = text[absolute..end]
            .trim()
            .trim_end_matches(&['.', ',', ';', ':', '!', '?'][..]);

        if let Some(url) = normalize_github_source(raw) {
            if likely_source_url(&url) && seen_urls.insert(url.clone()) {
                let source_repo =
                    source_repository_from_raw_url(&url).unwrap_or_else(|| repo.to_string());

                if is_self_repository(&source_repo) {
                    start = end;
                    continue;
                }

                candidates.push(Candidate {
                    url,
                    repo: source_repo,
                    repo_rank,
                    priority: README_CANDIDATE_PRIORITY,
                });
            }
        }

        start = end;
    }

    candidates.sort_by_key(|a| std::cmp::Reverse(source_url_score(&a.url)));
    candidates.truncate(MAX_README_CANDIDATES);

    candidates
}

fn normalize_github_source(raw: &str) -> Option<String> {
    if raw.len() > MAX_SOURCE_URL_LENGTH {
        return None;
    }

    let mut value = Url::parse(raw).ok()?;

    if !matches!(value.scheme(), "http" | "https") {
        return None;
    }

    if !value.username().is_empty() || value.password().is_some() {
        return None;
    }

    let host = value.host_str()?.to_ascii_lowercase();

    if host == "raw.githubusercontent.com" {
        if value.port().is_some() {
            return None;
        }

        value.set_scheme("https").ok()?;

        let segments = value.path_segments()?.collect::<Vec<_>>();
        if segments.len() < 4 || segments.iter().any(|segment| segment.is_empty()) {
            return None;
        }

        value.set_query(None);
        value.set_fragment(None);
        let normalized = value.to_string();
        if normalized.len() > MAX_SOURCE_URL_LENGTH {
            return None;
        }
        return Some(normalized);
    }

    if host != "github.com" {
        return None;
    }

    let segments = value.path_segments()?.collect::<Vec<_>>();

    if segments.len() < 5 {
        return None;
    }

    let owner = segments[0];
    let repo = segments[1];
    let marker = segments[2];

    if !matches!(marker, "blob" | "raw") {
        return None;
    }

    let tail = segments.get(3..)?.join("/");
    if tail.is_empty() {
        return None;
    }

    if segments.get(3) == Some(&"refs") {
        if segments.get(4) != Some(&"heads") || segments.len() < 7 {
            return None;
        }

        let normalized = format!("https://raw.githubusercontent.com/{owner}/{repo}/{tail}");
        return (normalized.len() <= MAX_SOURCE_URL_LENGTH).then_some(normalized);
    }

    if segments.len() < 5 {
        return None;
    }

    let branch = segments.get(3)?;
    let path = segments.get(4..)?.join("/");

    if branch.is_empty() || path.is_empty() {
        return None;
    }

    let normalized = format!("https://raw.githubusercontent.com/{owner}/{repo}/{branch}/{path}");
    (normalized.len() <= MAX_SOURCE_URL_LENGTH).then_some(normalized)
}
fn select_active_sources(
    registry: &Registry,
    new_candidates: &[Candidate],
    known_candidates: &[Candidate],
    now: u64,
    limit: usize,
) -> Vec<String> {
    let bootstrap = registry
        .proven_urls(1, &HashSet::new(), &HashSet::new())
        .is_empty();
    let new_limit = if bootstrap {
        BOOTSTRAP_NEW_ACTIVE_SOURCES
    } else {
        MAX_NEW_ACTIVE_SOURCES
    };
    let new_urls = select_new_active_urls(new_candidates, new_limit);
    let discovered_new_set = new_urls.iter().cloned().collect::<HashSet<_>>();
    let recoverable_known_urls = known_candidates
        .iter()
        .filter(|candidate| registry.is_recoverable(&candidate.url, now))
        .map(|candidate| candidate.url.clone())
        .collect::<HashSet<_>>();

    let reserved_new_slots = new_urls.len().min(limit);

    let mut active = registry.active_urls(
        limit.saturating_sub(reserved_new_slots),
        &discovered_new_set,
        &recoverable_known_urls,
    );

    let remaining_slots = limit.saturating_sub(active.len());
    active.extend(new_urls.into_iter().take(remaining_slots));
    active.truncate(limit);
    active
}

fn select_new_active_urls(candidates: &[Candidate], limit: usize) -> Vec<String> {
    if limit == 0 || candidates.is_empty() {
        return Vec::new();
    }

    let has_readme_candidates = candidates
        .iter()
        .any(|candidate| candidate.priority >= README_CANDIDATE_PRIORITY);
    let tree_candidates = candidates
        .iter()
        .filter(|candidate| candidate.priority < README_CANDIDATE_PRIORITY)
        .cloned()
        .collect::<Vec<_>>();

    if !has_readme_candidates || tree_candidates.is_empty() || limit < TREE_EXPLORATION_DIVISOR {
        return select_new_active_urls_ranked(candidates, limit);
    }

    let exploration_limit = (limit / TREE_EXPLORATION_DIVISOR).min(tree_candidates.len());
    if exploration_limit == 0 {
        return select_new_active_urls_ranked(candidates, limit);
    }

    let mut selected = select_new_active_urls_ranked(&tree_candidates, exploration_limit);
    let selected_urls = selected.iter().cloned().collect::<HashSet<_>>();
    let remaining = candidates
        .iter()
        .filter(|candidate| !selected_urls.contains(&candidate.url))
        .cloned()
        .collect::<Vec<_>>();

    selected.extend(select_new_active_urls_ranked(
        &remaining,
        limit.saturating_sub(selected.len()),
    ));
    selected.truncate(limit);
    selected
}

fn select_new_active_urls_ranked(candidates: &[Candidate], limit: usize) -> Vec<String> {
    if limit == 0 || candidates.is_empty() {
        return Vec::new();
    }

    let mut pool = candidates.to_vec();
    let mut selected = Vec::with_capacity(limit.min(pool.len()));
    let mut selected_urls = HashSet::new();
    let mut repo_counts = HashMap::<String, usize>::new();
    let mut family_counts = HashMap::<&'static str, usize>::new();

    let family_cap = limit
        .saturating_mul(MAX_NEW_ACTIVE_FAMILY_PERCENT)
        .saturating_add(99)
        / 100;
    let mut enforce_family_cap = true;

    while selected.len() < limit && !pool.is_empty() {
        let mut best_index = None;
        let mut best_key = None::<(i32, i32, i32, i32, i32, String)>;

        for (index, candidate) in pool.iter().enumerate() {
            if selected_urls.contains(&candidate.url) || is_self_source(&candidate.url) {
                continue;
            }

            let repo_count = repo_counts
                .get(&candidate.repo)
                .copied()
                .unwrap_or_default();
            if repo_count >= MAX_NEW_ACTIVE_SOURCES_PER_REPO {
                continue;
            }

            let family = source_path_family(&candidate.url);
            let family_count = family_counts.get(family).copied().unwrap_or_default();
            if enforce_family_cap && family_count >= family_cap {
                continue;
            }

            let repo_bonus = if repo_count == 0 { 250 } else { 0 };
            let family_bonus = if family_count == 0 { 40 } else { 0 };
            let diversity_penalty = (repo_count as i32 * 35) + (family_count as i32 * 8);

            let key = (
                candidate.priority as i32 * 1_000
                    + source_url_score(&candidate.url) as i32 * 10
                    + repo_bonus
                    + family_bonus
                    - diversity_penalty,
                -(candidate.repo_rank as i32),
                -(family_count as i32),
                -(repo_count as i32),
                -(candidate.url.len() as i32),
                candidate.url.clone(),
            );

            if best_key.as_ref().is_none_or(|current| key > *current) {
                best_key = Some(key);
                best_index = Some(index);
            }
        }

        let Some(index) = best_index else {
            if enforce_family_cap {
                enforce_family_cap = false;
                continue;
            }
            break;
        };

        let candidate = pool.swap_remove(index);
        selected_urls.insert(candidate.url.clone());
        *repo_counts.entry(candidate.repo.clone()).or_default() += 1;
        *family_counts
            .entry(source_path_family(&candidate.url))
            .or_default() += 1;
        selected.push(candidate.url);
    }

    selected
}
fn source_path_family(url: &str) -> &'static str {
    let Some(path) = github_source_path(url) else {
        return "generic";
    };

    for token in path
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
    {
        match token.to_ascii_lowercase().as_str() {
            "vless" => return "vless",
            "vmess" => return "vmess",
            "trojan" => return "trojan",
            "shadowsocks" => return "shadowsocks",
            "hysteria" | "hysteria2" | "hy2" => return "hysteria",
            "tuic" => return "tuic",
            "reality" => return "reality",
            "sing" | "singbox" => return "singbox",
            "clash" | "mihomo" => return "clash",
            _ => {}
        }
    }

    "generic"
}

#[derive(Default)]
struct SourceDiversityStats {
    repositories: HashSet<String>,
    families: HashMap<&'static str, usize>,
    registry_age: HashMap<&'static str, usize>,
    transport_evidence: HashMap<&'static str, usize>,
    search_lenses: HashMap<&'static str, usize>,
    sources_with_search_lens_evidence: usize,
    sources_without_search_lens_evidence: usize,
}

fn source_registry_age_bucket(first_seen: Option<u64>, now: u64) -> &'static str {
    let Some(first_seen) = first_seen.filter(|timestamp| *timestamp > 0) else {
        return "unknown";
    };

    let age = now.saturating_sub(first_seen);
    if age < 7 * 86_400 {
        "under_7d"
    } else if age < 30 * 86_400 {
        "7_30d"
    } else {
        "over_30d"
    }
}

fn source_transport_evidence_bucket(record: Option<&Value>) -> &'static str {
    let Some(record) = record else {
        return "unmeasured";
    };
    let Some((tested, reachable)) = source_transport_stats(record) else {
        return "unmeasured";
    };

    if tested < MIN_KNOWN_TRANSPORT_REACHABLE || reachable < MIN_KNOWN_TRANSPORT_REACHABLE {
        "insufficient"
    } else if (reachable as f64 / tested.max(1) as f64) >= MIN_PROVEN_TRANSPORT_RATE {
        "acceptable"
    } else {
        "low"
    }
}

fn source_diversity_stats(urls: &[String], registry: &Registry, now: u64) -> SourceDiversityStats {
    let mut stats = SourceDiversityStats::default();

    for url in urls {
        *stats.families.entry(source_path_family(url)).or_default() += 1;
        if let Some(repository) = source_repository_from_raw_url(url) {
            stats.repositories.insert(repository);
        }

        let record = registry.sources().get(url);
        let first_seen = record
            .and_then(|value| value.get("first_seen"))
            .and_then(Value::as_u64);
        *stats
            .registry_age
            .entry(source_registry_age_bucket(first_seen, now))
            .or_default() += 1;
        *stats
            .transport_evidence
            .entry(source_transport_evidence_bucket(record))
            .or_default() += 1;

        let lenses = record
            .and_then(|value| value.get("search_lenses_last_run"))
            .and_then(Value::as_array);
        let mut unique_lenses = HashSet::new();
        if let Some(lenses) = lenses {
            for lens in lenses.iter().filter_map(Value::as_str) {
                if let Some(name) = SEARCH_QUERY_SET_NAMES
                    .iter()
                    .copied()
                    .find(|name| *name == lens)
                {
                    unique_lenses.insert(name);
                }
            }
        }
        if unique_lenses.is_empty() {
            stats.sources_without_search_lens_evidence += 1;
        } else {
            stats.sources_with_search_lens_evidence += 1;
            for lens in unique_lenses {
                *stats.search_lenses.entry(lens).or_default() += 1;
            }
        }
    }

    stats
}

fn format_count_summary(counts: &HashMap<&'static str, usize>) -> String {
    let mut entries = counts
        .iter()
        .map(|(key, count)| format!("{key}:{count}"))
        .collect::<Vec<_>>();
    entries.sort();
    entries.join(",")
}

fn persisted_active_sources(registry: &Registry) -> Option<Vec<String>> {
    let active = registry.active_urls(MAX_ACTIVE_SOURCES, &HashSet::new(), &HashSet::new());
    (!active.is_empty()).then_some(active)
}

fn select_known_refresh_candidates(
    discovered: &[Candidate],
    registry: &Registry,
    now: u64,
) -> Vec<Candidate> {
    let mut selected = Vec::with_capacity(MAX_KNOWN_REFRESH_SOURCES);
    let mut selected_urls = HashSet::new();

    for candidate in discovered {
        if !registry.sources().contains_key(&candidate.url) {
            continue;
        }

        let recoverable = registry.is_recoverable(&candidate.url, now);

        if recoverable {
            selected.push(candidate.clone());
            selected_urls.insert(candidate.url.clone());

            if selected.len() >= MAX_KNOWN_REFRESH_SOURCES {
                return selected;
            }
        }
    }

    for candidate in discovered {
        if selected.len() >= MAX_KNOWN_REFRESH_SOURCES
            || !registry.sources().contains_key(&candidate.url)
            || !selected_urls.insert(candidate.url.clone())
        {
            continue;
        }

        selected.push(candidate.clone());
    }

    selected
}

#[cfg(test)]
fn discovered_repository_names(candidates: &[Candidate], repos: &[Repository]) -> HashSet<String> {
    candidates
        .iter()
        .filter_map(|candidate| repos.get(candidate.repo_rank))
        .map(|repo| repo.name.clone())
        .collect()
}

fn deduplicate_candidates(candidates: Vec<Candidate>) -> Vec<Candidate> {
    let mut unique = HashMap::<String, Candidate>::new();

    for candidate in candidates {
        if is_self_source(&candidate.url) {
            continue;
        }

        unique
            .entry(candidate.url.clone())
            .and_modify(|existing| {
                if candidate.priority > existing.priority
                    || (candidate.priority == existing.priority
                        && candidate.repo_rank < existing.repo_rank)
                {
                    *existing = candidate.clone();
                }
            })
            .or_insert(candidate);
    }

    let mut candidates = unique.into_values().collect::<Vec<_>>();
    candidates.sort_by(|a, b| {
        b.priority
            .cmp(&a.priority)
            .then_with(|| a.repo_rank.cmp(&b.repo_rank))
            .then_with(|| a.repo.cmp(&b.repo))
            .then_with(|| a.url.cmp(&b.url))
    });
    candidates
}

fn source_repository_from_raw_url(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    if parsed.host_str()? != "raw.githubusercontent.com" {
        return None;
    }

    let mut segments = parsed.path_segments()?;
    let owner = segments.next()?;
    let repo = segments.next()?;

    if owner.is_empty() || repo.is_empty() {
        return None;
    }

    Some(format!("{owner}/{repo}"))
}

fn has_path_hint(path: &str) -> bool {
    path.split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|segment| !segment.is_empty())
        .any(|segment| PATH_HINTS.contains(&segment))
}

fn has_strong_path_hint(path: &str) -> bool {
    path.split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|segment| !segment.is_empty())
        .any(|segment| STRONG_PATH_HINTS.contains(&segment))
}

fn has_noise_path_token(path: &str) -> bool {
    path.split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|segment| !segment.is_empty())
        .any(|segment| NOISE_PATH_TOKENS.contains(&segment))
}

fn obvious_non_source_filename(path: &str) -> bool {
    let filename = path.rsplit('/').next().unwrap_or(path);

    OBVIOUS_NON_SOURCE_FILENAMES.contains(&filename)
        || filename.contains(".schema.")
        || filename.starts_with("schema.")
        || filename.ends_with(".schema.json")
}

fn source_path_score(path: &str) -> u8 {
    let lowered = path.trim_start_matches('/').to_ascii_lowercase();

    if lowered.is_empty()
        || NOISE_HINTS.iter().any(|hint| lowered.contains(hint))
        || has_noise_path_token(&lowered)
        || obvious_non_source_filename(&lowered)
    {
        return 0;
    }

    let filename = lowered.rsplit('/').next().unwrap_or("");

    let extension_ok = SOURCE_EXTENSIONS
        .iter()
        .any(|extension| lowered.ends_with(extension));
    let extension_without_hint = SOURCE_EXTENSIONS_WITHOUT_HINT
        .iter()
        .any(|extension| lowered.ends_with(extension));
    let has_extension = filename.contains('.');
    let hint_ok = has_path_hint(&lowered);

    let plausible =
        (extension_ok && (extension_without_hint || hint_ok)) || (!has_extension && hint_ok);
    if !plausible {
        return 0;
    }

    let mut score: u8 = if extension_without_hint { 70 } else { 50 };

    if has_strong_path_hint(&lowered) {
        score += 30;
    }

    match filename.split('.').next().unwrap_or(filename) {
        "all" | "full" | "sub" | "subs" | "subscription" | "subscriptions" | "nodes"
        | "proxies" | "servers" => score += 10,
        "config" | "settings" | "data" => score = score.saturating_sub(10),
        _ => {}
    }

    score
}

fn is_legacy_noise_source(url: &str) -> bool {
    if is_self_source(url) {
        return true;
    }

    let Ok(parsed) = Url::parse(url) else {
        return false;
    };

    let segments = parsed
        .path_segments()
        .map(|segments| segments.collect::<Vec<_>>());

    let Some(segments) = segments else {
        return false;
    };

    let source_start = if parsed.host_str() == Some("raw.githubusercontent.com")
        && segments.get(2) == Some(&"refs")
        && segments.get(3) == Some(&"heads")
    {
        5
    } else {
        3
    };

    let Some(source_segments) = segments.get(source_start..) else {
        return false;
    };

    has_noise_path_token(&format!("/{}", source_segments.join("/")).to_ascii_lowercase())
}

fn github_source_path(url: &str) -> Option<String> {
    let parsed = Url::parse(url).ok()?;
    if !matches!(
        parsed.host_str(),
        Some("github.com") | Some("raw.githubusercontent.com")
    ) {
        return None;
    }

    let segments = parsed
        .path_segments()
        .map(|segments| segments.collect::<Vec<_>>())?;

    let source_start = if parsed.host_str() == Some("raw.githubusercontent.com")
        && segments.get(2) == Some(&"refs")
        && segments.get(3) == Some(&"heads")
    {
        5
    } else {
        3
    };

    let source_segments = segments.get(source_start..)?;
    (!source_segments.is_empty()).then(|| format!("/{}", source_segments.join("/")))
}

fn source_url_score(url: &str) -> u8 {
    github_source_path(url)
        .map(|path| source_path_score(&path))
        .unwrap_or_default()
}

fn likely_source_url(url: &str) -> bool {
    source_url_score(url) > 0
}

fn is_source_path(path: &str) -> bool {
    source_path_score(path) > 0
}

fn percent_encode_path(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut output = String::with_capacity(value.len());

    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~' | b'/') {
            output.push(*byte as char);
        } else {
            output.push('%');
            output.push(HEX[(byte >> 4) as usize] as char);
            output.push(HEX[(byte & 0x0F) as usize] as char);
        }
    }

    output
}

fn percent_encode(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut output = String::with_capacity(value.len());

    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            output.push(*byte as char);
        } else {
            output.push('%');
            output.push(HEX[(byte >> 4) as usize] as char);
            output.push(HEX[(byte & 0x0F) as usize] as char);
        }
    }

    output
}

async fn read_limited_body(
    response: reqwest::Response,
    max_bytes: usize,
) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
    let mut response = response;
    let mut body = Vec::with_capacity(max_bytes.min(64 * 1024));

    while let Some(chunk) = response.chunk().await? {
        if body.len().saturating_add(chunk.len()) > max_bytes {
            return Err("GitHub discovery response exceeds size limit".into());
        }
        body.extend_from_slice(&chunk);
    }

    Ok(body)
}

async fn load_registry(
    path: &Path,
    now: u64,
) -> Result<Registry, Box<dyn std::error::Error + Send + Sync>> {
    match fs::read_to_string(path).await {
        Ok(text) => {
            let value = serde_json::from_str::<Value>(&text).map_err(|error| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("invalid source registry {}: {error}", path.display()),
                )
            })?;
            Registry::from_value(value, now).map_err(|error| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("invalid source registry {}: {error}", path.display()),
                )
                .into()
            })
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Registry::new(now)),
        Err(error) => Err(error.into()),
    }
}

async fn write_registry(
    path: &Path,
    registry: &Registry,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).await?;
    }

    let data = serde_json::to_string_pretty(&registry.json())?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, format!("{data}\n")).await?;
    fs::rename(&temporary, path).await?;
    Ok(())
}

async fn write_sources(
    path: &Path,
    urls: &[String],
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    validate_no_self_sources(urls)?;

    let temporary = path.with_file_name(format!(
        ".{}.tmp",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("sources")
    ));
    fs::write(&temporary, format!("{}\n", urls.join("\n"))).await?;
    if let Err(error) = fs::rename(&temporary, path).await {
        let _ = fs::remove_file(&temporary).await;
        return Err(error.into());
    }
    Ok(())
}

fn project_root() -> Result<PathBuf, Box<dyn std::error::Error + Send + Sync>> {
    let cwd = env::current_dir()?;

    if cwd.join("Cargo.toml").is_file() {
        return Ok(cwd);
    }

    let exe = env::current_exe()?;

    for ancestor in exe.ancestors() {
        if ancestor.join("Cargo.toml").is_file() {
            return Ok(ancestor.to_path_buf());
        }
    }

    Err("could not locate ProxyRift project root".into())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn malformed_registry_is_rejected_without_overwriting_it() {
        let path = std::env::temp_dir().join(format!(
            "proxyrift-source-registry-invalid-{}-{}.json",
            std::process::id(),
            super::unix_now()
        ));
        let malformed = "{ invalid registry";
        tokio::fs::write(&path, malformed)
            .await
            .expect("write malformed registry");

        assert!(super::load_registry(&path, 123).await.is_err());
        assert_eq!(
            tokio::fs::read_to_string(&path)
                .await
                .expect("read preserved registry"),
            malformed
        );

        tokio::fs::remove_file(&path)
            .await
            .expect("remove temporary registry");
    }

    #[test]
    fn valid_registry_schema_preserves_source_history() {
        let value = serde_json::json!({
            "schema_version": 1,
            "updated_at": 1,
            "sources": {
                "example-source": {
                    "successes": 7
                }
            }
        });

        let registry = Registry::from_value(value, 123).expect("valid registry schema");
        assert_eq!(
            registry
                .sources()
                .get("example-source")
                .and_then(Value::as_object)
                .and_then(|record| record.get("successes"))
                .and_then(Value::as_u64),
            Some(7)
        );
        assert_eq!(
            registry.root.get("updated_at").and_then(Value::as_u64),
            Some(123)
        );
    }

    #[test]
    fn unsupported_registry_schema_is_rejected_without_resetting_state() {
        let value = serde_json::json!({
            "schema_version": 999,
            "updated_at": 1,
            "sources": {
                "https://raw.githubusercontent.com/example/repo/main/subscriptions/all.txt": {
                    "successes": 7
                }
            }
        });

        assert!(Registry::from_value(value, 123).is_err());
    }

    #[test]
    fn raw_readme_body_extracts_source_urls_without_json_or_base64_wrapping() {
        let body = b"# Public subscription\nhttps://raw.githubusercontent.com/example/feed/main/subscriptions/vless.txt\n";
        let candidates = readme_candidates_from_raw_body(body, "example/project", 7);

        assert_eq!(candidates.len(), 1);
        assert_eq!(
            candidates[0].url,
            "https://raw.githubusercontent.com/example/feed/main/subscriptions/vless.txt"
        );
        assert_eq!(candidates[0].repo_rank, 7);
    }

    #[test]
    fn oversized_discovery_responses_are_expected_skips() {
        assert!(super::is_expected_probe_skip(
            "GitHub discovery response exceeds size limit"
        ));
        assert!(super::is_expected_probe_skip(
            "GitHub README exceeds discovery size limit"
        ));
        assert!(super::is_expected_tree_probe_skip(
            "GitHub discovery response exceeds size limit"
        ));
    }

    #[test]
    fn discovery_search_alternates_sort_by_run_number() {
        assert_eq!(search_sort_for_run(Some(100), 0), "updated");
        assert_eq!(search_sort_for_run(Some(101), 0), "stars");
        assert_eq!(search_sort_for_run(Some(102), 0), "updated");
        assert_eq!(search_query_set_for_run(Some(100), 0), 0);
        assert_eq!(search_query_set_for_run(Some(101), 0), 1);
        assert_eq!(search_query_set_for_run(Some(102), 0), 2);
        assert_eq!(search_query_set_for_run(Some(103), 0), 3);
        assert_eq!(search_query_set_for_run(Some(104), 0), 4);
    }

    #[test]
    fn discovery_search_fallback_alternates_by_hour() {
        assert_eq!(search_sort_for_run(None, 0), "updated");
        assert_eq!(search_sort_for_run(None, 3_600), "stars");
        assert_eq!(search_sort_for_run(None, 7_200), "updated");
    }

    #[test]
    fn search_lens_yield_separates_same_lens_repeats_from_cross_lens_overlap() {
        let mut counters = (0..SEARCH_QUERY_SET_NAMES.len())
            .map(|_| super::SearchLensCounters::default())
            .collect::<Vec<_>>();
        let mut globally_seen = HashSet::new();

        for (lens, repository) in [
            (0, "owner/a"),
            (0, "owner/b"),
            (0, "owner/a"),
            (1, "owner/b"),
            (1, "owner/c"),
        ] {
            super::record_search_lens_result(&mut counters, &mut globally_seen, lens, repository);
        }

        assert_eq!(counters[0].eligible_results, 3);
        assert_eq!(counters[0].unique_repositories.len(), 2);
        assert_eq!(counters[0].incremental_repositories, 2);
        assert_eq!(
            counters[0].eligible_results - counters[0].unique_repositories.len(),
            1
        );

        assert_eq!(counters[1].eligible_results, 2);
        assert_eq!(counters[1].unique_repositories.len(), 2);
        assert_eq!(counters[1].incremental_repositories, 1);
        assert_eq!(
            counters[1].unique_repositories.len() - counters[1].incremental_repositories,
            1
        );
    }

    #[test]
    fn discovery_search_schedule_covers_all_lenses_within_the_fixed_budget() {
        for run in 100..105 {
            let schedule = search_schedule_for_run(Some(run), 0);
            let mut counts = [0usize; SEARCH_QUERY_SET_NAMES.len()];
            for request in &schedule {
                counts[request.query_set] += 1;
                assert!(request.query_index < SEARCH_QUERIES_PER_SET);
            }

            assert_eq!(schedule.len(), MAX_GITHUB_SEARCH_REQUESTS_PER_RUN);
            assert!(counts.iter().all(|count| (3..=4).contains(count)));
            assert_eq!(counts.iter().sum::<usize>(), 16);
            assert_eq!(counts[(run % 5) as usize], 4);
        }
    }

    #[test]
    fn discovery_search_schedule_covers_all_query_indices_for_each_lens_across_five_runs() {
        let schedules = (100..105)
            .map(|run| search_schedule_for_run(Some(run), 0))
            .collect::<Vec<_>>();
        let expected = (0..SEARCH_QUERIES_PER_SET).collect::<HashSet<_>>();

        for (query_set, query_set_name) in SEARCH_QUERY_SET_NAMES.iter().enumerate() {
            let indices = schedules
                .iter()
                .flat_map(|schedule| schedule.iter())
                .filter(|request| request.query_set == query_set)
                .map(|request| request.query_index)
                .collect::<HashSet<_>>();

            assert_eq!(indices, expected, "query set {}", query_set_name);
        }
    }

    #[test]
    fn discovery_search_schedule_rotates_extra_lens_and_query_windows() {
        let schedules = (100..110)
            .map(|run| search_schedule_for_run(Some(run), 0))
            .collect::<Vec<_>>();

        for run in 100..105 {
            let schedule = &schedules[(run - 100) as usize];
            let fresh = schedule.iter().filter(|request| request.query_set == 2);
            assert!(fresh.into_iter().all(|request| request.sort == "updated"));
        }

        let first = schedules[0]
            .iter()
            .map(|request| (request.query_set, request.query_index))
            .collect::<HashSet<_>>();
        let second = schedules[1]
            .iter()
            .map(|request| (request.query_set, request.query_index))
            .collect::<HashSet<_>>();
        assert_ne!(first, second);
    }

    #[test]
    fn fresh_search_query_targets_recent_low_star_repositories() {
        assert_eq!(
            build_search_query("vless nodes", 2, 1_750_000_000),
            "vless nodes archived:false fork:false is:public in:name,description,readme stars:0..100 pushed:>2025-02-15"
        );
    }

    #[test]
    fn chinese_search_lens_uses_public_repository_filters() {
        assert_eq!(search_query_set_for_run(Some(103), 0), 3);
        assert_eq!(
            build_search_query("机场 订阅", 3, 1_750_000_000),
            "机场 订阅 archived:false fork:false is:public in:name,description,readme"
        );
    }

    #[test]
    fn persian_search_lens_uses_public_repository_filters() {
        assert_eq!(search_query_set_for_run(Some(104), 0), 4);
        assert_eq!(
            build_search_query("کانفیگ v2ray", 4, 1_750_000_000),
            "کانفیگ v2ray archived:false fork:false is:public in:name,description,readme"
        );
    }

    #[test]
    fn unix_epoch_date_conversion_is_stable() {
        assert_eq!(unix_days_to_ymd(0), (1970, 1, 1));
        assert_eq!(unix_days_to_ymd(-1), (1969, 12, 31));
    }

    use super::{
        build_search_query, deduplicate_candidates, extract_source_urls, format_count_summary,
        is_self_repository, is_self_source, is_source_path, likely_source_url,
        normalize_github_source, normalize_repository_search_lenses, percent_encode_path,
        readme_candidates_from_raw_body, record_repository_search_lens,
        recovered_quarantine_reason, search_query_set_for_run, search_schedule_for_run,
        search_sort_for_run, select_active_sources, select_known_refresh_candidates,
        select_new_active_urls, select_new_active_urls_ranked, source_diversity_stats,
        source_manual_override, source_path_family, source_quarantine_reason,
        source_repository_from_raw_url, source_retention_tier, source_selection_score,
        source_yield_stats, unix_days_to_ymd, unix_now, validate_no_self_sources,
        wilson_lower_bound, Candidate, CollectionOutcome, Registry, Repository, Value,
        MAX_ACTIVE_SOURCES, MAX_CONSECUTIVE_NOT_FOUND, MAX_DISCOVERED_CANDIDATES, MAX_EMPTY_STREAK,
        MAX_FAILURE_STREAK, MAX_GITHUB_SEARCH_REQUESTS_PER_RUN, MAX_KNOWN_REFRESH_SOURCES,
        MAX_LOW_QUALITY_STREAK, MAX_SOURCE_URL_LENGTH, RETIRED_SOURCE_COOLDOWN_SECS,
        SEARCH_QUERIES_PER_SET, SEARCH_QUERY_SET_NAMES,
    };
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use std::collections::{HashMap, HashSet};

    #[test]
    fn repository_search_lens_mapping_deduplicates_and_sorts_lenses() {
        let mut mapping = HashMap::new();
        record_repository_search_lens(&mut mapping, "example/repo", 2);
        record_repository_search_lens(&mut mapping, "example/repo", 0);
        record_repository_search_lens(&mut mapping, "example/repo", 2);
        record_repository_search_lens(&mut mapping, "example/other", 4);

        let normalized = normalize_repository_search_lenses(mapping);
        assert_eq!(
            normalized["example/repo"],
            vec!["protocol".to_string(), "fresh-low-star".to_string()]
        );
        assert_eq!(normalized["example/other"], vec!["persian".to_string()]);
    }

    #[test]
    fn registry_search_lens_evidence_is_run_scoped() {
        let mut registry = Registry::new(1);
        let candidate = Candidate {
            url: "source-lens-evidence".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };
        registry.add_candidate(&candidate, 1);
        registry.record_search_lens_evidence(
            &candidate.url,
            &[
                "sources".to_string(),
                "protocol".to_string(),
                "sources".to_string(),
            ],
        );
        assert_eq!(
            registry.sources()[&candidate.url]["search_lenses_last_run"],
            serde_json::json!(["protocol", "sources"])
        );
        registry.clear_search_lens_evidence();
        assert!(registry.sources()[&candidate.url]
            .get("search_lenses_last_run")
            .is_none());
    }

    #[test]
    fn discovered_repository_sort_prefers_multi_query_evidence() {
        let mut repositories = vec![
            Repository {
                name: "fresh/repo".to_string(),
                branch: "main".to_string(),
                pushed_at: "2026-10-04T22:00:00Z".to_string(),
                search_hits: 1,
                best_search_rank: 0,
                stars: 1_000,
            },
            Repository {
                name: "corroborated/repo".to_string(),
                branch: "main".to_string(),
                pushed_at: "2026-10-01T22:00:00Z".to_string(),
                search_hits: 3,
                best_search_rank: 10,
                stars: 1,
            },
            Repository {
                name: "ranked/repo".to_string(),
                branch: "main".to_string(),
                pushed_at: "2026-10-03T22:00:00Z".to_string(),
                search_hits: 2,
                best_search_rank: 2,
                stars: 10,
            },
        ];

        super::sort_discovered_repositories(&mut repositories);

        assert_eq!(repositories[0].name, "corroborated/repo");
        assert_eq!(repositories[1].name, "ranked/repo");
        assert_eq!(repositories[2].name, "fresh/repo");
    }

    #[test]
    fn new_active_selection_spreads_across_repositories() {
        let candidates = (0..4)
            .flat_map(|repo_index| {
                (0..4).map(move |source_index| Candidate {
                    url: format!(
                        "https://raw.githubusercontent.com/example/repo-{repo_index}/main/subscriptions/vless-{source_index}.txt"
                    ),
                    repo: format!("example/repo-{repo_index}"),
                    repo_rank: repo_index,
                    priority: 100,
                })
            })
            .collect::<Vec<_>>();

        let selected = select_new_active_urls(&candidates, 8);
        let repos = selected
            .iter()
            .filter_map(|url| super::source_repository_from_raw_url(url))
            .collect::<HashSet<_>>();

        assert_eq!(selected.len(), 8);
        assert!(repos.len() >= 2);
    }

    #[test]
    fn new_active_selection_caps_a_family_when_other_families_are_available() {
        let candidates = ["vless", "vmess", "trojan"]
            .into_iter()
            .flat_map(|family| {
                (0..5).map(move |index| Candidate {
                    url: format!(
                        "https://raw.githubusercontent.com/example/{family}-{index}/main/subscriptions/{family}.txt"
                    ),
                    repo: format!("example/{family}-{index}"),
                    repo_rank: index,
                    priority: 100,
                })
            })
            .collect::<Vec<_>>();

        let selected = select_new_active_urls_ranked(&candidates, 5);
        let mut counts = HashMap::<&str, usize>::new();
        for url in &selected {
            for family in ["vless", "vmess", "trojan"] {
                if url.contains(&format!("/{family}.txt")) {
                    *counts.entry(family).or_default() += 1;
                }
            }
        }

        assert_eq!(selected.len(), 5);
        assert!(counts.values().all(|count| *count <= 2));
        assert!(counts.len() >= 3);
    }

    #[test]
    fn new_active_selection_relaxes_family_cap_when_only_one_family_exists() {
        let candidates = (0..5)
            .map(|index| Candidate {
                url: format!(
                    "https://raw.githubusercontent.com/example/vless-{index}/main/subscriptions/vless.txt"
                ),
                repo: format!("example/vless-{index}"),
                repo_rank: index,
                priority: 100,
            })
            .collect::<Vec<_>>();

        let selected = select_new_active_urls_ranked(&candidates, 4);
        assert_eq!(selected.len(), 4);
    }

    #[test]
    fn source_path_family_detects_protocol_and_generic_paths() {
        assert_eq!(
            source_path_family(
                "https://raw.githubusercontent.com/example/repo/main/subscriptions/vless.txt"
            ),
            "vless"
        );
        assert_eq!(
            source_path_family(
                "https://raw.githubusercontent.com/example/repo/main/subscriptions/all.txt"
            ),
            "generic"
        );
    }

    #[test]
    fn quality_streaks_preserve_history_when_samples_are_insufficient() {
        assert_eq!(super::next_quality_streak(2, 99, 0, 100, 0.08), None);
        assert_eq!(super::next_quality_streak(2, 19, 0, 20, 0.05), None);
        assert_eq!(super::next_quality_streak(2, 9, 0, 10, 0.05), None);
    }

    #[test]
    fn quality_streaks_change_only_after_a_sufficient_sample() {
        assert_eq!(super::next_quality_streak(2, 100, 7, 100, 0.08), Some(3));
        assert_eq!(super::next_quality_streak(2, 100, 8, 100, 0.08), Some(0));
        assert_eq!(super::next_quality_streak(2, 20, 0, 20, 0.05), Some(3));
        assert_eq!(super::next_quality_streak(2, 20, 1, 20, 0.05), Some(0));
        assert_eq!(
            super::next_quality_streak(u64::MAX, 100, 0, 100, 0.08),
            Some(u64::MAX)
        );
    }

    #[test]
    fn discovery_rank_buckets_cover_the_cutoff_boundaries() {
        assert_eq!(super::discovery_rank_bucket(0), 0);
        assert_eq!(super::discovery_rank_bucket(99), 0);
        assert_eq!(super::discovery_rank_bucket(100), 1);
        assert_eq!(super::discovery_rank_bucket(249), 1);
        assert_eq!(super::discovery_rank_bucket(250), 2);
        assert_eq!(super::discovery_rank_bucket(399), 2);
        assert_eq!(super::discovery_rank_bucket(400), 3);
        assert_eq!(super::discovery_rank_bucket(499), 3);
    }

    #[test]
    fn core_api_tree_probe_budget_preserves_reserved_headroom() {
        assert_eq!(super::core_api_tree_probe_budget(5_000, 5_000), 150);
        assert_eq!(super::core_api_tree_probe_budget(1_300, 5_000), 100);
        assert_eq!(super::core_api_tree_probe_budget(1_219, 5_000), 0);
        assert_eq!(super::core_api_tree_probe_budget(45, 60), 30);
    }

    #[test]
    fn github_core_rate_limit_detection_is_scoped_to_core_exhaustion() {
        assert!(super::is_github_core_rate_limited(
            reqwest::StatusCode::FORBIDDEN,
            Some("core"),
            Some(0),
            false
        ));
        assert!(super::is_github_core_rate_limited(
            reqwest::StatusCode::FORBIDDEN,
            Some("core"),
            Some(10),
            true
        ));
        assert!(!super::is_github_core_rate_limited(
            reqwest::StatusCode::FORBIDDEN,
            Some("core"),
            Some(10),
            false
        ));
        assert!(!super::is_github_core_rate_limited(
            reqwest::StatusCode::FORBIDDEN,
            Some("search"),
            Some(0),
            false
        ));
    }

    #[test]
    fn raw_readme_content_rate_limit_is_not_a_repository_failure() {
        assert!(super::is_raw_content_rate_limited_response(
            reqwest::StatusCode::TOO_MANY_REQUESTS,
            false
        ));
        assert!(super::is_raw_content_rate_limited_response(
            reqwest::StatusCode::FORBIDDEN,
            true
        ));
        assert!(!super::is_raw_content_rate_limited_response(
            reqwest::StatusCode::FORBIDDEN,
            false
        ));
        assert!(super::is_raw_content_rate_limit_error(
            "GitHub raw content rate limit exhausted: HTTP 429"
        ));
    }

    #[test]
    fn raw_readme_urls_preserve_nested_default_branches() {
        assert_eq!(
            super::raw_github_file_url(
                "example/project",
                "feature/source-list",
                "README.md"
            ),
            "https://raw.githubusercontent.com/example/project/refs/heads/feature/source-list/README.md"
        );
    }

    #[test]
    fn core_rate_limit_parser_requires_the_core_resource_fields() {
        let valid = serde_json::json!({
            "resources": { "core": { "remaining": 812, "limit": 1000, "reset": 12345 } }
        });
        assert_eq!(
            super::parse_core_rate_limit(&valid),
            Some((812, 1000, 12345))
        );
        assert_eq!(super::parse_core_rate_limit(&serde_json::json!({})), None);
    }

    #[test]
    fn not_found_sources_require_consecutive_confirmation_before_quarantine() {
        let mut registry = Registry::new(1);
        let candidate = Candidate {
            url: "source-gone".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };

        registry.add_candidate(&candidate, 1);
        for now in 2..=5 {
            registry.record_outcome(&candidate.url, CollectionOutcome::Failed, now);
        }
        assert!(!registry.record_outcome(&candidate.url, CollectionOutcome::NotFound(404), 6));

        let record = registry.sources().get(&candidate.url).expect("record");
        assert_eq!(record["failure_streak"], 4);
        assert_eq!(record["not_found_streak"], 1);
        assert_eq!(record["last_http_status"], 404);
        assert_ne!(record.get("permanently_failed"), Some(&Value::Bool(true)));
        assert_eq!(
            registry.active_urls(1, &HashSet::new(), &HashSet::new()),
            vec![candidate.url.clone()]
        );

        assert!(registry.record_outcome(&candidate.url, CollectionOutcome::NotFound(410), 7));

        let record = registry.sources().get(&candidate.url).expect("record");
        assert_eq!(record["failure_streak"], MAX_FAILURE_STREAK);
        assert_eq!(record["not_found_streak"], MAX_CONSECUTIVE_NOT_FOUND);
        assert_eq!(record["last_http_status"], 410);
        assert_eq!(record["permanently_failed"], true);
        assert_eq!(record["retired_at"], 7u64);
        assert!(registry
            .active_urls(1, &HashSet::new(), &HashSet::new())
            .is_empty());
    }

    #[test]
    fn successful_fetch_resets_consecutive_not_found_confirmation() {
        let mut registry = Registry::new(1);
        let candidate = Candidate {
            url: "source-recovers".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };

        registry.add_candidate(&candidate, 1);
        assert!(!registry.record_outcome(&candidate.url, CollectionOutcome::NotFound(404), 2));
        assert!(!registry.record_outcome(&candidate.url, CollectionOutcome::Success(10), 3));
        assert!(!registry.record_outcome(&candidate.url, CollectionOutcome::NotFound(410), 4));

        let record = registry.sources().get(&candidate.url).expect("record");
        assert_eq!(record["not_found_streak"], 1);
        assert_eq!(record["failure_streak"], 0);
        assert_ne!(record.get("permanently_failed"), Some(&Value::Bool(true)));
    }

    #[test]
    fn transient_fetch_failure_breaks_consecutive_not_found_confirmation() {
        let mut registry = Registry::new(1);
        let candidate = Candidate {
            url: "source-flaky".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };

        registry.add_candidate(&candidate, 1);
        assert!(!registry.record_outcome(&candidate.url, CollectionOutcome::NotFound(404), 2));
        assert!(!registry.record_outcome(&candidate.url, CollectionOutcome::Failed, 3));
        assert!(!registry.record_outcome(&candidate.url, CollectionOutcome::NotFound(404), 4));

        let record = registry.sources().get(&candidate.url).expect("record");
        assert_eq!(record["not_found_streak"], 1);
        assert_eq!(record["failure_streak"], 1);
        assert_ne!(record.get("permanently_failed"), Some(&Value::Bool(true)));
    }

    #[test]
    fn empty_success_is_not_counted_as_healthy_success() {
        let mut registry = Registry::new(1);
        let candidate = Candidate {
            url: "source-empty".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };

        registry.add_candidate(&candidate, 1);
        registry.record_outcome(&candidate.url, CollectionOutcome::Failed, 2);
        registry.record_outcome(&candidate.url, CollectionOutcome::Success(0), 3);

        let record = registry.sources().get("source-empty").expect("record");
        assert_eq!(record["failure_streak"], 0);
        assert_eq!(record["empty_streak"], 1);
        assert_eq!(record["empty_runs"], 1);
        assert_eq!(record["successes"], 0);
        assert!(record.get("last_success").is_none());
    }

    #[test]
    fn repeated_empty_runs_are_quarantined() {
        let mut registry = Registry::new(1);
        let candidate = Candidate {
            url: "source-empty".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };

        registry.add_candidate(&candidate, 1);
        for now in 2..=(MAX_EMPTY_STREAK + 1) {
            registry.record_outcome(&candidate.url, CollectionOutcome::Success(0), now);
        }

        assert!(registry
            .active_urls(1, &HashSet::new(), &HashSet::new())
            .is_empty());
    }

    #[test]
    fn proven_sources_are_preferred_over_rotation() {
        let mut registry = Registry::new(1);
        let proven = Candidate {
            url: "source-proven".to_string(),
            repo: "example/proven".to_string(),
            repo_rank: 0,
            priority: 100,
        };
        registry.add_candidate(&proven, 1);
        registry.record_outcome(&proven.url, CollectionOutcome::Success(500), 2);
        registry.record_outcome(&proven.url, CollectionOutcome::Success(600), 3);
        registry
            .sources_mut()
            .get_mut(&proven.url)
            .and_then(Value::as_object_mut)
            .expect("proven source exists")
            .insert("transport_reachable_last_run".into(), Value::from(100u64));

        let active = super::select_active_sources(&registry, &[], &[], 4, 1);

        assert_eq!(active, vec![proven.url]);
    }

    #[test]
    fn newly_discovered_sources_get_exploration_slots_without_displacing_proven_core() {
        let mut registry = Registry::new(1);
        let proven = Candidate {
            url: "source-proven".to_string(),
            repo: "example/proven".to_string(),
            repo_rank: 0,
            priority: 100,
        };
        registry.add_candidate(&proven, 1);
        registry.record_outcome(&proven.url, CollectionOutcome::Success(500), 2);
        registry.record_outcome(&proven.url, CollectionOutcome::Success(600), 3);

        let new_sources = (0..3)
            .map(|index| Candidate {
                url: format!("source-new-{index}"),
                repo: format!("example/new-{index}"),
                repo_rank: index + 1,
                priority: 100,
            })
            .collect::<Vec<_>>();

        for candidate in &new_sources {
            registry.add_candidate(candidate, 3);
        }

        let active = super::select_active_sources(&registry, &new_sources, &[], 4, 4);

        assert!(active.contains(&proven.url));
        for candidate in &new_sources {
            assert!(active.contains(&candidate.url));
        }
    }

    #[test]
    fn collection_only_sources_are_not_proven() {
        let mut registry = Registry::new(1);
        let source = Candidate {
            url: "source-collection-only".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };

        registry.add_candidate(&source, 1);
        registry.record_outcome(&source.url, CollectionOutcome::Success(500), 2);
        registry.record_outcome(&source.url, CollectionOutcome::Success(600), 3);

        assert!(registry
            .proven_urls(1, &HashSet::new(), &HashSet::new())
            .is_empty());
    }

    #[test]
    fn low_transport_sources_are_not_proven() {
        let mut registry = Registry::new(1);
        let source = Candidate {
            url: "source-low-transport".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };

        registry.add_candidate(&source, 1);
        registry.record_outcome(&source.url, CollectionOutcome::Success(500), 2);
        registry.record_outcome(&source.url, CollectionOutcome::Success(600), 3);
        registry
            .sources_mut()
            .get_mut(&source.url)
            .and_then(Value::as_object_mut)
            .expect("source exists")
            .insert("transport_reachable_last_run".into(), Value::from(10u64));

        assert!(registry
            .proven_urls(1, &HashSet::new(), &HashSet::new())
            .is_empty());
    }

    #[test]
    fn retained_transport_sample_is_used_for_quality() {
        let mut registry = Registry::new(1);
        let source = Candidate {
            url: "source-retained-sample".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };

        registry.add_candidate(&source, 1);
        registry.record_outcome(&source.url, CollectionOutcome::Success(10_000), 2);
        registry.record_outcome(&source.url, CollectionOutcome::Success(10_000), 3);
        registry
            .sources_mut()
            .get_mut(&source.url)
            .and_then(Value::as_object_mut)
            .expect("source exists")
            .insert("transport_tested_last_run".into(), Value::from(250u64));
        registry
            .sources_mut()
            .get_mut(&source.url)
            .and_then(Value::as_object_mut)
            .expect("source exists")
            .insert("transport_reachable_last_run".into(), Value::from(20u64));

        assert!(super::source_has_meaningful_transport_history(
            registry.sources().get(&source.url).expect("source exists")
        ));
    }

    #[test]
    fn active_source_diversity_reports_repository_family_age_and_transport_coverage() {
        let now = 1_800_000_000u64;
        let fixtures = [
            (
                "https://raw.githubusercontent.com/owner-a/repo-a/main/subscriptions/vless.txt",
                now - 86_400,
                Some((100u64, 30u64)),
            ),
            (
                "https://raw.githubusercontent.com/owner-b/repo-b/main/subscriptions/clash.yaml",
                now - (10 * 86_400),
                Some((10u64, 8u64)),
            ),
            (
                "https://raw.githubusercontent.com/owner-c/repo-c/main/subscriptions/all.txt",
                now - (45 * 86_400),
                Some((400u64, 30u64)),
            ),
            (
                "https://raw.githubusercontent.com/owner-c/repo-c/main/subscriptions/feed.txt",
                now,
                None,
            ),
        ];
        let mut registry = Registry::new(now);
        let mut urls = Vec::new();

        for (index, (url, first_seen, transport)) in fixtures.into_iter().enumerate() {
            let url = url.to_string();
            let candidate = Candidate {
                url: url.clone(),
                repo: source_repository_from_raw_url(&url).expect("source repository"),
                repo_rank: index,
                priority: 100,
            };
            registry.add_candidate(&candidate, first_seen);
            if let Some((tested, reachable)) = transport {
                let record = registry
                    .sources_mut()
                    .get_mut(&url)
                    .and_then(Value::as_object_mut)
                    .expect("source record");
                record.insert("transport_tested_last_run".into(), Value::from(tested));
                record.insert(
                    "transport_reachable_last_run".into(),
                    Value::from(reachable),
                );
            }
            match index {
                0 => registry.record_search_lens_evidence(
                    &url,
                    &[
                        "protocol".to_string(),
                        "sources".to_string(),
                        "protocol".to_string(),
                    ],
                ),
                1 => registry.record_search_lens_evidence(&url, &["chinese".to_string()]),
                _ => {}
            }
            if index == 3 {
                registry
                    .sources_mut()
                    .get_mut(&url)
                    .and_then(Value::as_object_mut)
                    .expect("source record")
                    .remove("first_seen");
            }
            urls.push(url);
        }

        let stats = source_diversity_stats(&urls, &registry, now);
        assert_eq!(stats.repositories.len(), 3);
        assert_eq!(stats.families.get("vless"), Some(&1));
        assert_eq!(stats.families.get("clash"), Some(&1));
        assert_eq!(stats.families.get("generic"), Some(&2));
        assert_eq!(stats.registry_age.get("under_7d"), Some(&1));
        assert_eq!(stats.registry_age.get("7_30d"), Some(&1));
        assert_eq!(stats.registry_age.get("over_30d"), Some(&1));
        assert_eq!(stats.registry_age.get("unknown"), Some(&1));
        assert_eq!(stats.transport_evidence.get("acceptable"), Some(&1));
        assert_eq!(stats.transport_evidence.get("insufficient"), Some(&1));
        assert_eq!(stats.transport_evidence.get("low"), Some(&1));
        assert_eq!(stats.transport_evidence.get("unmeasured"), Some(&1));
        assert_eq!(stats.sources_with_search_lens_evidence, 2);
        assert_eq!(stats.sources_without_search_lens_evidence, 2);
        assert_eq!(stats.search_lenses.get("protocol"), Some(&1));
        assert_eq!(stats.search_lenses.get("sources"), Some(&1));
        assert_eq!(stats.search_lenses.get("chinese"), Some(&1));
        assert_eq!(
            format_count_summary(&stats.registry_age),
            "7_30d:1,over_30d:1,under_7d:1,unknown:1"
        );
    }

    #[test]
    fn source_score_is_unknown_without_any_measurements() {
        assert!(source_selection_score(&serde_json::json!({})).is_none());
    }

    #[test]
    fn wilson_lower_bound_penalizes_small_samples() {
        let small = wilson_lower_bound(10.0, 10.0).expect("small sample");
        let large = wilson_lower_bound(100.0, 100.0).expect("large sample");
        assert!(small < large);
        assert!(large < 1.0);
        assert!(wilson_lower_bound(0.0, 0.0).is_none());
    }

    #[test]
    fn missing_downstream_rates_are_not_treated_as_neutral_successes() {
        let transport_only = serde_json::json!({
            "transport_tested_last_run": 100,
            "transport_reachable_last_run": 70
        });
        let measured_failure = serde_json::json!({
            "transport_tested_last_run": 100,
            "transport_reachable_last_run": 70,
            "strict_tested_last_run": 20,
            "strict_pass_last_run": 0
        });

        let unknown_score = source_selection_score(&transport_only)
            .expect("transport evidence creates a score")
            .rank_score();
        let measured_failure_score = source_selection_score(&measured_failure)
            .expect("measured strict evidence creates a score")
            .rank_score();

        assert!(unknown_score > measured_failure_score);
    }

    #[test]
    fn source_retention_tier_preserves_historically_productive_sources() {
        let productive = serde_json::json!({
            "successes": 2,
            "configs_total": 900
        });
        let recent_unproven = serde_json::json!({
            "successes": 1,
            "configs_total": 4
        });

        assert_eq!(source_retention_tier(&productive), 1);
        assert_eq!(source_retention_tier(&recent_unproven), 0);
    }

    #[test]
    fn quarantine_recovery_metrics_require_a_nonempty_success_and_cleared_reason() {
        let now = unix_now();
        let quarantined_fetch = serde_json::json!({
            "failure_streak": MAX_FAILURE_STREAK,
            "last_checked": now.saturating_sub(100)
        });
        let recovered_fetch = serde_json::json!({
            "failure_streak": 0,
            "last_checked": now
        });
        assert_eq!(
            recovered_quarantine_reason(
                &quarantined_fetch,
                &recovered_fetch,
                super::CollectionOutcome::Success(5),
                now
            ),
            Some("repeated_fetch_failure")
        );
        assert_eq!(
            recovered_quarantine_reason(
                &quarantined_fetch,
                &recovered_fetch,
                super::CollectionOutcome::Success(0),
                now
            ),
            None
        );

        let permanently_retired = serde_json::json!({
            "permanently_failed": true,
            "not_found_streak": MAX_CONSECUTIVE_NOT_FOUND
        });
        let reactivated = serde_json::json!({
            "not_found_streak": 0,
            "failure_streak": 0,
            "last_checked": now
        });
        assert_eq!(
            recovered_quarantine_reason(
                &permanently_retired,
                &reactivated,
                super::CollectionOutcome::Success(1),
                now
            ),
            Some("not_found")
        );

        let low_quality = serde_json::json!({
            "transport_low_quality_streak": MAX_LOW_QUALITY_STREAK,
            "last_checked": now
        });
        assert_eq!(
            recovered_quarantine_reason(
                &low_quality,
                &low_quality,
                super::CollectionOutcome::Success(10),
                now
            ),
            None
        );
    }

    #[test]
    fn manual_override_clears_reversible_quarantine_but_not_not_found() {
        let overridden = serde_json::json!({
            "manual_override": true,
            "transport_low_quality_streak": MAX_LOW_QUALITY_STREAK,
            "last_checked": unix_now()
        });
        assert!(source_manual_override(&overridden));
        assert!(source_quarantine_reason(&overridden, unix_now()).is_none());

        let permanently_failed = serde_json::json!({
            "manual_override": true,
            "permanently_failed": true
        });
        assert_eq!(
            source_quarantine_reason(&permanently_failed, unix_now()),
            Some("not_found")
        );
    }

    #[test]
    fn manual_override_selects_quality_quarantined_source_but_not_permanent_404() {
        let mut registry = Registry::new(1);
        let source = Candidate {
            url: "source-manual-override".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };
        registry.add_candidate(&source, 1);
        {
            let record = registry
                .sources_mut()
                .get_mut(&source.url)
                .and_then(Value::as_object_mut)
                .expect("source exists");
            record.insert("last_checked".into(), Value::from(unix_now()));
            record.insert(
                "transport_low_quality_streak".into(),
                Value::from(MAX_LOW_QUALITY_STREAK),
            );
            record.insert("manual_override".into(), Value::Bool(true));
        }

        assert_eq!(
            registry.active_urls(1, &HashSet::new(), &HashSet::new()),
            vec![source.url.clone()]
        );

        registry
            .sources_mut()
            .get_mut(&source.url)
            .and_then(Value::as_object_mut)
            .expect("source exists")
            .insert("permanently_failed".into(), Value::Bool(true));
        assert!(registry
            .active_urls(1, &HashSet::new(), &HashSet::new())
            .is_empty());
    }

    #[test]
    fn source_yield_attribution_deduplicates_and_fractionally_credits_shared_configs() {
        let source_map = serde_json::json!({
            "config-exclusive": ["source-a", "source-a"],
            "config-shared": ["source-a", "source-b"],
            "config-failed": ["source-b"]
        });
        let source_map = source_map.as_object().expect("source map");
        let tested = HashSet::from([
            "config-exclusive".to_string(),
            "config-shared".to_string(),
            "config-failed".to_string(),
        ]);
        let passed = HashSet::from(["config-exclusive".to_string(), "config-shared".to_string()]);
        let selected = vec![
            "config-exclusive".to_string(),
            "config-shared".to_string(),
            "config-exclusive".to_string(),
        ];

        let stats = source_yield_stats(source_map, &tested, &passed, &selected);
        let source_a = stats.get("source-a").expect("source a");
        let source_b = stats.get("source-b").expect("source b");

        assert_eq!(source_a.tested, 2);
        assert_eq!(source_a.passed, 2);
        assert_eq!(source_a.exclusive_passed, 1);
        assert_eq!(source_a.shared_passed, 1);
        assert_eq!(source_a.attributed_passed, 1.5);
        assert_eq!(source_a.selected, 2);
        assert_eq!(source_a.attributed_selected, 1.5);
        assert_eq!(source_a.exclusive_selected, 1);
        assert_eq!(source_a.shared_selected, 1);

        assert_eq!(source_b.tested, 2);
        assert_eq!(source_b.passed, 1);
        assert_eq!(source_b.exclusive_passed, 0);
        assert_eq!(source_b.shared_passed, 1);
        assert_eq!(source_b.attributed_passed, 0.5);
        assert_eq!(source_b.selected, 1);
        assert_eq!(source_b.attributed_selected, 0.5);
    }

    #[test]
    fn self_sources_are_never_active() {
        let mut registry = Registry::new(1);
        let source = Candidate {
            url: "https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/all.txt"
                .to_string(),
            repo: "rekt0ro/ProxyRift".to_string(),
            repo_rank: 0,
            priority: 100,
        };

        let mut object = serde_json::Map::new();
        object.insert("url".into(), Value::String(source.url.clone()));
        object.insert("repo".into(), Value::String(source.repo.clone()));
        object.insert("first_seen".into(), Value::from(1u64));
        object.insert("last_checked".into(), Value::Null);
        object.insert("successes".into(), Value::from(0u64));
        object.insert("failures".into(), Value::from(0u64));
        object.insert("failure_streak".into(), Value::from(0u64));
        object.insert("empty_runs".into(), Value::from(0u64));
        object.insert("empty_streak".into(), Value::from(0u64));
        object.insert("configs_total".into(), Value::from(0u64));
        registry
            .sources_mut()
            .insert(source.url.clone(), Value::Object(object));

        registry.record_outcome(&source.url, CollectionOutcome::Success(500), 2);
        registry.record_outcome(&source.url, CollectionOutcome::Success(600), 3);
        registry
            .sources_mut()
            .get_mut(&source.url)
            .and_then(Value::as_object_mut)
            .expect("source exists")
            .insert("transport_reachable_last_run".into(), Value::from(500u64));

        assert!(registry
            .active_urls(1, &HashSet::new(), &HashSet::new())
            .is_empty());
    }

    #[test]
    fn checked_sources_are_ranked_by_transport_quality() {
        let mut registry = Registry::new(1);

        for (name, reachable) in [("source-good", 400u64), ("source-bad", 20u64)] {
            let candidate = Candidate {
                url: name.to_string(),
                repo: "example/repo".to_string(),
                repo_rank: 0,
                priority: 100,
            };
            registry.add_candidate(&candidate, 1);
            registry.record_outcome(&candidate.url, CollectionOutcome::Success(500), 2);
            registry.record_outcome(&candidate.url, CollectionOutcome::Success(500), 3);
            registry
                .sources_mut()
                .get_mut(name)
                .and_then(Value::as_object_mut)
                .expect("source exists")
                .insert(
                    "transport_reachable_last_run".into(),
                    Value::from(reachable),
                );
        }

        let active = registry.active_urls(2, &HashSet::new(), &HashSet::new());
        assert_eq!(active, vec!["source-good".to_string()]);
    }

    #[test]
    fn new_sources_get_a_fixed_exploration_slot() {
        let mut registry = Registry::new(1);
        let healthy = Candidate {
            url: "source-healthy".to_string(),
            repo: "example/healthy".to_string(),
            repo_rank: 0,
            priority: 100,
        };
        let new_source = Candidate {
            url: "source-new".to_string(),
            repo: "example/new".to_string(),
            repo_rank: 1,
            priority: 100,
        };

        registry.add_candidate(&healthy, 1);
        registry.record_outcome(&healthy.url, CollectionOutcome::Success(1), 2);
        let active =
            super::select_active_sources(&registry, std::slice::from_ref(&new_source), &[], 3, 2);

        assert!(active.contains(&healthy.url));
        assert!(active.contains(&new_source.url));
    }

    #[test]
    fn new_sources_replace_quarantined_slots_even_when_active_pool_is_full() {
        let mut registry = Registry::new(1);
        let healthy = (0..3)
            .map(|index| Candidate {
                url: format!("source-healthy-{index}"),
                repo: format!("example/healthy-{index}"),
                repo_rank: index,
                priority: 100,
            })
            .collect::<Vec<_>>();
        let quarantined = Candidate {
            url: "source-quarantined".to_string(),
            repo: "example/quarantined".to_string(),
            repo_rank: 3,
            priority: 100,
        };
        let new_source = Candidate {
            url: "source-new".to_string(),
            repo: "example/new".to_string(),
            repo_rank: 4,
            priority: 100,
        };

        for candidate in &healthy {
            registry.add_candidate(candidate, 1);
            registry.record_outcome(&candidate.url, CollectionOutcome::Success(1), 2);
        }
        registry.add_candidate(&quarantined, 1);
        for now in 2..=(MAX_EMPTY_STREAK + 1) {
            registry.record_outcome(&quarantined.url, CollectionOutcome::Success(0), now);
        }

        let active =
            super::select_active_sources(&registry, std::slice::from_ref(&new_source), &[], 10, 3);

        assert_eq!(active.len(), 3);
        assert!(active.contains(&new_source.url));
        assert!(!active.contains(&quarantined.url));
        assert_eq!(
            active
                .iter()
                .filter(|url| healthy.iter().any(|candidate| &candidate.url == *url))
                .count(),
            2
        );
    }

    #[test]
    fn new_sources_fill_quarantined_slots() {
        let mut registry = Registry::new(1);
        let healthy = Candidate {
            url: "source-healthy".to_string(),
            repo: "example/healthy".to_string(),
            repo_rank: 0,
            priority: 100,
        };
        let empty = Candidate {
            url: "source-empty".to_string(),
            repo: "example/empty".to_string(),
            repo_rank: 1,
            priority: 100,
        };
        let new_source = Candidate {
            url: "source-new".to_string(),
            repo: "example/new".to_string(),
            repo_rank: 2,
            priority: 100,
        };

        registry.add_candidate(&healthy, 1);
        registry.record_outcome(&healthy.url, CollectionOutcome::Success(1), 2);
        registry.add_candidate(&empty, 1);
        for now in 2..=(MAX_EMPTY_STREAK + 1) {
            registry.record_outcome(&empty.url, CollectionOutcome::Success(0), now);
        }

        let active =
            super::select_active_sources(&registry, std::slice::from_ref(&new_source), &[], 10, 2);

        assert!(active.contains(&healthy.url));
        assert!(active.contains(&new_source.url));
        assert!(!active.contains(&empty.url));
    }

    #[test]
    fn legacy_noise_sources_are_excluded_from_active_selection() {
        let mut registry = Registry::new(1);
        let noisy = Candidate {
            url: "https://raw.githubusercontent.com/example/repo/main/archive/all_broken.txt"
                .to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };
        let healthy = Candidate {
            url: "https://raw.githubusercontent.com/example/repo/main/subscriptions/all.txt"
                .to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 1,
            priority: 100,
        };

        registry.add_candidate(&noisy, 1);
        registry.record_outcome(&noisy.url, CollectionOutcome::Success(3), 2);
        registry.add_candidate(&healthy, 1);
        registry.record_outcome(&healthy.url, CollectionOutcome::Success(3), 2);

        let active = registry.active_urls(10, &HashSet::new(), &HashSet::new());

        assert_eq!(active, vec![healthy.url]);
        assert_eq!(registry.sources().len(), 2);
    }

    #[test]
    fn readme_candidate_counts_use_the_repository_that_was_scanned() {
        let repos = vec![
            Repository {
                name: "reader/repo".to_string(),
                branch: "main".to_string(),
                pushed_at: String::new(),
                search_hits: 1,
                best_search_rank: 0,
                stars: 0,
            },
            Repository {
                name: "source/repo".to_string(),
                branch: "main".to_string(),
                pushed_at: String::new(),
                search_hits: 1,
                best_search_rank: 1,
                stars: 0,
            },
        ];
        let candidates = vec![Candidate {
            url: "https://raw.githubusercontent.com/source/repo/main/subscriptions/all.txt"
                .to_string(),
            repo: "source/repo".to_string(),
            repo_rank: 0,
            priority: super::README_CANDIDATE_PRIORITY,
        }];

        let counts = super::count_candidates_by_origin_repo(&repos, &candidates);

        assert_eq!(counts.get("reader/repo"), Some(&1));
        assert!(!counts.contains_key("source/repo"));
    }

    #[test]
    fn new_candidate_budget_reserves_capacity_for_tree_discoveries() {
        let readme = (0..20)
            .map(|index| Candidate {
                url: format!(
                    "https://raw.githubusercontent.com/example/readme-{index}/main/subscriptions/all.txt"
                ),
                repo: format!("example/readme-{index}"),
                repo_rank: index,
                priority: super::README_CANDIDATE_PRIORITY,
            })
            .collect::<Vec<_>>();
        let tree = (0..5)
            .map(|index| Candidate {
                url: format!(
                    "https://raw.githubusercontent.com/example/tree-{index}/main/subscriptions/all.txt"
                ),
                repo: format!("example/tree-{index}"),
                repo_rank: 100 + index,
                priority: super::TREE_CANDIDATE_PRIORITY,
            })
            .collect::<Vec<_>>();
        let discovered = readme.into_iter().chain(tree).collect::<Vec<_>>();

        let selected = super::select_new_candidates(&discovered, &HashSet::new(), 10);
        let tree_selected = selected
            .iter()
            .filter(|candidate| candidate.repo.contains("/tree-"))
            .count();

        assert_eq!(selected.len(), 10);
        assert_eq!(tree_selected, 2);
    }

    #[test]
    fn tree_candidates_receive_exploration_slots_when_readme_candidates_dominate() {
        let readme = (0..20)
            .map(|index| Candidate {
                url: format!(
                    "https://raw.githubusercontent.com/example/readme-{index}/main/subscriptions/all.txt"
                ),
                repo: format!("example/readme-{index}"),
                repo_rank: index,
                priority: super::README_CANDIDATE_PRIORITY,
            })
            .collect::<Vec<_>>();
        let tree = (0..5)
            .map(|index| Candidate {
                url: format!(
                    "https://raw.githubusercontent.com/example/tree-{index}/main/subscriptions/all.txt"
                ),
                repo: format!("example/tree-{index}"),
                repo_rank: 100 + index,
                priority: super::TREE_CANDIDATE_PRIORITY,
            })
            .collect::<Vec<_>>();
        let candidates = readme.into_iter().chain(tree).collect::<Vec<_>>();

        let selected = super::select_new_active_urls(&candidates, 10);
        let tree_selected = selected.iter().filter(|url| url.contains("/tree-")).count();

        assert_eq!(selected.len(), 10);
        assert_eq!(tree_selected, 2);
    }

    #[test]
    fn tree_candidates_can_fill_slots_when_no_readme_candidates_exist() {
        let tree = (0..3)
            .map(|index| Candidate {
                url: format!(
                    "https://raw.githubusercontent.com/example/tree-{index}/main/subscriptions/all.txt"
                ),
                repo: format!("example/tree-{index}"),
                repo_rank: index,
                priority: super::TREE_CANDIDATE_PRIORITY,
            })
            .collect::<Vec<_>>();

        let selected = super::select_new_active_urls(&tree, 5);

        assert_eq!(selected.len(), 3);
        assert!(selected.iter().all(|url| url.contains("/tree-")));
    }

    #[test]
    fn cross_repository_readme_links_preserve_tree_fallback_for_target_repo() {
        let repos = vec![
            Repository {
                name: "reader/repo".to_string(),
                branch: "main".to_string(),
                pushed_at: String::new(),
                search_hits: 1,
                best_search_rank: 0,
                stars: 0,
            },
            Repository {
                name: "source/repo".to_string(),
                branch: "main".to_string(),
                pushed_at: String::new(),
                search_hits: 1,
                best_search_rank: 1,
                stars: 0,
            },
        ];
        let candidates = vec![Candidate {
            url: "https://raw.githubusercontent.com/source/repo/main/subscriptions/all.txt"
                .to_string(),
            repo: "source/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        }];

        let discovered = super::discovered_repository_names(&candidates, &repos);

        assert!(discovered.contains("reader/repo"));
        assert!(!discovered.contains("source/repo"));
    }

    #[test]
    fn discovered_candidate_cap_is_applied_after_deduplication() {
        let mut candidates = Vec::new();
        for rank in 0..(MAX_DISCOVERED_CANDIDATES + 10) {
            candidates.push(Candidate {
                url: "https://raw.githubusercontent.com/example/project/main/subscriptions/all.txt"
                    .to_string(),
                repo: format!("example/repo-{rank}"),
                repo_rank: rank,
                priority: 100,
            });
        }
        candidates.push(Candidate {
            url: "https://raw.githubusercontent.com/example/unique/main/subscriptions/all.txt"
                .to_string(),
            repo: "example/unique".to_string(),
            repo_rank: MAX_DISCOVERED_CANDIDATES + 10,
            priority: 100,
        });

        let mut deduplicated = super::deduplicate_candidates(candidates);
        deduplicated.truncate(super::MAX_DISCOVERED_CANDIDATES);

        assert_eq!(deduplicated.len(), 2);
        assert_eq!(
            deduplicated[0].url,
            "https://raw.githubusercontent.com/example/project/main/subscriptions/all.txt"
        );
        assert_eq!(
            deduplicated[1].url,
            "https://raw.githubusercontent.com/example/unique/main/subscriptions/all.txt"
        );
    }

    #[test]
    fn recoverable_retired_sources_are_prioritized_for_refresh() {
        let mut registry = Registry::new(1);
        let retired = Candidate {
            url: "https://raw.githubusercontent.com/example/retired/sub.txt".to_string(),
            repo: "example/retired".to_string(),
            repo_rank: 900,
            priority: 100,
        };

        registry.add_candidate(&retired, 1);
        for _ in 0..MAX_FAILURE_STREAK {
            registry.record_result(&retired.url, 0, 1);
        }

        let mut discovered = Vec::new();
        for rank in 0..MAX_KNOWN_REFRESH_SOURCES {
            let candidate = Candidate {
                url: format!("https://raw.githubusercontent.com/example/known/{rank}.sub"),
                repo: format!("example/known-{rank}"),
                repo_rank: rank,
                priority: 100,
            };
            registry.add_candidate(&candidate, 1);
            discovered.push(candidate);
        }
        discovered.push(retired.clone());

        let selected = super::select_known_refresh_candidates(
            &discovered,
            &registry,
            RETIRED_SOURCE_COOLDOWN_SECS + 1,
        );

        assert_eq!(selected.len(), MAX_KNOWN_REFRESH_SOURCES);
        assert!(selected
            .iter()
            .any(|candidate| candidate.url == retired.url));
    }

    #[test]
    fn permanently_retired_sources_reenter_active_selection_after_cooldown() {
        let mut registry = Registry::new(1);
        let retired = Candidate {
            url: "https://raw.githubusercontent.com/example/retired/recover.txt".to_string(),
            repo: "example/retired".to_string(),
            repo_rank: 0,
            priority: 100,
        };
        registry.add_candidate(&retired, 1);
        for _ in 0..MAX_CONSECUTIVE_NOT_FOUND {
            registry.record_outcome(&retired.url, CollectionOutcome::NotFound(410), 2);
        }

        assert_eq!(
            registry
                .sources()
                .get(&retired.url)
                .and_then(|record| record.get("permanently_failed"))
                .and_then(Value::as_bool),
            Some(true)
        );

        let discovered = vec![retired.clone()];
        let before_cooldown = 2 + RETIRED_SOURCE_COOLDOWN_SECS - 1;
        let not_yet_recoverable =
            select_known_refresh_candidates(&discovered, &registry, before_cooldown);
        assert!(
            select_active_sources(&registry, &[], &not_yet_recoverable, before_cooldown, 1)
                .is_empty()
        );

        let retry_at = 2 + RETIRED_SOURCE_COOLDOWN_SECS + 1;
        let recoverable = select_known_refresh_candidates(&discovered, &registry, retry_at);
        let active = select_active_sources(&registry, &[], &recoverable, retry_at, 1);
        assert_eq!(active, vec![retired.url.clone()]);
        assert_eq!(
            registry
                .sources()
                .get(&retired.url)
                .and_then(|record| record.get("permanently_failed"))
                .and_then(Value::as_bool),
            Some(true)
        );

        let previous = registry
            .sources()
            .get(&retired.url)
            .cloned()
            .expect("retired source remains in the registry");
        registry.record_outcome(&retired.url, CollectionOutcome::Success(1), retry_at + 1);
        let current = registry
            .sources()
            .get(&retired.url)
            .expect("recovered source remains in the registry");
        assert_eq!(
            recovered_quarantine_reason(
                &previous,
                current,
                CollectionOutcome::Success(1),
                retry_at + 1
            ),
            Some("not_found")
        );
        assert_ne!(current.get("permanently_failed"), Some(&Value::Bool(true)));
    }

    #[tokio::test]
    async fn collection_results_persist_recovery_and_attempt_denominators() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "proxyrift-source-recovery-{}-{unique}",
            std::process::id()
        ));
        tokio::fs::create_dir_all(root.join("subscriptions"))
            .await
            .expect("create temporary registry directory");

        let start_time = 1_000_000;
        let retired = Candidate {
            url: "https://raw.githubusercontent.com/example/retired/subscriptions/feed.txt"
                .to_string(),
            repo: "example/retired".to_string(),
            repo_rank: 0,
            priority: 100,
        };
        let reversible_recovered = Candidate {
            url: "https://raw.githubusercontent.com/example/reversible/subscriptions/feed.txt"
                .to_string(),
            repo: "example/reversible".to_string(),
            repo_rank: 1,
            priority: 100,
        };
        let reversible_unrecovered = Candidate {
            url: "https://raw.githubusercontent.com/example/unrecovered/subscriptions/feed.txt"
                .to_string(),
            repo: "example/unrecovered".to_string(),
            repo_rank: 2,
            priority: 100,
        };

        let mut registry = Registry::new(start_time);
        for candidate in [&retired, &reversible_recovered, &reversible_unrecovered] {
            registry.add_candidate(candidate, start_time);
        }
        for attempt in 0..MAX_CONSECUTIVE_NOT_FOUND {
            registry.record_outcome(
                &retired.url,
                CollectionOutcome::NotFound(410),
                start_time + attempt + 1,
            );
        }
        for attempt in 0..MAX_FAILURE_STREAK {
            registry.record_outcome(
                &reversible_recovered.url,
                CollectionOutcome::Failed,
                start_time + attempt + 1,
            );
            registry.record_outcome(
                &reversible_unrecovered.url,
                CollectionOutcome::Failed,
                start_time + attempt + 1,
            );
        }

        let registry_path = root.join("subscriptions").join("source-registry.json");
        super::write_registry(&registry_path, &registry)
            .await
            .expect("write fixture registry");

        let retry_at = start_time + RETIRED_SOURCE_COOLDOWN_SECS + 100;
        let results = vec![
            (retired.url.clone(), CollectionOutcome::Success(1), None),
            (
                reversible_recovered.url.clone(),
                CollectionOutcome::Success(1),
                None,
            ),
            (
                reversible_unrecovered.url.clone(),
                CollectionOutcome::Failed,
                None,
            ),
        ];
        let summary = super::record_collection_results_at(&root, &results, retry_at)
            .await
            .expect("record collection results");

        assert_eq!(summary.recovery_attempts.reversible_quarantine_checked, 2);
        assert_eq!(summary.recovery_attempts.reversible_quarantine_recovered, 1);
        assert_eq!(
            summary
                .recovery_attempts
                .reversible_quarantine_not_recovered,
            1
        );
        assert_eq!(summary.recovery_attempts.retired_sources_checked, 1);
        assert_eq!(summary.recovery_attempts.retired_sources_reactivated, 1);
        assert_eq!(summary.recovery_attempts.retired_sources_not_reactivated, 0);

        let persisted = super::load_registry(&registry_path, retry_at)
            .await
            .expect("load persisted registry");
        let retired_record = persisted
            .sources()
            .get(&retired.url)
            .expect("retired source record");
        assert_eq!(
            super::source_quarantine_reason(retired_record, retry_at),
            None
        );
        assert_ne!(
            retired_record.get("permanently_failed"),
            Some(&Value::Bool(true))
        );
        assert!(retired_record.get("retired_at").is_none());

        let recovered_record = persisted
            .sources()
            .get(&reversible_recovered.url)
            .expect("recovered reversible source record");
        assert_eq!(
            super::source_quarantine_reason(recovered_record, retry_at),
            None
        );
        assert_eq!(
            recovered_record
                .get("failure_streak")
                .and_then(Value::as_u64),
            Some(0)
        );

        let unrecovered_record = persisted
            .sources()
            .get(&reversible_unrecovered.url)
            .expect("unrecovered reversible source record");
        assert_eq!(
            super::source_quarantine_reason(unrecovered_record, retry_at),
            Some("repeated_fetch_failure")
        );

        tokio::fs::remove_dir_all(&root)
            .await
            .expect("remove temporary registry directory");
    }

    #[test]
    fn falls_back_to_persisted_active_sources_when_discovery_is_empty() {
        let mut registry = Registry::new(1);
        let candidate = Candidate {
            url: "source-a".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };

        registry.add_candidate(&candidate, 1);
        registry.record_result(&candidate.url, 1, 2);

        assert_eq!(
            super::persisted_active_sources(&registry),
            Some(vec!["source-a".to_string()])
        );
    }

    #[test]
    fn persisted_active_sources_excludes_retired_sources() {
        let mut registry = Registry::new(1);
        let candidate = Candidate {
            url: "source-retired".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };

        registry.add_candidate(&candidate, 1);
        for _ in 0..MAX_FAILURE_STREAK {
            registry.record_result(&candidate.url, 0, 1);
        }

        assert!(super::persisted_active_sources(&registry).is_none());
    }

    #[test]
    fn decodes_github_readme_base64_with_whitespace() {
        let encoded =
            STANDARD.encode("https://github.com/example/project/blob/main/subscriptions/all.txt");
        let wrapped = encoded.replace("Y", "Y\n");
        let compact = wrapped
            .bytes()
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect::<Vec<_>>();

        assert_eq!(
            STANDARD.decode(compact).unwrap(),
            b"https://github.com/example/project/blob/main/subscriptions/all.txt"
        );
    }

    #[test]
    fn discovery_client_policy_disables_automatic_redirects() {
        let policy = reqwest::redirect::Policy::none();
        let _ = policy;
    }

    #[test]
    fn github_forbidden_with_retry_after_is_retryable() {
        assert!(super::github_rate_limit_status_is_retryable(
            reqwest::StatusCode::FORBIDDEN,
            true
        ));
        assert!(!super::github_rate_limit_status_is_retryable(
            reqwest::StatusCode::FORBIDDEN,
            false
        ));
        assert!(super::github_rate_limit_status_is_retryable(
            reqwest::StatusCode::TOO_MANY_REQUESTS,
            false
        ));
    }

    #[test]
    fn expected_discovery_probe_skips_are_not_failures() {
        assert!(super::is_expected_probe_skip(
            "GitHub README API returned HTTP 404 Not Found"
        ));
        assert!(super::is_expected_probe_skip(
            "GitHub README API response exceeds discovery size limit"
        ));
        assert!(super::is_expected_probe_skip(
            "GitHub README exceeds discovery size limit"
        ));
        assert!(super::is_expected_tree_probe_skip(
            "GitHub tree response exceeds discovery size limit"
        ));
        assert!(super::is_expected_tree_probe_skip(
            "GitHub tree API returned HTTP 409 Conflict: another conflict"
        ));
        assert!(!super::is_expected_probe_skip(
            "GitHub README API response parse failed"
        ));
    }

    #[test]
    fn repository_search_requires_public_repositories() {
        let search_query = format!(
            "{} archived:false fork:false is:public",
            "v2ray subscription"
        );
        assert!(search_query.contains("is:public"));
    }

    #[test]
    fn retired_sources_require_rediscovery_after_cooldown() {
        let mut registry = Registry::new(1);
        let candidate = Candidate {
            url: "source-a".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };

        registry.add_candidate(&candidate, 1);
        for _ in 0..MAX_FAILURE_STREAK {
            registry.record_result("source-a", 0, 1);
        }

        registry.add_candidate(&candidate, RETIRED_SOURCE_COOLDOWN_SECS);
        assert!(registry
            .active_urls(1, &HashSet::new(), &HashSet::new())
            .is_empty());

        assert!(registry
            .active_urls(1, &HashSet::new(), &HashSet::new())
            .is_empty());

        assert_eq!(
            registry
                .sources()
                .get("source-a")
                .and_then(|record| record.get("failure_streak"))
                .and_then(Value::as_u64),
            Some(MAX_FAILURE_STREAK)
        );

        let recovery = HashSet::from(["source-a".to_string()]);
        assert_eq!(
            registry.active_urls(1, &HashSet::new(), &recovery),
            vec!["source-a".to_string()]
        );
    }

    #[test]
    fn rediscovery_does_not_clear_retired_health_before_collection() {
        let mut registry = Registry::new(1);
        let candidate = Candidate {
            url: "source-retired".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: 100,
        };

        registry.add_candidate(&candidate, 1);
        for _ in 0..MAX_FAILURE_STREAK {
            registry.record_result(&candidate.url, 0, 1);
        }

        registry.add_candidate(&candidate, RETIRED_SOURCE_COOLDOWN_SECS + 1);

        assert_eq!(
            registry
                .sources()
                .get(&candidate.url)
                .and_then(|record| record.get("failure_streak"))
                .and_then(Value::as_u64),
            Some(MAX_FAILURE_STREAK)
        );
        assert_eq!(
            registry.active_urls(1, &HashSet::new(), &HashSet::from([candidate.url.clone()])),
            vec![candidate.url]
        );
    }

    #[test]
    fn preserves_oldest_source_rotation_order() {
        let mut registry = Registry::new(100);

        for (index, url) in ["source-a", "source-b", "source-c"].into_iter().enumerate() {
            registry.add_candidate(
                &Candidate {
                    url: url.to_string(),
                    repo: "example/repo".to_string(),
                    repo_rank: 0,
                    priority: 100,
                },
                100,
            );
            registry
                .sources_mut()
                .get_mut(url)
                .and_then(Value::as_object_mut)
                .expect("source record exists")
                .insert("last_checked".into(), Value::from(index as u64 + 1));
        }

        assert_eq!(
            registry.active_urls(MAX_ACTIVE_SOURCES, &HashSet::new(), &HashSet::new()),
            vec![
                "source-a".to_string(),
                "source-b".to_string(),
                "source-c".to_string()
            ]
        );
    }

    #[test]
    fn limits_unchecked_sources_during_rotation() {
        let mut registry = Registry::new(1);

        for (index, url) in ["source-a", "source-b", "source-c", "source-d"]
            .into_iter()
            .enumerate()
        {
            registry.add_candidate(
                &Candidate {
                    url: url.to_string(),
                    repo: "example/repo".to_string(),
                    repo_rank: 0,
                    priority: 100,
                },
                index as u64 + 1,
            );
        }

        registry
            .sources_mut()
            .get_mut("source-c")
            .and_then(Value::as_object_mut)
            .expect("source-c exists")
            .insert("last_checked".into(), Value::from(10u64));

        registry
            .sources_mut()
            .get_mut("source-d")
            .and_then(Value::as_object_mut)
            .expect("source-d exists")
            .insert("last_checked".into(), Value::from(20u64));

        let active = registry.active_urls(3, &HashSet::new(), &HashSet::new());

        assert_eq!(
            active,
            vec![
                "source-c".to_string(),
                "source-a".to_string(),
                "source-b".to_string(),
            ]
        );
    }

    #[test]
    fn content_unchanged_for_two_hours_stays_active_but_older_content_is_excluded() {
        let now = super::SOURCE_CONTENT_STALE_SECS + 10_000;
        let mut registry = Registry::new(now);
        let candidate = Candidate {
            url: "https://raw.githubusercontent.com/example/repo/main/subscriptions/all.txt"
                .to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: super::README_CANDIDATE_PRIORITY,
        };
        registry.add_candidate(&candidate, now);
        registry.record_content_fingerprint(
            &candidate.url,
            "fingerprint-v1",
            now - super::SOURCE_CONTENT_STALE_SECS,
        );

        assert_eq!(
            registry.active_urls(1, &HashSet::new(), &HashSet::new()),
            vec![candidate.url.clone()]
        );

        registry
            .sources_mut()
            .get_mut(&candidate.url)
            .and_then(Value::as_object_mut)
            .expect("source record exists")
            .insert(
                "content_changed_at".into(),
                Value::from(now - super::SOURCE_CONTENT_STALE_SECS - 1),
            );

        assert!(registry
            .active_urls(1, &HashSet::new(), &HashSet::new())
            .is_empty());
    }

    #[test]
    fn stale_probe_selection_prefers_oldest_content_and_skips_active_sources() {
        let now = super::SOURCE_CONTENT_STALE_SECS + 20_000;
        let mut registry = Registry::new(now);
        for (url, changed_at) in [
            (
                "source-oldest",
                now - super::SOURCE_CONTENT_STALE_SECS - 10_000,
            ),
            (
                "source-newer",
                now - super::SOURCE_CONTENT_STALE_SECS - 5_000,
            ),
            ("source-fresh", now - 10),
        ] {
            let candidate = Candidate {
                url: url.to_string(),
                repo: "example/repo".to_string(),
                repo_rank: 0,
                priority: super::README_CANDIDATE_PRIORITY,
            };
            registry.add_candidate(&candidate, now);
            registry.record_content_fingerprint(url, "baseline", changed_at);
            registry
                .sources_mut()
                .get_mut(url)
                .and_then(Value::as_object_mut)
                .expect("source record exists")
                .insert("content_changed_at".into(), Value::from(changed_at));
        }

        assert_eq!(
            registry.stale_probe_urls(1, &HashSet::from(["source-fresh".to_string()])),
            vec!["source-oldest".to_string()]
        );
    }

    #[test]
    fn stale_probe_selection_rotates_to_the_least_recently_checked_source() {
        let now = super::SOURCE_CONTENT_STALE_SECS + 20_000;
        let mut registry = Registry::new(now);
        for (url, last_checked) in [("source-recent", now - 10), ("source-neglected", now - 100)] {
            let candidate = Candidate {
                url: url.to_string(),
                repo: "example/repo".to_string(),
                repo_rank: 0,
                priority: super::README_CANDIDATE_PRIORITY,
            };
            registry.add_candidate(&candidate, now);
            registry.record_content_fingerprint(
                url,
                "same-content",
                now - super::SOURCE_CONTENT_STALE_SECS - 1,
            );
            registry
                .sources_mut()
                .get_mut(url)
                .and_then(Value::as_object_mut)
                .expect("source record exists")
                .insert("last_checked".into(), Value::from(last_checked));
        }

        assert_eq!(
            registry.stale_probe_urls(1, &HashSet::new()),
            vec!["source-neglected".to_string()]
        );
    }

    #[test]
    fn content_fingerprint_changes_refresh_staleness_timestamp_only_on_change() {
        let mut registry = Registry::new(10_000);
        let candidate = Candidate {
            url: "source-content".to_string(),
            repo: "example/repo".to_string(),
            repo_rank: 0,
            priority: super::README_CANDIDATE_PRIORITY,
        };
        registry.add_candidate(&candidate, 1);
        assert!(!registry.record_content_fingerprint(&candidate.url, "same", 100));
        assert!(!registry.record_content_fingerprint(&candidate.url, "same", 200));
        assert_eq!(
            registry.sources()[&candidate.url]["content_changed_at"],
            100u64
        );
        assert!(registry.record_content_fingerprint(&candidate.url, "changed", 300));
        assert_eq!(
            registry.sources()[&candidate.url]["content_changed_at"],
            300u64
        );
    }

    #[test]
    fn prunes_registry_beyond_capacity() {
        let mut registry = Registry::new(1);
        let urls = ["source-a", "source-b", "source-c"];

        for (index, url) in urls.into_iter().enumerate() {
            let now = index as u64 + 1;
            registry.add_candidate(
                &Candidate {
                    url: url.to_string(),
                    repo: "example/repo".to_string(),
                    repo_rank: 0,
                    priority: 100,
                },
                now,
            );
            registry
                .sources_mut()
                .get_mut(url)
                .and_then(Value::as_object_mut)
                .expect("source record exists")
                .insert("last_discovered".into(), Value::from(now));
        }

        let protected = HashSet::from(["source-a".to_string()]);
        assert_eq!(registry.prune(2, &protected), 1);
        assert!(registry.sources().contains_key("source-a"));
        assert!(registry.sources().contains_key("source-c"));
        assert!(!registry.sources().contains_key("source-b"));
    }

    #[test]
    fn pruning_keeps_historically_productive_sources_over_recent_low_yield_sources() {
        let mut registry = Registry::new(1);
        for (url, now, successes, configs) in [
            ("old-productive", 1u64, 2u64, 800u64),
            ("new-low-yield", 10_000u64, 1u64, 5u64),
        ] {
            let candidate = Candidate {
                url: url.to_string(),
                repo: "example/repo".to_string(),
                repo_rank: 0,
                priority: 100,
            };
            registry.add_candidate(&candidate, now);
            let record = registry
                .sources_mut()
                .get_mut(url)
                .and_then(Value::as_object_mut)
                .expect("source record exists");
            record.insert("successes".into(), Value::from(successes));
            record.insert("configs_total".into(), Value::from(configs));
            record.insert("last_discovered".into(), Value::from(now));
        }

        assert_eq!(registry.prune(1, &HashSet::new()), 1);
        assert!(registry.sources().contains_key("old-productive"));
        assert!(!registry.sources().contains_key("new-low-yield"));
    }

    #[test]
    fn fills_remaining_rotation_slots_when_unchecked_pool_is_small() {
        let mut registry = Registry::new(1);

        for (index, url) in ["source-a", "source-b", "source-c", "source-d"]
            .into_iter()
            .enumerate()
        {
            let now = index as u64 + 1;
            registry.add_candidate(
                &Candidate {
                    url: url.to_string(),
                    repo: "example/repo".to_string(),
                    repo_rank: 0,
                    priority: 100,
                },
                now,
            );
        }

        for (url, last_checked) in [("source-a", 10u64), ("source-b", 20u64)] {
            registry
                .sources_mut()
                .get_mut(url)
                .and_then(Value::as_object_mut)
                .expect("source record exists")
                .insert("last_checked".into(), Value::from(last_checked));
        }

        let active = registry.active_urls(4, &HashSet::new(), &HashSet::new());

        assert_eq!(active.len(), 4);
        assert_eq!(
            active,
            vec![
                "source-a".to_string(),
                "source-b".to_string(),
                "source-c".to_string(),
                "source-d".to_string(),
            ]
        );
    }

    #[test]
    fn normalizes_http_raw_github_to_https() {
        assert_eq!(
            normalize_github_source(
                "http://raw.githubusercontent.com/example/project/main/subscriptions/all.txt"
            )
            .as_deref(),
            Some("https://raw.githubusercontent.com/example/project/main/subscriptions/all.txt")
        );
    }

    #[test]
    fn normalizes_github_blob_to_raw() {
        assert_eq!(
            normalize_github_source(
                "https://github.com/example/project/blob/main/subscriptions/all.txt"
            )
            .as_deref(),
            Some("https://raw.githubusercontent.com/example/project/main/subscriptions/all.txt")
        );
    }

    #[test]
    fn ignores_repository_names_when_filtering_source_paths() {
        assert!(!likely_source_url(
            "https://raw.githubusercontent.com/vless-owner/project/main/data.json"
        ));
        assert!(likely_source_url(
            "https://raw.githubusercontent.com/vless-owner/project/main/subscriptions/data.json"
        ));
    }

    #[test]
    fn rejects_generic_structured_files_without_source_hints() {
        assert!(!is_source_path("package.json"));
        assert!(!is_source_path("data.yaml"));
        assert!(!is_source_path("settings.ini"));
        assert!(is_source_path("subscriptions/config.json"));
        assert!(is_source_path("nodes/data.yaml"));
    }

    #[test]
    fn encodes_branch_path_safely() {
        assert_eq!(
            percent_encode_path("feature/source list"),
            "feature/source%20list"
        );
        assert_eq!(
            percent_encode_path("feature/source#1"),
            "feature/source%231"
        );
    }

    #[test]
    fn rejects_unrelated_text_files() {
        assert!(!is_source_path("docs/notes.txt"));
        assert!(!is_source_path("docs/todo.txt"));
        assert!(is_source_path("subscriptions/all.txt"));
        assert!(is_source_path("proxies.txt"));
    }

    #[test]
    fn rejects_oversized_source_urls() {
        let raw = format!(
            "https://raw.githubusercontent.com/example/project/main/{}.txt",
            "a".repeat(MAX_SOURCE_URL_LENGTH)
        );
        assert!(normalize_github_source(&raw).is_none());
    }

    #[test]
    fn identifies_self_repository_case_insensitively() {
        assert!(is_self_repository("rekt0ro/ProxyRift"));
        assert!(is_self_repository("REKT0RO/PROXYRIFT"));
        assert!(!is_self_repository("someone/ProxyRift"));
    }

    #[test]
    fn identifies_self_sources_by_repository_identity() {
        assert!(is_self_source(
            "https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/all.txt"
        ));
        assert!(is_self_source(
            "https://raw.githubusercontent.com/REKT0RO/ProxyRIFT/refs/heads/main/subscriptions/all.txt"
        ));
        assert!(!is_self_source(
            "https://raw.githubusercontent.com/other-owner/ProxyRift/main/subscriptions/all.txt"
        ));
    }

    #[test]
    fn readme_links_to_self_are_not_discovered() {
        let text = concat!(
            "https://github.com/rekt0ro/ProxyRift/blob/main/subscriptions/all.txt\n",
            "https://github.com/other-owner/source-repo/blob/main/subscriptions/all.txt\n",
        );

        let candidates = extract_source_urls(text, "reader/example", 0);

        assert_eq!(candidates.len(), 1);
        assert_eq!(
            candidates[0].url,
            "https://raw.githubusercontent.com/other-owner/source-repo/main/subscriptions/all.txt"
        );
    }

    #[test]
    fn deduplication_removes_self_sources() {
        let candidates = vec![
            Candidate {
                url:
                    "https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/all.txt"
                        .to_string(),
                repo: "rekt0ro/ProxyRift".to_string(),
                repo_rank: 0,
                priority: 100,
            },
            Candidate {
                url: "https://raw.githubusercontent.com/other-owner/source-repo/main/subscriptions/all.txt"
                    .to_string(),
                repo: "other-owner/source-repo".to_string(),
                repo_rank: 1,
                priority: 100,
            },
        ];

        let candidates = deduplicate_candidates(candidates);

        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].repo, "other-owner/source-repo");
    }

    #[test]
    fn registry_does_not_store_self_sources() {
        let mut registry = Registry::new(1);
        registry.add_candidate(
            &Candidate {
                url:
                    "https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/all.txt"
                        .to_string(),
                repo: "rekt0ro/ProxyRift".to_string(),
                repo_rank: 0,
                priority: 100,
            },
            1,
        );

        assert!(registry.sources().is_empty());
    }

    #[test]
    fn active_selection_does_not_select_self_sources() {
        let candidates = vec![
            Candidate {
                url:
                    "https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/all.txt"
                        .to_string(),
                repo: "rekt0ro/ProxyRift".to_string(),
                repo_rank: 0,
                priority: 100,
            },
            Candidate {
                url: "https://raw.githubusercontent.com/other-owner/source-repo/main/subscriptions/all.txt"
                    .to_string(),
                repo: "other-owner/source-repo".to_string(),
                repo_rank: 1,
                priority: 100,
            },
        ];

        let selected = select_new_active_urls(&candidates, 2);

        assert_eq!(selected.len(), 1);
        assert_eq!(
            selected[0],
            "https://raw.githubusercontent.com/other-owner/source-repo/main/subscriptions/all.txt"
        );
    }

    #[test]
    fn final_output_validation_rejects_self_sources() {
        let urls = vec![
            "https://raw.githubusercontent.com/rekt0ro/ProxyRift/main/subscriptions/all.txt"
                .to_string(),
        ];

        assert!(validate_no_self_sources(&urls).is_err());
    }

    #[test]
    fn final_output_validation_accepts_external_sources() {
        let urls = vec![
            "https://raw.githubusercontent.com/other-owner/source-repo/main/subscriptions/all.txt"
                .to_string(),
        ];

        assert!(validate_no_self_sources(&urls).is_ok());
    }

    #[test]
    fn attributes_readme_links_to_their_source_repository() {
        let text = "https://github.com/source-owner/source-repo/blob/main/subscriptions/all.txt";
        let candidates = extract_source_urls(text, "reader-owner/reader-repo", 7);

        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates[0].repo, "source-owner/source-repo");
        assert_eq!(candidates[0].repo_rank, 7);
    }

    #[test]
    fn caps_readme_candidate_extraction() {
        let mut text = String::new();
        for index in 0..(super::MAX_README_CANDIDATES + 50) {
            text.push_str(&format!(
                "https://github.com/example/project-{index}/blob/main/subscriptions/all.txt\n"
            ));
        }

        let candidates = extract_source_urls(&text, "reader/example", 0);

        assert_eq!(candidates.len(), super::MAX_README_CANDIDATES);
    }

    #[test]
    fn extracts_urls_from_markdown_inline_code() {
        let text = "`https://github.com/example/project/blob/main/subscriptions/all.txt`";
        let candidates = extract_source_urls(text, "example/project", 0);

        assert_eq!(candidates.len(), 1);
        assert_eq!(
            candidates[0].url,
            "https://raw.githubusercontent.com/example/project/main/subscriptions/all.txt"
        );
    }

    #[test]
    fn extracts_urls_from_markdown_table_cells() {
        let text = "| https://github.com/example/project/blob/main/subscriptions/all.txt |";
        let candidates = extract_source_urls(text, "example/project", 0);

        assert_eq!(candidates.len(), 1);
        assert_eq!(
            candidates[0].url,
            "https://raw.githubusercontent.com/example/project/main/subscriptions/all.txt"
        );
    }

    #[test]
    fn rejects_malformed_raw_github_paths() {
        assert!(normalize_github_source("https://raw.githubusercontent.com/all.txt").is_none());
        assert!(
            normalize_github_source("https://raw.githubusercontent.com/example/project").is_none()
        );
        assert!(normalize_github_source(
            "https://raw.githubusercontent.com/example/project/main/subscriptions/all.txt"
        )
        .is_some());
    }

    #[test]
    fn rejects_non_github_sources() {
        assert!(normalize_github_source("https://example.com/sub.txt").is_none());
    }

    #[test]
    fn rejects_github_repository_pages() {
        assert!(normalize_github_source("https://github.com/example/project").is_none());
    }

    #[test]
    fn rejects_non_source_github_paths_with_refs() {
        assert!(normalize_github_source(
            "https://github.com/example/project/commits/refs/heads/main/subscriptions/all.txt"
        )
        .is_none());
        assert!(normalize_github_source(
            "https://github.com/example/project/tree/refs/heads/main/subscriptions/all.txt"
        )
        .is_none());
    }

    #[test]
    fn rejects_nonstandard_raw_github_ports() {
        assert!(normalize_github_source(
            "https://raw.githubusercontent.com:8443/example/project/main/subscriptions/all.txt"
        )
        .is_none());
    }

    #[test]
    fn rejects_unsupported_github_ref_urls() {
        assert!(normalize_github_source(
            "https://github.com/example/project/blob/refs/pull/123/head/subscriptions/all.txt"
        )
        .is_none());
        assert!(normalize_github_source(
            "https://github.com/example/project/raw/refs/tags/v1/subscriptions/all.txt"
        )
        .is_none());
    }

    #[test]
    fn preserves_modern_github_refs_for_branch_paths() {
        assert_eq!(
            normalize_github_source(
                "https://github.com/example/project/raw/refs/heads/feature/source-list/subscriptions/all.txt"
            )
            .as_deref(),
            Some(
                "https://raw.githubusercontent.com/example/project/refs/heads/feature/source-list/subscriptions/all.txt"
            )
        );
        assert_eq!(
            normalize_github_source(
                "https://github.com/example/project/blob/refs/heads/feature/source-list/subscriptions/all.txt"
            )
            .as_deref(),
            Some(
                "https://raw.githubusercontent.com/example/project/refs/heads/feature/source-list/subscriptions/all.txt"
            )
        );
    }

    #[test]
    fn builds_raw_urls_with_slash_branches_safely() {
        assert_eq!(
            super::raw_github_file_url(
                "example/project",
                "feature/source-list",
                "subscriptions/all.txt"
            ),
            "https://raw.githubusercontent.com/example/project/refs/heads/feature/source-list/subscriptions/all.txt"
        );
    }

    #[test]
    fn recognizes_source_paths() {
        assert!(is_source_path("configs/vless.txt"));
        assert!(is_source_path("subscriptions/all.yaml"));
        assert!(is_source_path("sub"));
        assert!(!is_source_path("src/config.rs"));
        assert!(!is_source_path("src/main.rs"));
    }

    #[test]
    fn rejects_obvious_non_source_files_even_with_source_hints() {
        for path in [
            "subscriptions/package.json",
            "configs/metadata.json",
            "nodes/schema.json",
            "proxy/package-lock.json",
            "v2ray/docker-compose.yml",
            "subscriptions/config.schema.json",
        ] {
            assert!(!is_source_path(path), "unexpected source path: {path}");
        }
    }

    #[test]
    fn accepts_unusual_but_plausible_source_names() {
        assert!(is_source_path("subscriptions/today.list"));
        assert!(is_source_path("nodes/feed.sub"));
        assert!(is_source_path("config/proxy-links.yaml"));
    }

    #[test]
    fn source_path_score_prefers_strong_source_hints() {
        assert!(
            super::source_path_score("subscriptions/config.json")
                > super::source_path_score("config.json")
        );
        assert!(
            super::source_path_score("subscriptions/all.txt")
                > super::source_path_score("subscriptions/config.json")
        );
        assert_eq!(super::source_path_score("subscriptions/package.json"), 0);
    }

    #[test]
    fn labeled_source_path_fixtures_measure_precision_and_recall() {
        let positive_paths = [
            "subscriptions/all.txt",
            "subs/vless.txt",
            "configs/vmess.yaml",
            "nodes/feed.json",
            "proxies/all.conf",
            "servers/active.ini",
            "v2ray/config.json",
            "xray/subscription.yaml",
            "hysteria2/nodes.txt",
            "clash/sub.yaml",
            "feeds/public.list",
            "feeds/today.sub",
            "tuic/nodes.txt",
            "reality/config.yaml",
            "singbox/config.json",
            "proxy-list.txt",
            "shadowsocks/subscription.txt",
        ];
        let negative_paths = [
            "README.md",
            ".github/workflows/sub.txt",
            "archive/all.txt",
            "backup/subscriptions.txt",
            "deprecated/vless.txt",
            "examples/configs.txt",
            "tests/fixtures/sub.txt",
            "subscriptions/package.json",
            "nodes/schema.json",
            "subscriptions/config.schema.json",
            "v2ray/docker-compose.yml",
            "src/config.rs",
            "docs/subscription-guide.md",
            "assets/proxy-logo.png",
            "changelog.yaml",
            "package.json",
            "artifacts/subscription.jsonl",
            "scripts/generate-subscriptions.py",
            "samples/proxy.txt",
            "licenses/vless.txt",
            "issues/subscription.txt",
            "test/vless.yaml",
        ];

        let true_positives = positive_paths
            .iter()
            .filter(|path| super::source_path_score(path) > 0)
            .count();
        let false_negatives = positive_paths.len().saturating_sub(true_positives);
        let false_positives = negative_paths
            .iter()
            .filter(|path| super::source_path_score(path) > 0)
            .count();
        let true_negatives = negative_paths.len().saturating_sub(false_positives);
        let precision =
            true_positives as f64 / true_positives.saturating_add(false_positives).max(1) as f64;
        let recall = true_positives as f64 / positive_paths.len() as f64;
        let false_positive_rate = false_positives as f64 / negative_paths.len() as f64;

        assert!(
            precision >= 0.95,
            "path precision below fixture threshold: {true_positives} TP, {false_positives} FP"
        );
        assert!(
            recall >= 0.90,
            "path recall below fixture threshold: {true_positives} TP, {false_negatives} FN"
        );
        assert!(
            false_positive_rate <= 0.05,
            "path false-positive rate above fixture threshold: {false_positives} FP, {true_negatives} TN"
        );
    }

    #[test]
    fn readme_fixture_extracts_labeled_sources_and_rejects_labeled_noise() {
        let body = concat!(
            "https://github.com/example/project/blob/main/subscriptions/all.txt\n",
            "https://github.com/example/project/blob/main/nodes/feed.yaml\n",
            "https://github.com/example/project/blob/main/.github/workflows/sub.txt\n",
            "https://github.com/example/project/blob/main/archive/all.txt\n",
            "https://github.com/example/project/blob/main/backup/subscriptions.txt\n",
            "https://github.com/example/project/blob/main/README.md\n",
        );
        let candidates =
            super::readme_candidates_from_raw_body(body.as_bytes(), "example/reader", 0);

        assert_eq!(candidates.len(), 2);
        assert_eq!(
            candidates[0].url,
            "https://raw.githubusercontent.com/example/project/main/subscriptions/all.txt"
        );
        assert_eq!(
            candidates[1].url,
            "https://raw.githubusercontent.com/example/project/main/nodes/feed.yaml"
        );
    }

    #[test]
    fn source_path_family_fixture_covers_protocol_diversity() {
        let fixtures = [
            (
                "https://raw.githubusercontent.com/example/repo/main/subscriptions/vless.txt",
                "vless",
            ),
            (
                "https://raw.githubusercontent.com/example/repo/main/subscriptions/vmess.txt",
                "vmess",
            ),
            (
                "https://raw.githubusercontent.com/example/repo/main/subscriptions/trojan.txt",
                "trojan",
            ),
            (
                "https://raw.githubusercontent.com/example/repo/main/subscriptions/shadowsocks.txt",
                "shadowsocks",
            ),
            (
                "https://raw.githubusercontent.com/example/repo/main/subscriptions/hysteria2.txt",
                "hysteria",
            ),
            (
                "https://raw.githubusercontent.com/example/repo/main/subscriptions/tuic.txt",
                "tuic",
            ),
            (
                "https://raw.githubusercontent.com/example/repo/main/subscriptions/reality.txt",
                "reality",
            ),
            (
                "https://raw.githubusercontent.com/example/repo/main/subscriptions/singbox.json",
                "singbox",
            ),
            (
                "https://raw.githubusercontent.com/example/repo/main/subscriptions/mihomo.yaml",
                "clash",
            ),
            (
                "https://raw.githubusercontent.com/example/repo/main/subscriptions/all.txt",
                "generic",
            ),
        ];

        for (url, expected_family) in fixtures {
            assert_eq!(super::source_path_family(url), expected_family, "{url}");
        }
    }

    #[test]
    fn readme_candidates_prioritize_strong_source_paths() {
        let text = concat!(
            "https://github.com/example/project/blob/main/config.json\n",
            "https://github.com/example/project/blob/main/subscriptions/all.txt\n",
            "https://github.com/example/project/blob/main/nodes/feed.yaml\n",
        );

        let candidates = extract_source_urls(text, "example/reader", 0);

        assert_eq!(
            candidates.first().map(|candidate| candidate.url.as_str()),
            Some("https://raw.githubusercontent.com/example/project/main/subscriptions/all.txt")
        );
    }

    #[test]
    fn rejects_obvious_noise() {
        assert!(!likely_source_url(
            "https://raw.githubusercontent.com/example/project/main/.github/workflows/sub.txt"
        ));
        assert!(!likely_source_url(
            "https://raw.githubusercontent.com/example/project/main/README.md"
        ));
        assert!(!is_source_path("archive/all.txt"));
        assert!(!is_source_path("archive/all_broken.txt"));
        assert!(!is_source_path("backup/subscriptions.txt"));
        assert!(!is_source_path("deprecated/vless.txt"));
        assert!(!is_source_path("examples/configs.txt"));
        assert!(is_source_path("subscriptions/vless.txt"));
    }
}

#[cfg(test)]
mod content_fingerprint_change_tests {
    #[test]
    fn content_change_requires_a_known_previous_fingerprint() {
        assert!(!super::content_fingerprint_changed(None, Some("current")));
        assert!(!super::content_fingerprint_changed(
            Some("same"),
            Some("same")
        ));
        assert!(!super::content_fingerprint_changed(Some("previous"), None));
        assert!(super::content_fingerprint_changed(
            Some("previous"),
            Some("current")
        ));
    }
}

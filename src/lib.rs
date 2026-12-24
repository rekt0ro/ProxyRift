pub mod backend;
pub mod clash;
pub mod light_training;
pub mod ml_intelligence_v2;
pub mod observation_v2;
pub mod regional_intake;
pub mod singbox;
pub mod source_discovery;
pub mod speed_ranking;
pub mod validator;

use std::sync::OnceLock;

static COMPACT_LOGS_ENABLED: OnceLock<bool> = OnceLock::new();

pub fn compact_logs_enabled() -> bool {
    *COMPACT_LOGS_ENABLED.get_or_init(|| {
        std::env::var("PROXYRIFT_LOG_MODE")
            .is_ok_and(|mode| mode.trim().eq_ignore_ascii_case("compact"))
    })
}

pub fn should_emit_compact_progress(
    completed: usize,
    batch_size: usize,
    interval: usize,
    terminal: bool,
) -> bool {
    if !compact_logs_enabled() || terminal || interval == 0 {
        return true;
    }

    completed / interval > completed.saturating_sub(batch_size) / interval
}

pub fn sanitize_core_log_text(contents: &str) -> String {
    static ANSI_PATTERN: OnceLock<regex::Regex> = OnceLock::new();
    static URI_PATTERN: OnceLock<regex::Regex> = OnceLock::new();
    static UUID_PATTERN: OnceLock<regex::Regex> = OnceLock::new();
    static SECRET_PATTERN: OnceLock<regex::Regex> = OnceLock::new();
    static HASH_PATTERN: OnceLock<regex::Regex> = OnceLock::new();

    let ansi = ANSI_PATTERN.get_or_init(|| {
        regex::Regex::new(r"\x1b\[[0-9;]*[A-Za-z]").expect("valid ANSI escape pattern")
    });
    let uri = URI_PATTERN.get_or_init(|| {
        regex::Regex::new(r#"(?i)\b[a-z][a-z0-9+.-]*://[^\s"'<>]+"#)
            .expect("valid core log URI pattern")
    });
    let uuid = UUID_PATTERN.get_or_init(|| {
        regex::Regex::new(r"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b")
            .expect("valid core log UUID pattern")
    });
    let secret = SECRET_PATTERN.get_or_init(|| {
        regex::Regex::new(
            r#"(?i)\b(password|uuid|token|secret|authorization|private[_-]?key)\b["']?\s*[:=]\s*["']?([^\s,;}"']+)"#,
        )
        .expect("valid core log secret pattern")
    });
    let hash = HASH_PATTERN.get_or_init(|| {
        regex::Regex::new(r"(?i)\b[0-9a-f]{24,}\b").expect("valid core log hash pattern")
    });

    let without_ansi = ansi.replace_all(contents, "");
    let without_uris = uri.replace_all(without_ansi.as_ref(), "<redacted-uri>");
    let without_uuids = uuid.replace_all(without_uris.as_ref(), "<redacted-id>");
    let without_secrets = secret.replace_all(without_uuids.as_ref(), "$1=<redacted>");
    hash.replace_all(without_secrets.as_ref(), "<redacted-hash>")
        .into_owned()
}

pub fn compact_core_log_summary(contents: &str) -> String {
    let markers = [
        "fatal",
        "error",
        "failed",
        "invalid",
        "panic",
        "timeout",
        "refused",
        "unsupported",
    ];
    let mut selected = Vec::new();

    for line in contents.lines().rev() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        if trimmed.is_empty() || !markers.iter().any(|marker| lower.contains(marker)) {
            continue;
        }

        let sanitized = sanitize_core_log_text(trimmed);
        let clipped = sanitized.chars().take(240).collect::<String>();
        if !selected.contains(&clipped) {
            selected.push(clipped);
        }
        if selected.len() == 3 {
            break;
        }
    }

    if selected.is_empty() {
        return "no actionable core diagnostic lines captured".to_string();
    }

    selected.reverse();
    selected.join(" | ")
}

#[macro_export]
macro_rules! emit_log_if {
    ($condition:expr; $($arg:tt)*) => {
        if $condition {
            println!($($arg)*);
        }
    };
}

#[cfg(test)]
mod log_tests {
    use super::{compact_core_log_summary, sanitize_core_log_text};

    #[test]
    fn compact_core_diagnostics_keep_actionable_errors_and_redact_secrets() {
        let log = concat!(
            "\u{1b}[31mFATAL\u{1b}[0m invalid spiderX: PLANB_NET\n",
            "INFO startup banner with no diagnostic value\n",
            "ERROR invalid credential password=private-secret\n",
            "failed request to vless://user:pass@proxy.example:443 and hash 0123456789abcdef0123456789abcdef\n",
        );

        let summary = compact_core_log_summary(log);
        assert!(summary.contains("FATAL"));
        assert!(summary.contains("invalid spiderX"));
        assert!(summary.contains("password=<redacted>"));
        assert!(summary.contains("<redacted-uri>"));
        assert!(summary.contains("<redacted-hash>"));
        assert!(!summary.contains("private-secret"));
        assert!(!summary.contains("proxy.example"));
        assert!(!summary.contains("startup banner"));

        let verbose = sanitize_core_log_text(log);
        assert!(!verbose.contains("private-secret"));
        assert!(!verbose.contains("proxy.example"));
    }
}

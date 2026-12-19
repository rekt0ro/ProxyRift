use proxyrift::backend::backend_for_config;
use proxyrift::singbox::validate_candidates_with_target as validate_singbox_candidates;
use proxyrift::validator::{
    read_lines, validate_candidates, write_lines, write_metadata, ProxyMetrics, MAX_LATENCY_MS,
    PRIMARY_TARGET,
};
use std::collections::HashMap;
use std::env;
use std::time::Duration;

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

#[derive(Default)]
struct CandidateGroups {
    xray: Vec<String>,
    singbox: Vec<String>,
    fallback: Vec<String>,
}

fn partition_candidates(candidates: Vec<String>) -> CandidateGroups {
    let mut groups = CandidateGroups::default();

    for config in candidates {
        match backend_for_config(&config) {
            "xray" => groups.xray.push(config),
            "fallback" => {
                groups.singbox.push(config.clone());
                groups.fallback.push(config);
            }
            _ => groups.singbox.push(config),
        }
    }

    groups
}

fn ranked(metadata: &std::collections::HashMap<String, ProxyMetrics>) -> Vec<String> {
    let mut configs: Vec<_> = metadata.keys().cloned().collect();
    configs.sort_unstable_by(|a, b| {
        let ma = &metadata[a];
        let mb = &metadata[b];
        (mb.successes as f64 / mb.attempts.max(1) as f64)
            .total_cmp(&(ma.successes as f64 / ma.attempts.max(1) as f64))
            .then_with(|| mb.successes.cmp(&ma.successes))
            .then_with(|| ma.median_ms.total_cmp(&mb.median_ms))
            .then_with(|| ma.jitter_ms.total_cmp(&mb.jitter_ms))
            .then_with(|| mb.throughput_kbps.total_cmp(&ma.throughput_kbps))
            .then_with(|| ma.min_ms.total_cmp(&mb.min_ms))
            .then_with(|| a.cmp(b))
    });
    configs
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!(
            "Usage: check_proxies --input FILE --output FILE [--metadata FILE] [--workers N] \
             [--batch-size N] [--timeout SECONDS] [--target URL] [--xray PATH] [--singbox PATH]"
        );
        return Ok(());
    }

    let input = required(&args, "--input")?;
    let output = required(&args, "--output")?;
    let metadata_path = value(&args, "--metadata", "");
    let workers = value(&args, "--workers", "20")
        .parse::<usize>()
        .map_err(|_| "invalid --workers".to_string())?;
    let batch_size = value(&args, "--batch-size", "100")
        .parse::<usize>()
        .map_err(|_| "invalid --batch-size".to_string())?;
    let timeout = value(&args, "--timeout", "1")
        .parse::<f64>()
        .map_err(|_| "invalid --timeout".to_string())?;
    if !timeout.is_finite() || timeout <= 0.0 {
        return Err("invalid --timeout: must be a positive finite number".to_string());
    }
    let target = value(&args, "--target", PRIMARY_TARGET);
    let xray_binary = value(&args, "--xray", "xray");
    let singbox_binary = value(&args, "--singbox", "sing-box");

    let candidates = read_lines(&input)?;

    let CandidateGroups {
        xray: mut xray_candidates,
        singbox: singbox_candidates,
        fallback: fallback_candidates,
    } = partition_candidates(candidates);

    let singbox_metadata = if !singbox_candidates.is_empty() {
        validate_singbox_candidates(
            &singbox_binary,
            &singbox_candidates,
            &target,
            workers,
            Duration::try_from_secs_f64(timeout)
                .map_err(|_| "invalid --timeout: value overflows Duration".to_string())?,
            MAX_LATENCY_MS,
        )
        .await?
    } else {
        HashMap::<String, ProxyMetrics>::new()
    };

    xray_candidates.extend(
        fallback_candidates
            .into_iter()
            .filter(|config| !singbox_metadata.contains_key(config)),
    );

    let mut metadata = singbox_metadata;

    if !xray_candidates.is_empty() {
        metadata.extend(
            validate_candidates(
                &xray_binary,
                &xray_candidates,
                &target,
                workers,
                batch_size,
                timeout,
            )
            .await?,
        );
    }

    write_lines(&output, &ranked(&metadata))?;

    if !metadata_path.is_empty() {
        write_metadata(&metadata_path, &metadata)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::partition_candidates;

    #[test]
    fn routes_hysteria2_aliases_and_keeps_pinned_variants_on_xray() {
        let candidates = [
            "hysteria2://example.com:443",
            "hy2://example.com:443",
            "hysteria2://example.com:443?pinSHA256=abc",
            "hy2://example.com:443?pinSHA256=abc",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();

        let groups = partition_candidates(candidates);

        assert_eq!(
            groups.singbox,
            vec![
                "hysteria2://example.com:443".to_string(),
                "hy2://example.com:443".to_string(),
            ]
        );
        assert_eq!(
            groups.xray,
            vec![
                "hysteria2://example.com:443?pinSHA256=abc".to_string(),
                "hy2://example.com:443?pinSHA256=abc".to_string(),
            ]
        );
        assert!(groups.fallback.is_empty());
    }

    #[test]
    fn routes_fallback_candidates_through_singbox_and_xray() {
        let config = "vless://uuid@example.com:443?security=reality".to_string();
        let groups = partition_candidates(vec![config.clone()]);

        assert_eq!(groups.singbox, vec![config.clone()]);
        assert_eq!(groups.fallback, vec![config]);
        assert!(groups.xray.is_empty());
    }

    #[test]
    fn preserves_existing_protocol_backend_choices() {
        let candidates = [
            "socks4://example.com:1080",
            "socks4a://example.com:1080",
            "tuic://example.com:443",
            "socks5://example.com:1080",
        ]
        .into_iter()
        .map(str::to_string)
        .collect();

        let groups = partition_candidates(candidates);

        assert_eq!(
            groups.singbox,
            vec![
                "socks4://example.com:1080".to_string(),
                "socks4a://example.com:1080".to_string(),
                "tuic://example.com:443".to_string(),
            ]
        );
        assert_eq!(groups.xray, vec!["socks5://example.com:1080".to_string()]);
        assert!(groups.fallback.is_empty());
    }
}

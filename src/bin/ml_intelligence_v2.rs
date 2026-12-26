use proxyrift::ml_intelligence_v2::evaluate;
use proxyrift::observation_v2::ObservationStore;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

fn run() -> Result<(), String> {
    let temp_dir = env::var("PROXYRIFT_TMP_DIR").unwrap_or_else(|_| "/tmp/proxyrift".to_string());
    let base_path = env::var("PROXYRIFT_ML_V2_OBSERVATION_BASE_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(&temp_dir).join("observations-v2.jsonl"));
    let report_path = env::var("PROXYRIFT_ML_V2_REPORT_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(&temp_dir).join("ml-intelligence-v2-report.json"));
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs();

    let (records, input_status) = match ObservationStore::from_env(&base_path)? {
        None => (Vec::new(), "hmac_key_unavailable".to_string()),
        Some(store) => {
            let records = store.read(now)?;
            let status = if records.is_empty() {
                "no_verified_observation_records".to_string()
            } else {
                "verified_observation_records_loaded".to_string()
            };
            (records, status)
        }
    };

    let mut report = evaluate(&records, now, env::var("GITHUB_SHA").ok().as_deref());
    report.input_status = input_status;
    if let Some(parent) = report_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create report directory: {error}"))?;
    }
    let output = serde_json::to_vec_pretty(&report)
        .map_err(|error| format!("cannot serialize ML Intelligence V2 report: {error}"))?;
    let temporary = report_path.with_extension("json.tmp");
    fs::write(&temporary, output)
        .map_err(|error| format!("cannot write ML Intelligence V2 report: {error}"))?;
    fs::rename(&temporary, &report_path)
        .map_err(|error| format!("cannot publish ML Intelligence V2 report: {error}"))?;
    println!(
        "ML Intelligence V2 shadow report: input={}, observations={}, classifiers_ready={}, regressors_ready={}",
        report.input_status,
        report.observation_records,
        report
            .classifiers
            .iter()
            .filter(|task| task.status == "shadow_ready")
            .count()
            + usize::from(report.stability_classifier.status == "shadow_ready"),
        report
            .regressors
            .iter()
            .filter(|task| task.status == "shadow_ready")
            .count()
    );
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("ML Intelligence V2 evaluation failed: {error}");
        process::exit(1);
    }
}

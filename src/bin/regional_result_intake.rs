use proxyrift::regional_intake::{
    RegionalResultStore, RegionalStoreKey, RegionalTrustPolicy, SignedRegionalResultBundle,
    MAX_BUNDLE_BYTES, MAX_POLICY_BYTES, REGIONAL_STORE_KEY_ENV,
};
use std::env;
use std::fs;
use std::path::Path;
use std::process;
use std::time::{SystemTime, UNIX_EPOCH};

fn read_bounded(path: &str, limit: usize, label: &str) -> Result<Vec<u8>, String> {
    let metadata = fs::metadata(path).map_err(|error| format!("cannot inspect {label}: {error}"))?;
    if metadata.len() > limit as u64 {
        return Err(format!("{label} exceeds its size limit"));
    }
    let bytes = fs::read(path).map_err(|error| format!("cannot read {label}: {error}"))?;
    if bytes.len() > limit {
        return Err(format!("{label} exceeds its size limit"));
    }
    Ok(bytes)
}

fn run() -> Result<(), String> {
    let arguments = env::args().skip(1).collect::<Vec<_>>();
    if arguments.len() != 3 {
        return Err(
            "usage: regional_result_intake <trust-policy.json> <signed-bundle.json> <regional-store.jsonl>"
                .to_string(),
        );
    }

    let policy_bytes = read_bounded(&arguments[0], MAX_POLICY_BYTES, "regional trust policy")?;
    let policy = serde_json::from_slice::<RegionalTrustPolicy>(&policy_bytes)
        .map_err(|error| format!("regional trust policy is invalid: {error}"))?;
    let bundle_bytes = read_bounded(&arguments[1], MAX_BUNDLE_BYTES, "signed regional bundle")?;
    let bundle = serde_json::from_slice::<SignedRegionalResultBundle>(&bundle_bytes)
        .map_err(|error| format!("signed regional bundle is invalid: {error}"))?;
    let secret = env::var(REGIONAL_STORE_KEY_ENV)
        .map_err(|_| format!("{REGIONAL_STORE_KEY_ENV} must be set to a dedicated store key"))?;
    let key = RegionalStoreKey::from_secret(&secret)?;
    let store_path = Path::new(&arguments[2]);
    let store = RegionalResultStore::new(store_path, key);
    let received_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_secs();
    let accepted = store.append(bundle, &policy, received_at)?;
    println!("Verified and accepted regional result bundles: {accepted}");
    println!("Regional result store: {}", store.path().display());
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("Regional result intake rejected input: {error}");
        process::exit(1);
    }
}

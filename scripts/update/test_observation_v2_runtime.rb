#!/usr/bin/env ruby

require "yaml"

update = YAML.load_file(".github/workflows/update.yml")
collect = update.fetch("jobs").fetch("collect")
steps = collect.fetch("steps")
restore = steps.find { |step| step["name"] == "Restore prior signed Observation V2 history" }
collector = steps.find { |step| step["id"] == "collect_transport" }
light = steps.find { |step| step["id"] == "build_light" }
stage_action = YAML.load_file(".github/actions/run-update-stage/action.yml")
stage_run = stage_action.dig("runs", "steps").find { |step| step["id"] == "stage" }
evaluator = steps.find { |step| step["name"] == "Evaluate ML Intelligence V2 in shadow mode" }
summary = steps.find { |step| step["name"] == "Add Phase 4 shadow status to run summary" }
persist = steps.find { |step| step["name"] == "Persist Light learning state" }

abort "Observation V2 restore must precede the production collector" unless
  restore && collector && steps.index(restore) < steps.index(collector) &&
    restore["continue-on-error"] == true &&
    restore.fetch("run", "").include?("scripts/update/sync_observation_v2.py restore")

required_restore_env = {
  "GH_TOKEN" => "${{ github.token }}",
  "GITHUB_REPOSITORY" => "${{ github.repository }}",
  "GITHUB_RUN_ID" => "${{ github.run_id }}",
  "GITHUB_REF_NAME" => "${{ github.ref_name }}",
  "PROXYRIFT_OBSERVATION_HMAC_KEY" => "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}",
  "PROXYRIFT_TMP_DIR" => "/tmp/proxyrift"
}
abort "Observation restore must use the scoped GitHub artifact context" unless
  required_restore_env.all? { |key, value| restore.dig("env", key) == value }

abort "Production collection must receive the signed-observation key and direct target-health switch" unless
  collector &&
    collector.dig("with", "observation_hmac_key") == "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}" &&
    collector.dig("with", "observation_target_health") == "enabled"

abort "Light builder must receive the Observation V2 key for any future stage capture" unless
  light && light.dig("with", "observation_hmac_key") == "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}"

abort "Grouped production stages must receive their original observation environment" unless
  stage_run &&
    stage_run.dig("env", "PROXYRIFT_OBSERVATION_HMAC_KEY") == "${{ inputs.observation_hmac_key }}" &&
    stage_run.dig("env", "PROXYRIFT_OBSERVATION_TARGET_HEALTH") == "${{ inputs.observation_target_health }}" &&
    stage_run.dig("env", "PROXYRIFT_TMP_DIR") == "${{ inputs.tmp_dir }}" &&
    stage_action.dig("inputs", "observation_hmac_key", "default") == "" &&
    stage_action.dig("inputs", "observation_target_health", "default") == "" &&
    stage_action.dig("inputs", "tmp_dir", "default") == "/tmp/proxyrift"

abort "ML Intelligence V2 must run after production Light state persistence" unless
  evaluator && persist && steps.index(persist) < steps.index(evaluator) &&
    evaluator.fetch("run", "").include?("./target/release/ml_intelligence_v2") &&
    evaluator["continue-on-error"] == true &&
    evaluator.fetch("if", "").include?("always()")

finalize = YAML.load_file(".github/actions/finalize-update/action.yml")
finalize_steps = finalize.fetch("runs").fetch("steps")
summary_writer = finalize_steps.find { |step| step["name"] == "Write run summary" }
summary_source = File.read("scripts/update/write_run_summary.py", encoding: "UTF-8")

abort "Phase 4 summary must be consolidated into the always-run run overview" unless
  summary.nil? &&
    summary_writer &&
    summary_writer.fetch("if", "").include?("always()") &&
    summary_writer.fetch("run", "").include?("scripts/update/write_run_summary.py") &&
    summary_source.include?("<summary>ML Intelligence V2 · experimental shadow report</summary>") &&
    summary_source.include?("Shadow-only experiment; it does not affect production ranking or subscription publication.")

artifact_action = "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9"
observation_upload = finalize_steps.find { |step| step["name"] == "Upload signed Observation V2 history" }
report_upload = finalize_steps.find { |step| step["name"] == "Upload ML Intelligence V2 shadow report" }

abort "Observation archive must be optional, signed, and retained for seven days" unless
  observation_upload &&
    observation_upload["uses"] == artifact_action &&
    observation_upload.dig("with", "name") == "ProxyRift • Run #${{ github.run_number }} • 03 Observation V2 history • Attempt ${{ github.run_attempt }}" &&
    observation_upload.dig("with", "if-no-files-found") == "ignore" &&
    observation_upload.dig("with", "retention-days").to_s == "7" &&
    observation_upload.dig("with", "path").to_s.lines.map(&:strip).length == 2 &&
    observation_upload.dig("with", "path").to_s.lines.map(&:strip).any? { |path| path.start_with?("/tmp/proxyrift/observations-v2.jsonl.") && path.scan(/\[0-9a-f\]/).length == 16 } &&
    observation_upload.dig("with", "path").to_s.lines.map(&:strip).any? { |path| path.start_with?("/tmp/proxyrift/observations-v2.inventory.") && path.end_with?(".json") && path.scan(/\[0-9a-f\]/).length == 16 }

abort "Aggregate ML report must be archived with the same branch-local retention" unless
  report_upload &&
    report_upload["uses"] == artifact_action &&
    report_upload.dig("with", "name") == "ProxyRift • Run #${{ github.run_number }} • 04 ML Intelligence V2 shadow • Attempt ${{ github.run_attempt }}" &&
    report_upload.dig("with", "path") == "/tmp/proxyrift/ml-intelligence-v2-report.json" &&
    report_upload.dig("with", "if-no-files-found") == "ignore" &&
    report_upload.dig("with", "retention-days").to_s == "7"

main = File.read("src/main.rs", encoding: "UTF-8")
speed_model = File.read("src/speed_ranking.rs", encoding: "UTF-8")
validator = File.read("src/validator.rs", encoding: "UTF-8")
manifest = File.read("Cargo.toml", encoding: "UTF-8")
builder = File.read("scripts/update/build_rust_binaries.sh", encoding: "UTF-8")

abort "Native speed ranking must not link the legacy booster crate" if
  manifest.lines.any? { |line| line.match?(/^\s*lgbm\s*=/) }

abort "Main production entry point must use the native Rust speed-ranking model" unless
  main.include?("use proxyrift::speed_ranking::SpeedRankingScores;") &&
    main.include?("SpeedRankingScores::train_and_score(&speed_ranking_candidates)") &&
    main.include?(".score(config_b)") &&
    main.include?("SpeedRankingScores")

abort "Observation records must identify the native Rust speed model production baseline" unless
  main.include?('Some("proxyrift-ridge-speed-regression")') &&
    main.include?("speed_prior_score: if event.stage == ObservationStage::HttpHandshake") &&
    main.include?("speed_ranking.map(|scores| scores.trained())")

abort "HTTP observations must be persisted after the speed model has scored the production candidate set" unless
  main.include?("write_runtime_observations_with_speed_ranking(http_observation_events, Some(&speed_ranking))")

abort "Native speed model must collect, validate, and automatically promote from its training dataset" unless
  speed_model.include?('const DEFAULT_TRAINING_PATH: &str = "subscriptions/light-training.jsonl"') &&
    speed_model.include?("MIN_SPEED_HOLDOUT_CANDIDATES") &&
    speed_model.include?("fn evaluate_speed_regressor(") &&
    speed_model.include?("if accepted") &&
    speed_model.include?("regressor.is_some()")

abort "Target-health evidence must require two independent successful targets" unless
  validator.include?("pub struct TargetHealthEvidence") &&
    validator.include?("pub async fn inspect_target_health(targets: &[&str])") &&
    validator.include?("const MIN_INDEPENDENT_TARGETS: usize = 2;")

abort "Observation V2 serialization dependencies are missing" unless
  manifest.include?('serde = { version = "1", features = ["derive"] }') &&
    manifest.include?('serde_json = { version = "1", features = ["float_roundtrip"] }')

abort "ML Intelligence V2 binary must be built on the GitHub-hosted runner" unless
  builder.include?("cargo build --release --locked --bins") &&
    builder.include?("test -x ./target/release/ml_intelligence_v2")

puts "Phase 4 Observation V2 runtime wiring and native Rust speed model production ranking validated."

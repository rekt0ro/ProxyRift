#!/usr/bin/env ruby

require "yaml"

update = YAML.load_file(".github/workflows/update.yml")
collect = update.fetch("jobs").fetch("collect")
update_status = update.fetch("jobs").fetch("update-status")
steps = collect.fetch("steps")
restore_observations = steps.find do |step|
  step["name"] == "Restore prior signed Observation V2 history"
end
collect_transport = steps.find do |step|
  step["name"] == "Collect & transport-test configs"
end
build_light = steps.find do |step|
  step["name"] == "Build Light subscription"
end

observation_env = {
  "PROXYRIFT_OBSERVATION_HMAC_KEY" => "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}",
  "PROXYRIFT_TMP_DIR" => "/tmp/proxyrift"
}
expected_observation_steps = [
  "Restore prior signed Observation V2 history",
  "Collect & transport-test configs",
  "Build Light subscription"
].sort
actual_observation_steps = steps.select do |step|
  step.fetch("env", {}).key?("PROXYRIFT_OBSERVATION_HMAC_KEY")
end.map { |step| step["name"] }.sort

abort "Observation V2 HMAC key must be exposed to restore, transport collector and Light builder only" unless
  actual_observation_steps == expected_observation_steps
abort "Observation V2 restore must run before the first probe" unless
  restore_observations &&
    steps.index(restore_observations) < steps.index(collect_transport) &&
    restore_observations.fetch("run", "").include?("scripts/update/sync_observation_v2.py restore")
abort "Observation V2 restore must be restricted to the allowlisted main/test branches" unless
  restore_observations.dig("env", "GITHUB_REF_NAME") == "${{ github.ref_name }}"
abort "Observation V2 restore must use the GitHub token only for artifact reads" unless
  restore_observations.dig("env", "GH_TOKEN") == "${{ github.token }}" &&
    restore_observations.dig("env", "GITHUB_REPOSITORY") == "${{ github.repository }}" &&
    restore_observations.dig("env", "GITHUB_RUN_ID") == "${{ github.run_id }}" &&
    restore_observations.dig("env", "PROXYRIFT_OBSERVATION_HMAC_KEY") == "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}" &&
    restore_observations.dig("env", "PROXYRIFT_TMP_DIR") == "/tmp/proxyrift" &&
    restore_observations["continue-on-error"] == true
abort "Transport collector must run the expected binary" unless
  collect_transport &&
    collect_transport.fetch("run", "").include?("./target/release/ProxyRift")
abort "Observation V2 environment must be consistent across transport and Light stages" unless
  [collect_transport, build_light].all? do |step|
    step && observation_env.all? do |name, value|
      step.dig("env", name) == value
    end
  end
abort "Observation V2 key must not be sourced from the workflow token" if
  [collect_transport, build_light].any? do |step|
    step.dig("env", "PROXYRIFT_OBSERVATION_HMAC_KEY") == "${{ secrets.GITHUB_TOKEN }}"
  end

finalize = YAML.load_file(".github/actions/finalize-update/action.yml")
upload = finalize.fetch("runs").fetch("steps").find do |step|
  step["name"] == "Upload redacted Observation V2 records"
end

abort "Observation V2 artifact must use the pinned upload-artifact action" unless
  upload && upload["uses"] == "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9"
abort "Observation V2 artifact must include only the key-scoped JSONL record, not its lock file" unless
  upload.dig("with", "path") == "/tmp/proxyrift/observations-v2.jsonl." + "[0-9a-f]" * 16
abort "Observation V2 artifact must be optional when no HMAC key is provisioned" unless
  upload.dig("with", "if-no-files-found") == "ignore"
abort "Observation V2 artifact retention must stay bounded to seven days" unless
  upload.dig("with", "retention-days").to_s == "7"


observe = update.fetch("jobs").fetch("observe")
observe_steps = observe.fetch("steps")
observe_restore = observe_steps.find do |step|
  step["name"] == "Restore prior signed Observation V2 history"
end
observe_collector = observe_steps.find do |step|
  step["name"] == "Collect and transport-test configs"
end
observe_followup = observe_steps.find do |step|
  step["name"] == "Run delayed Stability follow-ups"
end
observe_light = observe_steps.find do |step|
  step["name"] == "Build Light validation measurements"
end
observe_evaluator = observe_steps.find do |step|
  step["name"] == "Evaluate ML Intelligence V2 in shadow mode"
end
dispatch_input = File.read(".github/workflows/update.yml", encoding: "UTF-8")
abort "All Update Configs modes must default to compact logs and allow an explicit verbose override" unless
  update.dig("env", "PROXYRIFT_LOG_MODE") == "${{ vars.PROXYRIFT_LOG_MODE == 'verbose' && 'verbose' || 'compact' }}" &&
    collect.dig("env", "PROXYRIFT_LOG_MODE").nil? &&
    observe.dig("env", "PROXYRIFT_LOG_MODE").nil?
build_script = File.read("scripts/update/build_rust_binaries.sh", encoding: "UTF-8")
prepare_action = YAML.load_file(".github/actions/prepare-update/action.yml")
observe_prepare = observe_steps.find { |step| step["name"] == "Prepare observation environment" }

abort "Observation-only mode must be an explicit, opt-in workflow_dispatch input" unless
  dispatch_input.include?("observation_only:") &&
    dispatch_input.include?("default: false") &&
    observe["if"] == "${{ inputs.observation_only == true && github.ref == 'refs/heads/test' }}"
abort "Normal collection, cache cleanup and final status must be skipped in observation-only mode" unless
  collect["if"] == "${{ inputs.observation_only != true }}" &&
    update.dig("jobs", "cleanup", "if") == "${{ always() && inputs.observation_only != true }}" &&
    update_status["if"] == "${{ always() && inputs.observation_only != true }}"
abort "Observation-only mode must not have repository write or status permissions" unless
  observe.dig("permissions", "contents") == "read" &&
    observe.dig("permissions", "actions") == "write" &&
    !observe.dig("permissions").key?("statuses")
abort "Observation-only mode must restore history, collect bases, run delayed Stability follow-ups, then build Light" unless
  observe_restore &&
    observe_collector &&
    observe_followup &&
    observe_light &&
    observe_restore.dig("env", "GITHUB_REF_NAME") == "${{ github.ref_name }}" &&
    observe_restore["continue-on-error"] == true &&
    observe_steps.index(observe_restore) < observe_steps.index(observe_collector) &&
    observe_steps.index(observe_collector) < observe_steps.index(observe_followup) &&
    observe_steps.index(observe_followup) < observe_steps.index(observe_light)
abort "Observation-only Stability follow-up must use an isolated logical run ID before Light stage persistence" unless
  File.read("src/bin/polish_light.rs", encoding: "UTF-8").match?(
    /append_observation_run_id_suffix\(\s*&observation_run_id\(started_at\),\s*"stability_followup",?\s*\)/m
  )
abort "Observation-only Stability follow-up must use the dedicated delayed CLI mode and candidate pool" unless
  observe_followup.fetch("run", "").include?("--stability-followup-only") &&
    observe_followup.fetch("run", "").include?("subscriptions/.light-candidates.txt") &&
    observe_followup.fetch("run", "").include?("--singbox") &&
    observe_followup.fetch("run", "").include?("--xray")
abort "Observation-only mode must use the signed Observation V2 key for collection, Stability follow-ups, Light validation and evaluation" unless
  [observe_restore, observe_collector, observe_followup, observe_light, observe_evaluator].all? do |step|
    step && step.dig("env", "PROXYRIFT_OBSERVATION_HMAC_KEY") == "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}"
  end
legacy_vantage_keys = %w[
  PROXYRIFT_OBSERVATION_VANTAGE_OPT_IN
  PROXYRIFT_OBSERVATION_COUNTRY
  PROXYRIFT_OBSERVATION_REGION
  PROXYRIFT_OBSERVATION_ASN
  PROXYRIFT_OBSERVATION_NETWORK_TYPE
  PROXYRIFT_OBSERVATION_PROBE_VERSION
]
all_update_steps = update.fetch("jobs").values.flat_map { |job| job.fetch("steps", []) }
abort "Update Configs must not accept self-declared country, region, ASN, ISP or network-type metadata" unless
  all_update_steps.none? do |step|
    legacy_vantage_keys.any? { |key| step.fetch("env", {}).key?(key) }
  end

observation_source = File.read("src/observation_v2.rs", encoding: "UTF-8")
abort "Observation V2 must not expose self-declared runner vantage environment inputs" unless
  legacy_vantage_keys.none? { |key| observation_source.include?(key) }

probe_vantage_callers = %w[src/main.rs src/bin/polish_light.rs].map do |path|
  File.read(path, encoding: "UTF-8")
end
abort "Observation entry points must not read self-declared probe-vantage environment metadata" if
  probe_vantage_callers.any? { |source| source.include?("ProbeVantage::from_env") }

runner_vantage = update.fetch("jobs").fetch("runner-vantage")
runner_vantage_steps = runner_vantage.fetch("steps")
runner_vantage_collector = File.read("scripts/update/collect_runner_vantage.py", encoding: "UTF-8")
abort "Runner placement collector must request the explicit workflow run attempt" unless
  runner_vantage_collector.include?("/actions/runs/{run_id}/attempts/{attempt}/jobs?per_page=100&page=1") &&
  runner_vantage_collector.include?("job.get(\"head_sha\")")

runner_vantage_capture = runner_vantage_steps.find do |step|
  step["name"] == "Collect runner placement metadata from the observation job log"
end
runner_vantage_upload = runner_vantage_steps.find do |step|
  step["name"] == "Upload runner placement evidence"
end
abort "Runner placement collector must be a best-effort sidecar" unless
  runner_vantage["continue-on-error"] == true

abort "Runner placement collection must run only after successful observation-only capture on test" unless
  runner_vantage["if"] == "${{ inputs.observation_only == true && github.ref == 'refs/heads/test' && needs.observe.result == 'success' }}" &&
  runner_vantage["needs"] == ["observe"] &&
  runner_vantage["runs-on"] == "ubuntu-latest"
abort "Runner placement collector must use read-only GitHub Actions and repository permissions" unless
  runner_vantage.dig("permissions", "actions") == "read" &&
  runner_vantage.dig("permissions", "contents") == "read" &&
  runner_vantage_capture &&
  runner_vantage_capture.fetch("run", "").include?("scripts/update/collect_runner_vantage.py") &&
  runner_vantage_capture.dig("env", "GH_TOKEN") == "${{ github.token }}" &&
  runner_vantage_capture.dig("env", "RUNNER_ENVIRONMENT") == "${{ runner.environment }}"
abort "Runner placement evidence must be stored only as a bounded GitHub Actions artifact" unless
  runner_vantage_upload &&
  runner_vantage_upload.dig("uses") == "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9" &&
  runner_vantage_upload.dig("with", "retention-days").to_s == "30" &&
  runner_vantage_upload.dig("with", "name") == "runner-vantage-${{ github.run_id }}-${{ github.run_attempt }}" &&
  !File.exist?("src/regional_intake.rs") &&
  !File.exist?("src/bin/regional_result_intake.rs") &&
  !File.read("src/lib.rs", encoding: "UTF-8").include?("pub mod regional_intake;")
abort "Independent transport target-health probes must be enabled only for observation-only capture" unless
  observe_collector.dig("env", "PROXYRIFT_OBSERVATION_TARGET_HEALTH") == "enabled" &&
    collect_transport.dig("env", "PROXYRIFT_OBSERVATION_TARGET_HEALTH").nil?
abort "Observation-only mode must not encode, prepare or publish subscriptions or persist Light state" if
  observe_steps.any? do |step|
    [step["name"], step["run"]].compact.any? do |value|
      value.include?("encode_subscriptions") ||
        value.include?("prepare_published_outputs.py") ||
        value.include?("publish_generated_changes.py") ||
        value.include?("publish_light_state.py")
    end
  end
abort "Observation-only mode must restore but not persist build caches" unless
  prepare_action.dig("inputs", "save_caches", "default") == "true" &&
    observe_prepare.dig("with", "save_caches") == "false" &&
    prepare_action.fetch("runs").fetch("steps").select { |step| step.dig("uses").to_s == "actions/cache/save@55cc8345863c7cc4c66a329aec7e433d2d1c52a9" }.all? do |step|
      step.fetch("if", "").include?("inputs.save_caches == 'true'")
    end
abort "Observation-only mode must require the ML Intelligence V2 CLI in the build" unless
  build_script.include?("test -x ./target/release/ml_intelligence_v2")
abort "Observation-only mode must archive the signed store and aggregate shadow report" unless
  observe_steps.any? { |step| step.dig("with", "name") == "observation-v2-${{ github.run_id }}-${{ github.run_attempt }}" } &&
    observe_steps.any? { |step| step.dig("with", "name") == "ml-intelligence-v2-${{ github.run_id }}-${{ github.run_attempt }}" } &&
    observe_steps.all? { |step| !step.dig("with", "name").to_s.start_with?("light-validation-report-") }

grouped_steps = [
  *update.fetch("jobs").values.flat_map { |job| job.fetch("steps", []) },
  *prepare_action.fetch("runs").fetch("steps"),
  *finalize.fetch("runs").fetch("steps")
]
ungrouped_steps = grouped_steps.select do |step|
  next false unless step.key?("run")

  command = step.fetch("run").to_s
  !command.start_with?("echo \"::group::") ||
    !command.include?("trap 'echo \"::endgroup::\"' EXIT")
end
abort "Every Update Configs shell step must have a collapsible output group" unless
  ungrouped_steps.empty?

puts "Observation V2 runtime wiring is valid."

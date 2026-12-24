#!/usr/bin/env ruby

require "yaml"

update = YAML.load_file(".github/workflows/update.yml")
jobs = update.fetch("jobs")
collect = jobs.fetch("collect")
cleanup = jobs.fetch("cleanup")
update_status = jobs.fetch("update-status")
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
persist_light_state = steps.find do |step|
  step["name"] == "Persist Light learning state"
end
evaluator = steps.find do |step|
  step["name"] == "Evaluate ML Intelligence V2 in shadow mode"
end
phase4_summary = steps.find do |step|
  step["name"] == "Add Phase 4 shadow status to run summary"
end

workflow_source = File.read(".github/workflows/update.yml", encoding: "UTF-8")
abort "Update Configs must not expose the observation-only dispatch mode" if
  workflow_source.include?("observation_only")
abort "Update Configs must have one normal collection path" if
  jobs.key?("observe") || jobs.key?("runner-vantage")

abort "Runner placement evidence must be a non-publishing test-only follow-up to normal collection" unless
  jobs.key?("runner-placement-evidence") &&
    jobs.fetch("runner-placement-evidence")["if"] == "${{ github.ref == 'refs/heads/test' && needs.collect.result == 'success' }}" &&
    jobs.fetch("runner-placement-evidence")["continue-on-error"] == true &&
    jobs.fetch("runner-placement-evidence")["needs"] == ["collect"] &&
    jobs.fetch("runner-placement-evidence").dig("permissions", "actions") == "read" &&
    jobs.fetch("runner-placement-evidence").dig("permissions", "contents") == "read"

runner_steps = jobs.fetch("runner-placement-evidence").fetch("steps")
runner_collector = runner_steps.find { |step| step["name"] == "Collect runner placement from the exact Update Configs job" }
runner_upload = runner_steps.find { |step| step["name"] == "Upload runner placement evidence" }
abort "Runner placement collection must bind the run, attempt, source SHA, branch, and GitHub-hosted environment" unless
  runner_collector &&
    runner_collector.fetch("run", "").include?("scripts/update/collect_runner_vantage.py") &&
    runner_collector.dig("env", "GITHUB_RUN_ID") == "${{ github.run_id }}" &&
    runner_collector.dig("env", "GITHUB_RUN_ATTEMPT") == "${{ github.run_attempt }}" &&
    runner_collector.dig("env", "GITHUB_SHA") == "${{ github.sha }}" &&
    runner_collector.dig("env", "GITHUB_REF_NAME") == "${{ github.ref_name }}" &&
    runner_collector.dig("env", "RUNNER_ENVIRONMENT") == "${{ runner.environment }}" &&
    runner_collector.dig("env", "GH_TOKEN") == "${{ github.token }}"

abort "Runner placement evidence must be uploaded with bounded retention" unless
  runner_upload &&
    runner_upload["uses"] == "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9" &&
    runner_upload.dig("with", "name") == "runner-vantage-${{ github.run_id }}-${{ github.run_attempt }}" &&
    runner_upload.dig("with", "path") == "/tmp/proxyrift/runner-vantage.json" &&
    runner_upload.dig("with", "if-no-files-found") == "error" &&
    runner_upload.dig("with", "retention-days").to_s == "30"

abort "Normal collection must not be gated by an observation-only input" if
  collect.key?("if")
abort "Cache cleanup and final status must always run after collection" unless
  cleanup["if"] == "${{ always() }}" &&
    update_status["if"] == "${{ always() }}"

abort "Update Configs must default to compact logs with an explicit verbose override" unless
  update.dig("env", "PROXYRIFT_LOG_MODE") == "${{ vars.PROXYRIFT_LOG_MODE == 'verbose' && 'verbose' || 'compact' }}" &&
    collect.dig("env", "PROXYRIFT_LOG_MODE").nil?

observation_env = {
  "PROXYRIFT_OBSERVATION_HMAC_KEY" => "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}",
  "PROXYRIFT_TMP_DIR" => "/tmp/proxyrift"
}
expected_observation_steps = [
  "Restore prior signed Observation V2 history",
  "Collect & transport-test configs",
  "Build Light subscription",
  "Run delayed Stability follow-ups",
  "Evaluate ML Intelligence V2 in shadow mode"
].sort
actual_observation_steps = steps.select do |step|
  step.fetch("env", {}).key?("PROXYRIFT_OBSERVATION_HMAC_KEY")
end.map { |step| step["name"] }.sort

abort "Observation V2 HMAC key must be exposed only to restore, collection, Light builder and ML evaluator" unless
  actual_observation_steps == expected_observation_steps
abort "Observation V2 restore must run before the first probe" unless
  restore_observations &&
    steps.index(restore_observations) < steps.index(collect_transport) &&
    restore_observations.fetch("run", "").include?("scripts/update/sync_observation_v2.py restore")
abort "Observation V2 restore must use the allowlisted branch and scoped artifact context" unless
  restore_observations.dig("env", "GITHUB_REF_NAME") == "${{ github.ref_name }}" &&
    restore_observations.dig("env", "GH_TOKEN") == "${{ github.token }}" &&
    restore_observations.dig("env", "GITHUB_REPOSITORY") == "${{ github.repository }}" &&
    restore_observations.dig("env", "GITHUB_RUN_ID") == "${{ github.run_id }}" &&
    restore_observations.dig("env", "PROXYRIFT_OBSERVATION_HMAC_KEY") == "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}" &&
    restore_observations.dig("env", "PROXYRIFT_TMP_DIR") == "/tmp/proxyrift" &&
    restore_observations["continue-on-error"] == true
abort "Production collector must receive the signed-observation key and independent target-health switch" unless
  collect_transport &&
    collect_transport.fetch("run", "").include?("./target/release/ProxyRift") &&
    collect_transport.dig("env", "PROXYRIFT_OBSERVATION_HMAC_KEY") == "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}" &&
    collect_transport.dig("env", "PROXYRIFT_OBSERVATION_TARGET_HEALTH") == "enabled" &&
    collect_transport.dig("env", "PROXYRIFT_TMP_DIR") == "/tmp/proxyrift"
stability_followup = steps.find do |step|
  step["name"] == "Run delayed Stability follow-ups"
end
abort "Delayed Stability follow-up must run after transport collection and before Light validation" unless
  stability_followup &&
    steps.index(collect_transport) < steps.index(stability_followup) &&
    steps.index(stability_followup) < steps.index(build_light) &&
    stability_followup["continue-on-error"] == true &&
    stability_followup.fetch("run", "").include?("--stability-followup-only") &&
    stability_followup.fetch("run", "").include?("subscriptions/.light-candidates.txt") &&
    stability_followup.fetch("run", "").include?("--singbox") &&
    stability_followup.fetch("run", "").include?("--xray") &&
    stability_followup.dig("env", "PROXYRIFT_OBSERVATION_HMAC_KEY") == "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}"
abort "Delayed Stability follow-up must use an isolated logical run ID" unless
  File.read("src/bin/polish_light.rs", encoding: "UTF-8").match?(
    /append_observation_run_id_suffix\(\s*&observation_run_id\(started_at\),\s*"stability_followup",?\s*\)/m
  )

abort "Light builder must receive the Observation V2 key for stage capture" unless
  build_light &&
    build_light.dig("env", "PROXYRIFT_OBSERVATION_HMAC_KEY") == "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}" &&
    build_light.dig("env", "PROXYRIFT_TMP_DIR") == "/tmp/proxyrift"
abort "Observation V2 key must not be sourced from the workflow token" if
  [collect_transport, build_light].any? do |step|
    step.dig("env", "PROXYRIFT_OBSERVATION_HMAC_KEY") == "${{ secrets.GITHUB_TOKEN }}"
  end

abort "ML Intelligence V2 must run after Light state persistence in the normal update workflow" unless
  evaluator &&
    persist_light_state &&
    steps.index(persist_light_state) < steps.index(evaluator) &&
    evaluator.fetch("run", "").include?("./target/release/ml_intelligence_v2") &&
    evaluator.dig("env", "PROXYRIFT_OBSERVATION_HMAC_KEY") == "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}" &&
    evaluator.dig("env", "PROXYRIFT_TMP_DIR") == "/tmp/proxyrift" &&
    evaluator["continue-on-error"] == true &&
    evaluator.fetch("if", "").include?("always()") &&
    evaluator.fetch("if", "").include?("steps.prepare.outcome == 'success'")
finalize = YAML.load_file(".github/actions/finalize-update/action.yml")
finalize_steps = finalize.fetch("runs").fetch("steps")
summary_writer = finalize_steps.find { |step| step["name"] == "Write run summary" }
summary_source = File.read("scripts/update/write_run_summary.py", encoding: "UTF-8")

abort "Phase 4 summary must be consolidated into the always-run run overview" unless
  phase4_summary.nil? &&
    summary_writer &&
    summary_writer.fetch("if", "").include?("always()") &&
    summary_writer.fetch("run", "").include?("scripts/update/write_run_summary.py") &&
    summary_source.include?("<summary>ML Intelligence V2 · experimental shadow report</summary>") &&
    summary_source.include?("Shadow-only experiment; it does not affect production ranking or subscription publication.")

artifact_action = "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9"
observation_upload = finalize_steps.find do |step|
  step["name"] == "Upload redacted Observation V2 records"
end
report_upload = finalize_steps.find do |step|
  step["name"] == "Upload ML Intelligence V2 shadow report"
end

abort "Observation archive must remain signed, optional and retained for seven days" unless
  observation_upload &&
    observation_upload["uses"] == artifact_action &&
    observation_upload.dig("with", "name") == "ProxyRift • Run #${{ github.run_number }} • 03 Observation V2 history • Attempt ${{ github.run_attempt }}" &&
    observation_upload.dig("with", "if-no-files-found") == "ignore" &&
    observation_upload.dig("with", "retention-days").to_s == "7" &&
    observation_upload.dig("with", "path").to_s.scan(/\[0-9a-f\]/).length == 16

abort "Aggregate ML report must be archived with the same branch-local retention" unless
  report_upload &&
    report_upload["uses"] == artifact_action &&
    report_upload.dig("with", "name") == "ProxyRift • Run #${{ github.run_number }} • 04 ML Intelligence V2 shadow • Attempt ${{ github.run_attempt }}" &&
    report_upload.dig("with", "path") == "/tmp/proxyrift/ml-intelligence-v2-report.json" &&
    report_upload.dig("with", "if-no-files-found") == "ignore" &&
    report_upload.dig("with", "retention-days").to_s == "7"

builder = File.read("scripts/update/build_rust_binaries.sh", encoding: "UTF-8")
abort "ML Intelligence V2 binary must be built on the GitHub-hosted runner" unless
  builder.include?("test -x ./target/release/ml_intelligence_v2")

legacy_vantage_keys = %w[
  PROXYRIFT_OBSERVATION_VANTAGE_OPT_IN
  PROXYRIFT_OBSERVATION_COUNTRY
  PROXYRIFT_OBSERVATION_REGION
  PROXYRIFT_OBSERVATION_ASN
  PROXYRIFT_OBSERVATION_NETWORK_TYPE
  PROXYRIFT_OBSERVATION_PROBE_VERSION
]
all_update_steps = jobs.values.flat_map { |job| job.fetch("steps", []) }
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

prepare_action = YAML.load_file(".github/actions/prepare-update/action.yml")
grouped_steps = [
  *jobs.values.flat_map { |job| job.fetch("steps", []) },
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

puts "Observation V2 and ML runtime wiring are valid in the normal Update Configs workflow."

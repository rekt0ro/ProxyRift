#!/usr/bin/env ruby

require "yaml"

update = YAML.load_file(".github/workflows/update.yml")
collect = update.fetch("jobs").fetch("collect")
steps = collect.fetch("steps")
collect_transport = steps.find do |step|
  step["name"] == "Collect & transport-test configs"
end
build_light = steps.find do |step|
  step["name"] == "Build Light subscription"
end

observation_env = {
  "PROXYRIFT_OBSERVATION_HMAC_KEY" => "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}",
  "PROXYRIFT_TMP_DIR" => "/tmp/proxyrift",
  "PROXYRIFT_OBSERVATION_VANTAGE_OPT_IN" => "${{ vars.PROXYRIFT_OBSERVATION_VANTAGE_OPT_IN }}",
  "PROXYRIFT_OBSERVATION_COUNTRY" => "${{ vars.PROXYRIFT_OBSERVATION_COUNTRY }}",
  "PROXYRIFT_OBSERVATION_REGION" => "${{ vars.PROXYRIFT_OBSERVATION_REGION }}",
  "PROXYRIFT_OBSERVATION_ASN" => "${{ vars.PROXYRIFT_OBSERVATION_ASN }}",
  "PROXYRIFT_OBSERVATION_NETWORK_TYPE" => "${{ vars.PROXYRIFT_OBSERVATION_NETWORK_TYPE }}",
  "PROXYRIFT_OBSERVATION_PROBE_VERSION" => "${{ vars.PROXYRIFT_OBSERVATION_PROBE_VERSION }}"
}
expected_observation_steps = [
  "Collect & transport-test configs",
  "Build Light subscription"
].sort
actual_observation_steps = steps.select do |step|
  step.fetch("env", {}).key?("PROXYRIFT_OBSERVATION_HMAC_KEY")
end.map { |step| step["name"] }.sort

abort "Observation V2 HMAC key must be exposed to the transport collector and Light builder only" unless
  actual_observation_steps == expected_observation_steps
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
  upload && upload["uses"] == "actions/upload-artifact@v7.0.2"
abort "Observation V2 artifact must include only the key-scoped JSONL record, not its lock file" unless
  upload.dig("with", "path") == "/tmp/proxyrift/observations-v2.jsonl." + "[0-9a-f]" * 16
abort "Observation V2 artifact must be optional when no HMAC key is provisioned" unless
  upload.dig("with", "if-no-files-found") == "ignore"
abort "Observation V2 artifact retention must stay bounded to seven days" unless
  upload.dig("with", "retention-days").to_s == "7"

puts "Observation V2 runtime wiring is valid."

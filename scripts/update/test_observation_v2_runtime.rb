#!/usr/bin/env ruby

require "yaml"

update = YAML.load_file(".github/workflows/update.yml")
collect = update.fetch("jobs").fetch("collect")
build_light = collect.fetch("steps").find do |step|
  step["name"] == "Build Light subscription"
end

abort "Observation V2 HMAC key must be exposed only to the Light build step" unless
  build_light &&
    build_light.dig("env", "PROXYRIFT_OBSERVATION_HMAC_KEY") ==
      "${{ secrets.PROXYRIFT_OBSERVATION_HMAC_KEY }}" &&
    build_light.dig("env", "PROXYRIFT_TMP_DIR") == "/tmp/proxyrift" &&
    {
      "PROXYRIFT_OBSERVATION_VANTAGE_OPT_IN" => "${{ vars.PROXYRIFT_OBSERVATION_VANTAGE_OPT_IN }}",
      "PROXYRIFT_OBSERVATION_COUNTRY" => "${{ vars.PROXYRIFT_OBSERVATION_COUNTRY }}",
      "PROXYRIFT_OBSERVATION_REGION" => "${{ vars.PROXYRIFT_OBSERVATION_REGION }}",
      "PROXYRIFT_OBSERVATION_ASN" => "${{ vars.PROXYRIFT_OBSERVATION_ASN }}",
      "PROXYRIFT_OBSERVATION_NETWORK_TYPE" => "${{ vars.PROXYRIFT_OBSERVATION_NETWORK_TYPE }}",
      "PROXYRIFT_OBSERVATION_PROBE_VERSION" => "${{ vars.PROXYRIFT_OBSERVATION_PROBE_VERSION }}"
    }.all? do |name, value|
      build_light.dig("env", name) == value
    end

abort "Observation V2 key must not be sourced from the workflow token" if
  build_light.fetch("env").any? do |name, value|
    name == "PROXYRIFT_OBSERVATION_HMAC_KEY" && value == "${{ secrets.GITHUB_TOKEN }}"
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

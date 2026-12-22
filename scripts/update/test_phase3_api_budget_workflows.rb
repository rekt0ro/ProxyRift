require "yaml"

api_group = "proxyrift-github-core-api"
validate = YAML.load_file(".github/workflows/validate.yml")
e2e = YAML.load_file(".github/workflows/phase3-usable-yield-benchmark.yml")
update = YAML.load_file(".github/workflows/update.yml")

validation = validate.dig("jobs", "validate")
discovery = validate.dig("jobs", "phase3-source-discovery-benchmark")
usable_yield = e2e.dig("jobs", "benchmark")
collect = update.dig("jobs", "collect")

[validation, discovery, usable_yield, collect].each do |job|
  abort "Every live discovery workflow must share the same Core API concurrency group" unless
    job.dig("concurrency", "group") == api_group &&
      job.dig("concurrency", "cancel-in-progress") == false
end

abort "The discovery benchmark must wait for successful CI validation" unless
  discovery["needs"] == "validate"

discovery_guard = discovery.fetch("if", "").to_s
abort "Five-round discovery benchmark must require its explicit opt-in marker on test" unless
  discovery_guard.include?("github.ref == 'refs/heads/test'") &&
    discovery_guard.include?("github.event_name == 'workflow_dispatch'") &&
    discovery_guard.include?("[phase3-discovery-benchmark]")

validate_steps = discovery.fetch("steps")
e2e_steps = usable_yield.fetch("steps")
validate_preflight = validate_steps.find { |step| step["name"] == "Preflight GitHub Core API budget" }
e2e_preflight = e2e_steps.find { |step| step["name"] == "Preflight GitHub Core API budget" }

abort "Five-round discovery benchmark must reserve the full multi-round Core API budget" unless
  validate_preflight &&
    validate_preflight.dig("env", "PROXYRIFT_GITHUB_CORE_REQUIRED") == "2000" &&
    validate_preflight.dig("run") == "python3 scripts/update/check_github_core_api_budget.py"

abort "End-to-end benchmark must reserve a complete discovery-run Core API budget" unless
  e2e_preflight &&
    e2e_preflight.dig("env", "PROXYRIFT_GITHUB_CORE_REQUIRED") == "1400" &&
    e2e_preflight.dig("run") == "python3 scripts/update/check_github_core_api_budget.py"

[
  "Install native LightGBM runtime",
  "Build source discovery binary",
  "Run five discovery rounds without publishing",
].each do |name|
  step = validate_steps.find { |item| item["name"] == name }
  condition = step&.fetch("if", nil)
  unless condition.to_s.strip == "steps.core-api-budget.outputs.allowed == 'true'"
    abort "Five-round benchmark step #{name.inspect} must be gated by the Core API preflight; found #{condition.inspect}"
  end
end

[
  "Prepare validation environment",
  "Create isolated benchmark worktree",
  "Discover subscription sources",
  "Collect and transport-test configs",
  "Run Light validation through 9 MiB sustained stream",
  "Write aggregate-only benchmark report",
].each do |name|
  step = e2e_steps.find { |item| item["name"] == name }
  condition = step&.fetch("if", nil)
  unless condition.to_s.strip == "steps.core-api-budget.outputs.allowed == 'true'"
    abort "End-to-end benchmark step #{name.inspect} must be gated by the Core API preflight; found #{condition.inspect}"
  end
end

report_step = e2e_steps.find { |step| step["name"] == "Write aggregate-only benchmark report" }
report_run = report_step&.fetch("run", "")
abort "E2E aggregate report must receive the discovery and collection logs" unless
  report_run.include?("phase3-discovery.log") &&
    report_run.include?("phase3-collection.log") &&
    report_run.include?("parse_source_lifecycle_metrics")

puts "Phase 3 benchmarks reserve Core API headroom, serialize quota-heavy jobs, and export source lifecycle metrics."


production_state_step_name = "Fetch and validate production source state"
[["discovery", validate_steps], ["usable-yield", e2e_steps]].each do |benchmark_name, steps|
  step = steps.find { |item| item["name"] == production_state_step_name }
  run = step&.fetch("run", "").to_s
  abort "#{benchmark_name} benchmark must fetch the latest main snapshot read-only" unless
    step && step["id"] == "production-state" &&
      step["if"].to_s.strip == "steps.core-api-budget.outputs.allowed == 'true'" &&
      run.include?("git fetch --no-tags --depth=1 origin main") &&
      run.include?("git archive") &&
      run.include?("validate_phase3_production_state.py") &&
      run.include?("--output \"$GITHUB_OUTPUT\"")
end

e2e_seed = e2e_steps.find { |item| item["name"] == "Create isolated benchmark worktree" }&.fetch("run", "").to_s
abort "End-to-end benchmark must seed its scratch subscriptions from production main" unless
  e2e_seed.include?('rm -rf "$scratch_dir/subscriptions"') &&
    e2e_seed.include?('cp -a "$PHASE3_PRODUCTION_STATE_DIR/subscriptions" "$scratch_dir/subscriptions"') &&
    e2e_seed.include?('rm -f "$scratch_dir/sources.txt"')

discovery_run = validate_steps.find { |item| item["name"] == "Run five discovery rounds without publishing" }&.fetch("run", "").to_s
abort "Discovery benchmark must seed the production registry and stale-source probes, not test-branch state" unless
  discovery_run.include?('cp "$PHASE3_PRODUCTION_STATE_DIR/subscriptions/source-registry.json" subscriptions/source-registry.json') &&
    discovery_run.include?('subscriptions/.stale-source-probes.txt') &&
    discovery_run.include?("rm -f sources.txt") &&
    discovery_run.include?("trap restore_generated_files EXIT")

abort "Discovery benchmark summary must record production snapshot provenance" unless
  discovery_run.include?('"production_state": production_state') &&
    discovery_run.include?("steps.production-state.outputs.commit_sha")

abort "E2E benchmark summary must record production snapshot provenance" unless
  report_run.include?('"production_state": production_state') &&
    report_run.include?("steps.production-state.outputs.commit_sha")

abort "Both benchmark workflows must retain read-only repository permissions" unless
  validate["permissions"] == {"contents" => "read"} &&
    e2e["permissions"] == {"contents" => "read"}

puts "Phase 3 benchmarks now use a fresh, validated, read-only production-main registry snapshot and record its provenance."

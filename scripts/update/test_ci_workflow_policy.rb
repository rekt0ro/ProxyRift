#!/usr/bin/env ruby

require "yaml"

workflow_paths = Dir.glob(".github/workflows/*.yml").sort
abort "Workflow inventory is empty" if workflow_paths.empty?
workflows = workflow_paths.to_h { |path| [path, YAML.load_file(path)] }

workflow_paths.each do |path|
  workflow = workflows.fetch(path)
  permissions = workflow["permissions"]
  abort "#{path} must declare workflow permissions" unless permissions.is_a?(Hash) && !permissions.empty?
  jobs = workflow["jobs"]
  abort "#{path} must declare jobs" unless jobs.is_a?(Hash) && !jobs.empty?
  jobs.each do |job_name, job|
    timeout = job["timeout-minutes"]
    abort "#{path} job #{job_name} must have an explicit positive timeout" unless timeout.is_a?(Integer) && timeout.positive?
  end
end

action_paths = Dir.glob(".github/actions/**/*.yml")
(workflow_paths + action_paths).each do |path|
  YAML.load_file(path).fetch("jobs", {}).each_value do |job|
    (job["steps"] || []).each do |step|
      reference = step["uses"].to_s
      next if reference.empty? || reference.start_with?("./")
      abort "#{path} contains an action not pinned to a full commit SHA: #{reference}" unless reference.match?(/\A[^@\s]+@[0-9a-f]{40}\z/)
    end
  end
  YAML.load_file(path).fetch("runs", {}).fetch("steps", []).each do |step|
    reference = step["uses"].to_s
    next if reference.empty? || reference.start_with?("./")
    abort "#{path} contains an action not pinned to a full commit SHA: #{reference}" unless reference.match?(/\A[^@\s]+@[0-9a-f]{40}\z/)
  end
end

ci_path = ".github/workflows/validate.yml"
ci = workflows.fetch(ci_path)
ci_triggers = ci["on"] || ci[true]
dependency_review = ci.dig("jobs", "dependency-review")
abort "CI must run Dependency Review for pull requests" unless
  ci_triggers && ci_triggers.key?("pull_request") &&
    dependency_review && dependency_review["if"] == "github.event_name == 'pull_request'" &&
    dependency_review["timeout-minutes"] == 10 &&
    dependency_review.dig("permissions", "contents") == "read" &&
    dependency_review.fetch("steps").any? { |step| step["uses"] == "actions/dependency-review-action@bbc44d14a204704ccc493733616cd1e93a0321ec" && step.dig("with", "comment-summary-in-pr") == "never" }

ci_steps = ci.dig("jobs", "validate", "steps")
step_index = ->(name) { ci_steps.index { |step| step["name"] == name } }
restore_names = [
  "Restore Rust toolchain cache",
  "Restore Rust registry cache",
  "Restore Rust build cache",
  "Restore Xray binary cache",
  "Restore sing-box binary cache",
  "Restore Mihomo binary cache"
]
abort "CI must restore reusable caches before setting up Rust" unless
  restore_names.all? { |name| step_index.call(name) && step_index.call(name) < step_index.call("Set up Rust") }
abort "CI must install the pinned toolchain before the Rust setup action" unless
  step_index.call("Install pinned Rust toolchain") < step_index.call("Set up Rust")
abort "CI must disable the duplicate Rust action cache" unless
  ci_steps.find { |step| step["name"] == "Set up Rust" }.dig("with", "cache") == false
abort "CI must use the shared Rust toolchain cache key" unless
  ci_steps.find { |step| step["name"] == "Restore Rust toolchain cache" }.dig("with", "key") == "${{ steps.cache-keys.outputs.rust-toolchain }}"
abort "CI must use the shared Cargo registry/build cache keys" unless
  ci_steps.find { |step| step["name"] == "Restore Rust registry cache" }.dig("with", "key") == "${{ steps.cache-keys.outputs.registry }}" &&
    ci_steps.find { |step| step["name"] == "Restore Rust build cache" }.dig("with", "key") == "${{ steps.cache-keys.outputs.build }}" &&
    ci_steps.find { |step| step["name"] == "Save Rust registry cache" }.dig("with", "key") == "${{ steps.cache-keys.outputs.registry }}" &&
    ci_steps.find { |step| step["name"] == "Save Rust build cache" }.dig("with", "key") == "${{ steps.cache-keys.outputs.build }}"
abort "CI must save the Rust toolchain after verifying it" unless
  step_index.call("Save Rust toolchain cache") > step_index.call("Record Rust version")
abort "CI must restore and save all pinned validation core caches" unless
  %w[xray-cache-restore singbox-cache-restore mihomo-cache-restore].all? { |id| ci_steps.any? { |step| step["id"] == id } } &&
    ["Save Xray binary cache", "Save sing-box binary cache", "Save Mihomo binary cache"].all? { |name| step_index.call(name) > step_index.call("Install pinned validation cores") }

prepare = YAML.load_file(".github/actions/prepare-update/action.yml")
prepare_steps = prepare.dig("runs", "steps")
toolchain_restore_index = prepare_steps.index { |step| step["name"] == "Restore Rust toolchain cache" }
key_index = prepare_steps.index { |step| step["name"] == "Compute cache keys" }
abort "Update Configs must compute the shared cache key before restoring Rust" unless
  key_index && toolchain_restore_index && key_index < toolchain_restore_index &&
    prepare_steps[toolchain_restore_index].dig("with", "key") == "${{ steps.keys.outputs.rust-toolchain }}"
abort "Update Configs must derive Rust cache keys from the pinned toolchain file" unless
  prepare_steps.find { |step| step["name"] == "Compute cache keys" }.dig("env", "RUST_VERSION") == "${{ steps.rust-toolchain.outputs.version }}"

dependabot_path = ".github/workflows/dependabot-auto-merge.yml"
dependabot = workflows.fetch(dependabot_path)
triggers = dependabot["on"] || dependabot[true]
workflow_run = triggers&.fetch("workflow_run")
merge_job = dependabot.dig("jobs", "merge")
merge_step = merge_job.fetch("steps").find { |step| step["name"] == "Merge ready automated dependency and core-pin updates" }
merge_script = merge_step&.fetch("run", "")
abort "ProxyRift Dependabot auto-merge exception must remain enabled and CI-gated" unless
  workflow_run && workflow_run["workflows"] == ["CI"] && workflow_run["types"] == ["completed"] &&
    workflow_run["branches"].include?("dependabot/rust-toolchain/**") &&
    dependabot.dig("permissions") == { "contents" => "read" } &&
    merge_job["timeout-minutes"] == 20 &&
    merge_job["permissions"] == { "actions" => "read", "checks" => "read", "contents" => "write", "pull-requests" => "write" } &&
    merge_script.include?("bash scripts/update/verify_dependabot_auto_merge_checks.sh") &&
    !merge_script.include?("2>/dev/null") && !merge_script.include?("|| true")
abort "Rust toolchain auto-merge must only permit rust-toolchain.toml" unless
  merge_script.include?("dependabot/rust-toolchain/*)") && merge_script.include?("rust-toolchain.toml)")
core_pin_workflow = workflows.fetch(".github/workflows/update-core-pins.yml")
core_pin_steps = core_pin_workflow.dig("jobs", "update-pins", "steps")
legacy_replacement = core_pin_steps.find { |step| step["name"] == "Replace legacy bot-authored core-pin PR" }
abort "Legacy core-pin PR cleanup must retain its Rust toolchain allowlist" unless
  legacy_replacement && legacy_replacement.fetch("run", "").include?(".python-version|.ruby-version|rust-toolchain.toml")

dependabot_config = YAML.load_file(".github/dependabot.yml")
ecosystems = dependabot_config.fetch("updates").map { |entry| entry.fetch("package-ecosystem") }
abort "Dependabot must update Cargo dependencies and Rust toolchains" unless
  ecosystems.include?("cargo") && ecosystems.include?("rust-toolchain")
updater = File.read("scripts/update/update_core_pins.py", encoding: "UTF-8")
abort "Custom updater must preserve nested composite-action pin updates" unless
  updater.include?('ROOT.glob(".github/actions/**/action.yml")') && updater.include?('ROOT.glob(".github/actions/**/action.yaml")')
abort "Rust toolchain must have a single Dependabot owner" if
  updater.include?("resolve_stable_rust") || updater.include?("replace_rust_channel") || updater.include?("rust-toolchain.toml")
abort "Obsolete custom Rust toolchain resolver files must be deleted" if
  File.exist?("scripts/update/resolve_stable_rust.py") || File.exist?("scripts/update/test_resolve_stable_rust.py")

merge_workflows = workflow_paths.select { |path| File.read(path, encoding: "UTF-8").include?("gh pr merge") }
abort "Only the Dependabot exception workflow may auto-merge PRs" unless merge_workflows == [dependabot_path]

puts "CI permissions, timeouts, shared caches, toolchain ownership, and Dependabot auto-merge policy are valid."

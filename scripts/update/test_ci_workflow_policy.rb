#!/usr/bin/env ruby

require "yaml"

workflow_paths = Dir.glob(".github/workflows/*.yml").sort
action_paths = Dir.glob(".github/actions/**/*.yml").sort
abort "Workflow inventory is empty" if workflow_paths.empty?
abort "Composite action inventory is empty" if action_paths.empty?
workflows = workflow_paths.to_h { |path| [path, YAML.load_file(path)] }
actions = action_paths.to_h { |path| [path, YAML.load_file(path)] }

checkout_documents = workflows.merge(actions)
checkout_steps = checkout_documents.flat_map do |path, document|
  job_steps = document.fetch("jobs", {}).values.flat_map { |job| job["steps"] || [] }
  action_steps = document.fetch("runs", {}).fetch("steps", [])
  (job_steps + action_steps).select { |step| step["uses"].to_s.start_with?("actions/checkout@") }.map { |step| [path, step] }
end
checkout_steps.each do |path, step|
  abort "#{path} checkout must set the initial branch to main" unless
    step.dig("env", "GIT_CONFIG_COUNT") == "1" &&
      step.dig("env", "GIT_CONFIG_KEY_0") == "init.defaultBranch" &&
      step.dig("env", "GIT_CONFIG_VALUE_0") == "main"
end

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

(workflow_paths + action_paths).each do |path|
  document = YAML.load_file(path)
  steps = document.fetch("jobs", {}).values.flat_map { |job| job["steps"] || [] }
  steps += document.fetch("runs", {}).fetch("steps", [])
  steps.each do |step|
    reference = step["uses"].to_s
    next if reference.empty? || reference.start_with?("./")
    abort "#{path} contains an action not pinned to a full commit SHA: #{reference}" unless reference.match?(/\A[^@\s]+@[0-9a-f]{40}\z/)
  end
end

ci = workflows.fetch(".github/workflows/validate.yml")
ci_triggers = ci["on"] || ci[true]
dependency_review = ci.dig("jobs", "dependency-review")
abort "CI must run Dependency Review for pull requests" unless
  ci_triggers && ci_triggers.key?("pull_request") && dependency_review &&
    dependency_review["if"] == "github.event_name == 'pull_request'" &&
    dependency_review["timeout-minutes"] == 10 &&
    dependency_review.dig("permissions", "contents") == "read" &&
    dependency_review.fetch("steps").any? { |step| step["uses"] == "actions/dependency-review-action@bbc44d14a204704ccc493733616cd1e93a0321ec" && step.dig("with", "comment-summary-in-pr") == "never" }

ci_steps = ci.dig("jobs", "validate", "steps")
ci_names = ci_steps.map { |step| step["name"] }
abort "CI must keep its expandable top-level step tree compact" unless ci_steps.length <= 12
expected_ci_steps = %w[Checkout Set\ up\ Python Set\ up\ Ruby Validate\ Python\ and\ Ruby Prepare\ validation Audit\ dependencies Validate\ source\ and\ policy Install\ validation\ cores Validate\ exported\ configurations Run\ regression\ and\ Rust\ checks Save\ Cargo\ caches]
abort "CI must retain each logical validation stage exactly once" unless ci_names == expected_ci_steps

prepare_validation_step = ci_steps.find { |step| step["name"] == "Prepare validation" }
audit_step = ci_steps.find { |step| step["name"] == "Audit dependencies" }
install_cores_step = ci_steps.find { |step| step["name"] == "Install validation cores" }
save_cargo_step = ci_steps.find { |step| step["name"] == "Save Cargo caches" }
abort "CI must use the dedicated validation preparation action" unless
  prepare_validation_step && prepare_validation_step["uses"] == "./.github/actions/prepare-validation" &&
    prepare_validation_step.dig("with", "lock_hash") == "${{ hashFiles('Cargo.lock') }}" &&
    prepare_validation_step.dig("with", "source_hash") == "${{ hashFiles('Cargo.toml', 'Cargo.lock', 'build.rs', '**/*.rs') }}"
abort "Dependency auditing must remain an explicit logical stage with its pinned cache behavior" unless
  audit_step && audit_step["uses"] == "./.github/actions/prepare-cargo-audit" &&
    audit_step.dig("with", "rust_version") == "${{ steps.prepare-validation.outputs.rust_version }}" &&
    audit_step.dig("with", "github_token") == "${{ github.token }}"
abort "Validation core installers must remain in their grouped action" unless install_cores_step && install_cores_step["uses"] == "./.github/actions/install-validation-cores"
abort "Cargo caches must be saved after validation" unless
  save_cargo_step && save_cargo_step["uses"] == "./.github/actions/save-validation-caches" &&
    ci_steps.index(save_cargo_step) > ci_steps.index(ci_steps.find { |step| step["name"] == "Run regression and Rust checks" })

prepare_validation = actions.fetch(".github/actions/prepare-validation/action.yml")
prepare_steps = prepare_validation.dig("runs", "steps")
key_step = prepare_steps.find { |step| step["name"] == "Resolve pins and cache keys" }
toolchain_restore = prepare_steps.find { |step| step["name"] == "Restore Rust toolchain cache" }
toolchain_install = prepare_steps.find { |step| step["name"] == "Install pinned Rust toolchain" }
rust_setup = prepare_steps.find { |step| step["name"] == "Set up Rust" }
rust_verify = prepare_steps.find { |step| step["name"] == "Verify Rust version" }
toolchain_save = prepare_steps.find { |step| step["name"] == "Save Rust toolchain cache" }
core_pin_env = %w[XRAY_VERSION XRAY_SHA256 XRAY_ASSET SINGBOX_VERSION SINGBOX_SHA256 SINGBOX_ASSET MIHOMO_VERSION MIHOMO_SHA256 MIHOMO_ASSET]
abort "Validation must compute core cache keys using repository-pinned core versions" unless
  key_step && key_step["run"].include?('ruby scripts/update/load_validation_core_pins.rb > "$pins_file"') &&
    key_step["run"].include?('RUST_VERSION="$version" bash scripts/update/compute_cache_keys.sh')
abort "Validation must export every verified core pin for subsequent installer steps" unless
  key_step["run"].include?('cat "$pins_file" >> "$GITHUB_ENV"') &&
    key_step["run"].include?('export "$name=$value"') &&
    core_pin_env.all? { |name| key_step["run"].include?(name) }
abort "Validation must restore and install the pinned Rust toolchain from its exact cache key" unless
  toolchain_restore && toolchain_restore.dig("with", "key") == "${{ steps.keys.outputs.rust-toolchain }}" &&
    toolchain_install && toolchain_install["if"] == "steps.rust-toolchain-cache.outputs.cache-hit != 'true'"
abort "Rust setup must not create a duplicate internal Cargo cache" unless rust_setup && rust_setup.dig("with", "cache") == false
abort "Rust toolchain cache must be saved after version verification" unless
  rust_verify && toolchain_save && prepare_steps.index(rust_verify) < prepare_steps.index(toolchain_save) &&
    toolchain_save["if"] == "steps.rust-toolchain-cache.outputs.cache-hit != 'true'"
abort "Validation preparation must preserve all cache restores" unless
  %w[registry-cache build-cache legacy-build-cache xray-cache singbox-cache mihomo-cache].all? { |id| prepare_steps.any? { |step| step["id"] == id } }

restore_update = actions.fetch(".github/actions/restore-update-caches/action.yml")
restore_steps = restore_update.dig("runs", "steps")
abort "Update Configs must restore all compatible Rust, Cargo, and core caches" unless
  %w[rust-toolchain registry build legacy-build xray singbox mihomo].all? { |id| restore_steps.any? { |step| step["id"] == id } }

save_update = actions.fetch(".github/actions/save-update-caches/action.yml")
save_update_steps = save_update.dig("runs", "steps")
abort "Update Configs must retain cache saves for all core binaries, the toolchain, and Cargo" unless
  ["Save Xray archive cache", "Save sing-box archive cache", "Save Mihomo archive cache", "Save Rust toolchain cache", "Save Rust registry cache", "Save Rust build cache"].all? { |name| save_update_steps.any? { |step| step["name"] == name } }
toolchain_save_index = save_update_steps.index { |step| step["name"] == "Save Rust toolchain cache" }
binary_save_index = save_update_steps.index { |step| step["name"] == "Save Mihomo archive cache" }
registry_save_index = save_update_steps.index { |step| step["name"] == "Save Rust registry cache" }
abort "Update Configs must keep toolchain cache persistence between core binaries and Cargo caches" unless
  binary_save_index < toolchain_save_index && toolchain_save_index < registry_save_index

checkout_update = actions.fetch(".github/actions/checkout-update-source/action.yml")
checkout_update_steps = checkout_update.dig("runs", "steps")
checkout_status = checkout_update_steps.find { |step| step["name"] == "Update Update Configs status" }
abort "Grouped checkout must preserve its checkout action and progress-status boundary" unless
  checkout_update_steps.length == 2 &&
    checkout_update_steps.first["uses"] == "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1" &&
    checkout_update_steps.first.dig("env", "GIT_CONFIG_VALUE_0") == "main" &&
    checkout_status && checkout_status["if"].include?("steps.checkout.outcome != 'skipped'") &&
    checkout_status["continue-on-error"] == true &&
    checkout_status["uses"] == "actions/github-script@3a2844b7e9c422d3c10d287c895573f7108da1b3"

prepare_update = actions.fetch(".github/actions/prepare-update/action.yml")
prepare_update_steps = prepare_update.dig("runs", "steps")
abort "Update Configs preparation must remain a concise logical stage list" unless prepare_update_steps.length <= 11
update_restore = prepare_update_steps.find { |step| step["name"] == "Restore reusable caches" }
update_setup = prepare_update_steps.find { |step| step["name"] == "Set up Rust and record version" }
update_install = prepare_update_steps.find { |step| step["name"] == "Install validation cores and build Rust" }
update_save = prepare_update_steps.find { |step| step["name"] == "Save reusable caches" }
abort "Update Configs must use grouped cache restore/save actions without adding a separate save header" unless
  update_restore && update_restore["uses"] == "./.github/actions/restore-update-caches" &&
    update_save && update_save["uses"] == "./.github/actions/save-update-caches" && update_setup && update_install &&
    prepare_update_steps.index(update_setup) < prepare_update_steps.index(update_install) &&
    update_save.dig("with", "rust_toolchain_key") == "${{ steps.keys.outputs.rust-toolchain }}" &&
    update_save.dig("with", "rust_toolchain_cache_hit") == "${{ steps.caches.outputs.rust_toolchain_cache_hit }}"
update_status = prepare_update_steps.find { |step| step["name"] == "Update Update Configs status" }
abort "Update Configs preparation must report its outcome inside the same expandable stage" unless
  update_status && prepare_update_steps.last == update_status &&
    update_status["if"] == "always() && inputs.status_sha != ''" &&
    update_status["continue-on-error"] == true &&
    update_status["uses"] == "actions/github-script@3a2844b7e9c422d3c10d287c895573f7108da1b3" &&
    update_status.dig("env", "STATUS_SHA") == "${{ inputs.status_sha }}" &&
    update_status.dig("env", "CURRENT_STAGE") == "${{ inputs.current_stage }}" &&
    update_status.dig("env", "NEXT_STAGE") == "${{ inputs.next_stage }}" &&
    update_status.dig("with", "script").include?('const failed = stages.some(stage => stage.outcome !== "success");') &&
    update_status.dig("with", "script").include?("Failed: ${process.env.CURRENT_STAGE}")
abort "Update Configs preparation must require the status fields that its grouped progress step consumes" unless
  %w[status_sha current_stage next_stage].all? { |name| prepare_update.dig("inputs", name, "required") == true }
abort "Update Configs core setup must preserve internal log groups" unless
  update_install["run"].include?("::group::Install validation cores") && update_install["run"].include?("::group::Validate and build Rust")

audit = actions.fetch(".github/actions/prepare-cargo-audit/action.yml")
audit_steps = audit.dig("runs", "steps")
abort "Cargo audit composite action must preserve both caches and the unmaintained dependency report" unless
  %w[data-cache binary-cache].all? { |id| audit_steps.any? { |step| step["id"] == id } } &&
    audit_steps.any? { |step| step["name"] == "Report unmaintained Cargo dependencies" }

install_cores = actions.fetch(".github/actions/install-validation-cores/action.yml")
install_cores_steps = install_cores.dig("runs", "steps")
prepare_validation_steps = actions.fetch(".github/actions/prepare-validation/action.yml").dig("runs", "steps")
archive_paths = ["~/.cache/proxyrift/cores/xray.zip", "~/.cache/proxyrift/cores/sing-box.tar.gz", "~/.cache/proxyrift/cores/mihomo.gz"]
abort "Validation must restore verified core release archives rather than executable binaries" unless
  archive_paths.all? { |path| prepare_validation_steps.any? { |step| step.dig("with", "path") == path } } &&
    !prepare_validation_steps.any? { |step| step.dig("with", "path").to_s.start_with?("~/.local/bin/") }
abort "Validation core install must preserve Xray, sing-box, and Mihomo installation plus their archive cache saves" unless
  %w[Xray sing-box Mihomo].all? { |name| install_cores_steps.any? { |step| step["name"].include?(name) } } &&
    install_cores_steps.any? { |step| step["run"].to_s.include?("install_xray.sh") && step["run"].include?("install_singbox.sh") && step["run"].include?("install_mihomo.sh") } &&
    ["Save Xray archive cache", "Save sing-box archive cache", "Save Mihomo archive cache"].all? { |name| install_cores_steps.any? { |step| step["name"] == name } }
archive_paths = {
  "Xray" => "~/.cache/proxyrift/cores/xray.zip",
  "sing-box" => "~/.cache/proxyrift/cores/sing-box.tar.gz",
  "Mihomo" => "~/.cache/proxyrift/cores/mihomo.gz"
}
archive_paths.each do |name, path|
  abort "#{name} validation archive cache path is missing from restore, install, or save" unless
    restore_steps.any? { |step| step.dig("with", "path") == path } &&
      install_cores_steps.any? { |step| step.dig("with", "path") == path } &&
      save_update_steps.any? { |step| step.dig("with", "path") == path }
end
installer_archives = {
  "install_xray.sh" => "xray.zip",
  "install_singbox.sh" => "sing-box.tar.gz",
  "install_mihomo.sh" => "mihomo.gz"
}
installer_archives.each do |script, archive_name|
  content = File.read(File.join("scripts/update", script), encoding: "UTF-8")
  cached_check = content.index('if [[ -f "$archive_path" ]]')
  download = content.index('if [[ ! -f "$archive_path" ]]')
  downloaded_check = content.index("sha256sum -c -", download || 0)
  abort "#{script} must checksum-verify the cached and downloaded #{archive_name} archive before extraction" unless
    content.include?('archive_dir="$HOME/.cache/proxyrift/cores"') &&
      content.include?(%Q{archive_path="$archive_dir/#{archive_name}"}) &&
      content.scan("sha256sum -c -").length == 2 &&
      cached_check && download && downloaded_check &&
      cached_check < download && download < downloaded_check &&
      content.include?("curl_with_retry.sh") &&
      content.include?(%Q{if [[ ! -f "$archive_path" ]]})
end

update = workflows.fetch(".github/workflows/update.yml")
collect_steps = update.dig("jobs", "collect", "steps")
stage_steps = collect_steps.select { |step| step["uses"] == "./.github/actions/run-update-stage" }
expected_stages = %w[discovery collect_transport build_light generate_base64 prepare_outputs publish persist_light_state]
abort "Update Configs must consolidate each stage and its progress status into one step" unless
  collect_steps.length <= 18 && stage_steps.length == 7 && stage_steps.map { |step| step["id"] } == expected_stages &&
    stage_steps.all? { |step| step.dig("with", "status_sha") == "${{ steps.update-check.outputs.status_sha }}" }
abort "Light-state recovery must preserve its original success/failure condition" unless
  stage_steps.last["if"] == "always() && steps.build_light.outcome == 'success' && steps.prepare_outputs.outcome == 'failure'"

run_stage = actions.fetch(".github/actions/run-update-stage/action.yml")
run_stage_steps = run_stage.dig("runs", "steps")
status_stage = run_stage_steps.find { |step| step["name"] == "Update Update Configs status" }
abort "Grouped update stages must preserve their explicit command environment and commit-status reporting behavior" unless
  run_stage_steps.length == 2 && run_stage_steps.first["id"] == "stage" && run_stage_steps.first["run"] == "${{ inputs.command }}" &&
    run_stage_steps.first.dig("env", "GITHUB_TOKEN") == "${{ inputs.github_token }}" &&
    run_stage_steps.first.dig("env", "GH_TOKEN") == "${{ inputs.gh_token }}" &&
    run_stage_steps.first.dig("env", "PROXYRIFT_OBSERVATION_HMAC_KEY") == "${{ inputs.observation_hmac_key }}" &&
    run_stage_steps.first.dig("env", "PROXYRIFT_OBSERVATION_TARGET_HEALTH") == "${{ inputs.observation_target_health }}" &&
    run_stage_steps.first.dig("env", "PROXYRIFT_TMP_DIR") == "${{ inputs.tmp_dir }}" &&
    status_stage && status_stage["if"].include?("always()") && status_stage["if"].include?("steps.stage.outcome != 'skipped'") &&
    status_stage["continue-on-error"] == true && status_stage.dig("with", "script").include?("github.rest.repos.createCommitStatus") &&
    status_stage.dig("with", "script").include?('context: "Update Configs"')
run_stage_inputs = run_stage.fetch("inputs")
abort "Update Configs stage action must declare optional environment inputs with safe defaults" unless
  %w[github_token gh_token observation_hmac_key observation_target_health].all? { |name| run_stage_inputs.dig(name, "required") == false && run_stage_inputs.dig(name, "default") == "" } &&
    run_stage_inputs.dig("tmp_dir", "default") == "/tmp/proxyrift"

finalize = actions.fetch(".github/actions/finalize-update/action.yml")
finalize_steps = finalize.dig("runs", "steps")
uploads = finalize_steps.select { |step| step["uses"].to_s.start_with?("actions/upload-artifact@") }
overview = finalize_steps.find { |step| step["id"] == "run-artifacts" }
overview_upload = finalize_steps.find { |step| step["name"] == "Upload run overview" }
compatibility_upload = finalize_steps.find { |step| step["name"] == "Upload compatibility rejection diagnostics" }
abort "Final report action must have a compact step tree and retain all six artifact uploads" unless finalize_steps.length <= 9 && uploads.length == 6
abort "Optional report uploads must retain their non-empty-file checks" unless
  overview && overview["if"] == "${{ always() }}" && overview_upload &&
    overview_upload["if"].include?("steps.run-artifacts.outputs.available == 'true'") && compatibility_upload &&
    compatibility_upload["if"].include?("steps.run-artifacts.outputs.compatibility_available == 'true'") &&
    overview["run"].include?("run-summary.md") && overview["run"].include?("compatibility-rejections.jsonl")
abort "Speed report validation and preparation must be grouped without dropping either command" unless
  finalize_steps.any? { |step| step["name"] == "Verify and prepare speed report" && step["run"].include?("verify_speed_model_summary.py") && step["run"].include?("write_speed_model_artifact.py") }

dependabot_path = ".github/workflows/dependabot-auto-merge.yml"
dependabot = workflows.fetch(dependabot_path)
triggers = dependabot["on"] || dependabot[true]
workflow_run = triggers&.fetch("workflow_run")
merge_job = dependabot.dig("jobs", "merge")
merge_step = merge_job.fetch("steps").find { |step| step["name"] == "Merge ready automated dependency and core-pin updates" }
merge_script = merge_step&.fetch("run", "")
abort "ProxyRift Dependabot auto-merge exception must remain enabled and CI-gated" unless
  workflow_run && workflow_run["workflows"] == ["CI"] && workflow_run["types"] == ["completed"] &&
    workflow_run["branches"].include?("dependabot/rust-toolchain/**") && dependabot.dig("permissions") == { "contents" => "read" } &&
    merge_job["timeout-minutes"] == 20 &&
    merge_job["permissions"] == { "actions" => "read", "checks" => "read", "contents" => "write", "pull-requests" => "write" } &&
    merge_script.include?("bash scripts/update/verify_dependabot_auto_merge_checks.sh") && !merge_script.include?("2>/dev/null") && !merge_script.include?("|| true")
abort "Rust toolchain auto-merge must only permit rust-toolchain.toml" unless
  merge_script.include?("dependabot/rust-toolchain/*)") && merge_script.include?("rust-toolchain.toml)")
core_pin_steps = workflows.fetch(".github/workflows/update-core-pins.yml").dig("jobs", "update-pins", "steps")
legacy_replacement = core_pin_steps.find { |step| step["name"] == "Replace legacy bot-authored core-pin PR" }
abort "Legacy core-pin PR cleanup must retain its Rust toolchain allowlist" unless
  legacy_replacement && legacy_replacement.fetch("run", "").include?(".python-version|.ruby-version|rust-toolchain.toml")

dependabot_config = YAML.load_file(".github/dependabot.yml")
ecosystems = dependabot_config.fetch("updates").map { |entry| entry.fetch("package-ecosystem") }
abort "Dependabot must update Cargo dependencies and Rust toolchains" unless ecosystems.include?("cargo") && ecosystems.include?("rust-toolchain")
updater = File.read("scripts/update/update_core_pins.py", encoding: "UTF-8")
abort "Custom updater must preserve nested composite-action pin updates" unless
  updater.include?('ROOT.glob(".github/actions/**/action.yml")') && updater.include?('ROOT.glob(".github/actions/**/action.yaml")')
abort "Rust toolchain must have a single Dependabot owner" if updater.include?("resolve_stable_rust") || updater.include?("replace_rust_channel") || updater.include?("rust-toolchain.toml")
abort "Obsolete custom Rust toolchain resolver files must be deleted" if
  File.exist?("scripts/update/resolve_stable_rust.py") || File.exist?("scripts/update/test_resolve_stable_rust.py")

merge_workflows = workflow_paths.select { |path| File.read(path, encoding: "UTF-8").include?("gh pr merge") }
abort "Only the Dependabot exception workflow may auto-merge PRs" unless merge_workflows == [dependabot_path]

compact_limits = {
  ".github/workflows/codeql.yml" => ["analyze", 4],
  ".github/workflows/dependabot-auto-merge.yml" => ["merge", 2],
  ".github/workflows/sign-commits.yml" => ["sign", 4],
  ".github/workflows/update-core-pins.yml" => ["update-pins", 8],
  ".github/workflows/validate.yml" => ["validate", 12]
}
compact_limits.each do |path, (job_name, limit)|
  job_steps = workflows.fetch(path).dig("jobs", job_name, "steps") || []
  abort "#{path} job #{job_name} has expanded beyond its compact step-tree budget" if job_steps.length > limit
end
abort "Update Configs collect stage must stay within its compact step-tree budget" if collect_steps.length > 20

puts "Workflow permissions, timeouts, grouped stages, cache behavior, and Dependabot policy are valid."

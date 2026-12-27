#!/usr/bin/env ruby

require "tempfile"
require "tmpdir"
require "fileutils"
require "open3"
require "yaml"

def action_ref?(entry, action)
  entry["uses"].to_s.match?(/\A#{Regexp.escape(action)}@[0-9a-f]{40}\z/)
end

workflow_path = ".github/workflows/update-core-pins.yml"
workflow = YAML.load_file(workflow_path)
step = workflow.dig("jobs", "update-pins", "steps").find do |entry|
  entry["name"] == "Resolve latest stable releases and update pins"
end

abort "Core-pin updater shell step is missing" unless step && step["run"].is_a?(String)
abort "Core-pin updater must call the standalone Python module" unless
  step["run"].include?("python3 scripts/update/update_core_pins.py")
abort "Core-pin workflow must not embed Python source" if step["run"].include?("python3 - <<'PY'")

create_pr = workflow.dig("jobs", "update-pins", "steps").find do |entry|
  entry["name"] == "Create or update core-pin pull request"
end
abort "Core-pin updater must not stage workflow files without workflow permission" if
  create_pr.dig("with", "add-paths").lines.any? { |line| line.strip.start_with?(".github/workflows/") }

token_guard = workflow.dig("jobs", "update-pins", "steps").find do |entry|
  entry["name"] == "Require a token for approval-free pull request CI"
end
abort "Core-pin updates must require the dedicated approval-free PR token" unless
  token_guard &&
    token_guard.dig("env", "CORE_PIN_UPDATE_TOKEN") == "${{ secrets.CORE_PIN_UPDATE_TOKEN }}" &&
    token_guard["run"].include?("Configure repository secret CORE_PIN_UPDATE_TOKEN") &&
    token_guard["run"].include?("manual workflow approval") &&
    create_pr.dig("with", "token") == "${{ secrets.CORE_PIN_UPDATE_TOKEN }}" &&
    create_pr.dig("with", "delete-branch") == true &&
    create_pr.dig("with", "branch") == "automation/update-core-pins"
abort "Core-pin updater must emit a PR title and changelog body from resolved versions" unless
  step["id"] == "resolve-pins" &&
    step.dig("env", "CORE_PIN_PR_BODY_PATH") == "${{ runner.temp }}/core-pin-pr-body.md" &&
    create_pr.dig("with", "title") == "${{ steps.resolve-pins.outputs.pr_title }}" &&
    create_pr.dig("with", "commit-message") == "${{ steps.resolve-pins.outputs.pr_title }}" &&
    create_pr.dig("with", "body-path") == "${{ runner.temp }}/core-pin-pr-body.md" &&
    step["run"].include?("python3 scripts/update/update_core_pins.py")

steps = workflow.dig("jobs", "update-pins", "steps")
legacy_replacement = steps.find { |entry| entry["name"] == "Replace legacy bot-authored core-pin PR" }
abort "Legacy bot PR replacement must run before creating the new owner-authored PR" unless
  legacy_replacement &&
    steps.index(legacy_replacement) < steps.index(create_pr) &&
    legacy_replacement.dig("env", "GH_TOKEN") == "${{ secrets.CORE_PIN_UPDATE_TOKEN }}" &&
    legacy_replacement["run"].include?("github-actions[bot]") &&
    legacy_replacement["run"].include?("gh pr close") &&
    legacy_replacement["run"].include?("git/refs/heads/automation/update-core-pins") &&
    legacy_replacement["run"].include?(".github/actions/*)") &&
    legacy_replacement["run"].include?("action.yml|action.yaml") &&
    legacy_replacement["run"].include?(".python-version|.ruby-version|rust-toolchain.toml")
label_setup = steps.find { |entry| entry["name"] == "Resolve and ensure update labels" }
label_sync = steps.find { |entry| entry["name"] == "Synchronize core-pin PR labels" }
expected_labels = %w[dependencies toolchain python ruby xray sing-box mihomo github-actions]

abort "Core-pin workflow must resolve and create only selected, recognized labels in one stage" unless
  label_setup && label_setup["id"] == "labels" && label_setup["run"].is_a?(String) &&
    label_setup.dig("env", "GH_TOKEN") == "${{ github.token }}" &&
    label_setup["run"].include?("bash scripts/update/resolve_core_pin_labels.sh") &&
    label_setup["run"].include?('gh api --method POST') && label_setup["run"].include?("value<<EOF") &&
    expected_labels.all? { |label| label_setup["run"].include?("#{label})") }

abort "Core-pin PR labels must be synchronized to the exact calculated labels" unless
  label_sync && label_sync["run"].is_a?(String) &&
    label_sync["if"] == "steps.cpr.outputs.pull-request-number != ''" &&
    label_sync.dig("env", "SELECTED_LABELS") == "${{ steps.labels.outputs.value }}" &&
    label_sync["run"].include?("managed_labels=(dependencies toolchain python ruby xray sing-box mihomo github-actions)") &&
    label_sync["run"].include?("--add-label") &&
    label_sync["run"].include?("--remove-label") &&
    label_sync["run"].include?("gh pr view")

abort "Core-pin updater must rely on native PR CI, not duplicate workflow_dispatch runs" if
  steps.any? do |entry|
    ["Dispatch validation CI for the generated PR",
     "Wait for Rust CI to finish",
     "Request auto-merge evaluation"].include?(entry["name"])
  end

abort "Core-pin updater must include the Python runtime pin" unless
  create_pr.dig("with", "add-paths").lines.any? { |line| line.strip == ".python-version" }
abort "Core-pin updater must include the Ruby runtime pin" unless
  create_pr.dig("with", "add-paths").lines.any? { |line| line.strip == ".ruby-version" }
abort "Core-pin updater must not stage the Rust toolchain file managed by Dependabot" if
  create_pr.dig("with", "add-paths").lines.any? { |line| line.strip == "rust-toolchain.toml" }
abort "Legacy core-pin PR replacement must continue to allow the Rust toolchain file" unless
  legacy_replacement["run"].include?(".python-version|.ruby-version|rust-toolchain.toml")
action_manifest_pathspec = create_pr.dig("with", "add-paths").lines.map(&:strip).find do |line|
  line == ":(glob).github/actions/**/action.y*ml"
end
abort "Core-pin updater must stage both nested action manifest extensions" unless action_manifest_pathspec

["action.yml", "action.yaml"].each do |filename|
  Dir.mktmpdir("core-pin-action-pathspec") do |directory|
    relative_path = ".github/actions/nested/#{filename}"
    full_path = File.join(directory, relative_path)
    FileUtils.mkdir_p(File.dirname(full_path))
    File.write(full_path, "name: test\n")
    abort "Could not initialize action manifest pathspec test repository" unless
      system("git", "-C", directory, "init", "--quiet", "--initial-branch=main")
    _, stderr, status = Open3.capture3(
      "git", "-C", directory, "add", "--", action_manifest_pathspec
    )
    abort "Could not stage #{relative_path}: #{stderr}" unless status.success?
    staged, stderr, status = Open3.capture3(
      "git", "-C", directory, "diff", "--cached", "--name-only"
    )
    abort "Could not inspect staged action manifests: #{stderr}" unless status.success?
    abort "Core-pin updater did not stage #{relative_path}" unless
      staged.lines.map(&:strip) == [relative_path]
  end
end

dependabot_config = YAML.load_file(".github/dependabot.yml")
dependabot_ecosystems = dependabot_config.fetch("updates").map { |entry| entry.fetch("package-ecosystem") }
abort "Cargo dependency updates must remain enabled in Dependabot" unless
  dependabot_ecosystems.include?("cargo")
abort "Dependabot must own Rust toolchain updates" unless
  dependabot_ecosystems.include?("rust-toolchain")
abort "Updater workflow must set up its pinned Python runtime" unless
  workflow.dig("jobs", "update-pins", "steps").any? do |entry|
    action_ref?(entry, "actions/setup-python") &&
      entry.dig("with", "python-version-file") == ".python-version"
  end
validation_workflow = YAML.load_file(".github/workflows/validate.yml")
abort "Validation workflow must use the pinned Python runtime" unless
  validation_workflow.dig("jobs", "validate", "steps").any? do |entry|
    action_ref?(entry, "actions/setup-python") &&
      entry.dig("with", "python-version-file") == ".python-version"
  end
validation_prepare = validation_workflow.dig("jobs", "validate", "steps").find do |entry|
  entry["name"] == "Prepare validation"
end
validation_action = YAML.load_file(".github/actions/prepare-validation/action.yml")
validation_action_steps = validation_action.dig("runs", "steps") || []
rust_setup = validation_action_steps.find { |entry| entry["name"] == "Set up Rust" }
abort "Validation workflow must use the grouped Rust preparation action" unless
  validation_prepare && validation_prepare["uses"] == "./.github/actions/prepare-validation" &&
    rust_setup && action_ref?(rust_setup, "actions-rust-lang/setup-rust-toolchain") &&
    rust_setup.dig("with", "cache") == false
abort "Both push and pull-request filters must include .python-version" unless
  File.read(".github/workflows/validate.yml").scan(/^\s*- "\.python-version"\s*$/).length == 2
abort "Both push and pull-request filters must include rust-toolchain.toml" unless
  File.read(".github/workflows/validate.yml").scan(/^\s*- "rust-toolchain.toml"\s*$/).length == 2
abort "Validation core-pin loader is missing" unless
  File.file?("scripts/update/load_validation_core_pins.rb")

{
  "token guard" => token_guard.fetch("run"),
  "legacy PR replacement" => legacy_replacement.fetch("run"),
  "core-pin updater" => step.fetch("run"),
  "label creation" => label_setup.fetch("run"),
  "label calculation step" => label_step.fetch("run"),
  "label synchronization" => label_sync.fetch("run"),
  "label resolver" => File.read("scripts/update/resolve_core_pin_labels.sh", encoding: "UTF-8")
}.each do |name, script|
  Tempfile.create(["core-pin-workflow", ".sh"]) do |file|
    file.write(script)
    file.flush
    abort "#{name} shell syntax is invalid" unless system("bash", "-n", file.path)
  end
end

helper_path = File.expand_path("scripts/update/resolve_core_pin_labels.sh")
baseline_action = <<~YAML
  XRAY_VERSION_PIN: "1.0.0"
  XRAY_SHA256_PIN: "aaaa"
  XRAY_ASSET_PIN: "xray.zip"
  SINGBOX_VERSION_PIN: "1.0.0"
  SINGBOX_SHA256_PIN: "bbbb"
  SINGBOX_ASSET_PIN: "sing-box.tar.gz"
  MIHOMO_VERSION_PIN: "1.0.0"
  MIHOMO_SHA256_PIN: "cccc"
  MIHOMO_ASSET_PIN: "mihomo.gz"
YAML

resolve_labels = lambda do |changes|
  Dir.mktmpdir("proxyrift-label-test") do |directory|
    FileUtils.mkdir_p(File.join(directory, ".github/actions/prepare-update"))
    File.write(File.join(directory, ".python-version"), "3.14.0\n")
    File.write(File.join(directory, ".ruby-version"), "3.4.0\n")
    File.write(File.join(directory, "rust-toolchain.toml"), "[toolchain]\nchannel = \"1.99.0\"\n")
    action_path = File.join(directory, ".github/actions/prepare-update/action.yml")
    File.write(action_path, baseline_action)
    finalize_dir = File.join(directory, ".github/actions/finalize-update")
    FileUtils.mkdir_p(finalize_dir)
    finalize_action_path = File.join(finalize_dir, "action.yml")
    File.write(
      finalize_action_path,
      "runs:\n  using: composite\n  steps:\n    - uses: actions/upload-artifact@v7.0.2\n"
    )

    abort "Could not initialize temporary Git repo" unless
      system("git", "-C", directory, "init", "--quiet", "--initial-branch=main")
    abort "Could not set temporary Git author" unless
      system("git", "-C", directory, "config", "user.name", "Workflow Test")
    abort "Could not set temporary Git email" unless
      system("git", "-C", directory, "config", "user.email", "workflow-test@example.invalid")
    abort "Could not stage baseline pin files" unless
      system("git", "-C", directory, "add", ".")
    abort "Could not commit baseline pin files" unless
      system("git", "-C", directory, "commit", "--quiet", "-m", "baseline")

    changes.each do |path, content|
      full_path = File.join(directory, path)
      FileUtils.mkdir_p(File.dirname(full_path))
      File.write(full_path, content)
    end

    stdout, stderr, status = Open3.capture3("bash", helper_path, chdir: directory)
    abort "Label resolver failed: #{stderr}" unless status.success?
    stdout.lines.map(&:strip).reject(&:empty?)
  end
end

mihomo_only = baseline_action.sub('MIHOMO_VERSION_PIN: "1.0.0"', 'MIHOMO_VERSION_PIN: "1.0.1"')
python_and_xray = baseline_action.sub('XRAY_VERSION_PIN: "1.0.0"', 'XRAY_VERSION_PIN: "1.0.1"')
ruby_and_singbox = baseline_action.sub('SINGBOX_VERSION_PIN: "1.0.0"', 'SINGBOX_VERSION_PIN: "1.0.1"')
all_cores = baseline_action
  .sub('XRAY_VERSION_PIN: "1.0.0"', 'XRAY_VERSION_PIN: "1.0.1"')
  .sub('SINGBOX_VERSION_PIN: "1.0.0"', 'SINGBOX_VERSION_PIN: "1.0.1"')
  .sub('MIHOMO_VERSION_PIN: "1.0.0"', 'MIHOMO_VERSION_PIN: "1.0.1"')
updated_finalize_action = "runs:\n  using: composite\n  steps:\n    - uses: actions/upload-artifact@v7.0.3\n"

expected_scenarios = {
  "no changes" => [{}, []],
  "Mihomo only" => [{ ".github/actions/prepare-update/action.yml" => mihomo_only }, %w[dependencies mihomo]],
  "Python only" => [{ ".python-version" => "3.14.1\n" }, %w[toolchain python]],
  "Python plus Xray" => [
    { ".python-version" => "3.14.1\n", ".github/actions/prepare-update/action.yml" => python_and_xray },
    %w[dependencies xray toolchain python]
  ],
  "Ruby plus sing-box" => [
    { ".ruby-version" => "3.4.1\n", ".github/actions/prepare-update/action.yml" => ruby_and_singbox },
    %w[dependencies sing-box toolchain ruby]
  ],
  "Rust only" => [
    { "rust-toolchain.toml" => "[toolchain]\nchannel = \"1.99.1\"\n" },
    []
  ],
  "all core and runtime pins" => [
    {
      ".python-version" => "3.14.1\n",
      ".ruby-version" => "3.4.1\n",
      ".github/actions/prepare-update/action.yml" => all_cores
    },
    %w[dependencies xray sing-box mihomo toolchain python ruby]
  ],
  "nested composite action reference" => [
    { ".github/actions/finalize-update/action.yml" => updated_finalize_action },
    %w[github-actions]
  ]
}
expected_scenarios.each do |name, (changes, expected)|
  actual = resolve_labels.call(changes)
  abort "Wrong labels for #{name}: expected #{expected.inspect}, got #{actual.inspect}" unless actual == expected
end


prepare_action = YAML.load_file(".github/actions/prepare-update/action.yml")
prepare_steps = prepare_action.dig("runs", "steps")
setup_python_index = prepare_steps.index { |entry| entry["name"] == "Set up Python" }
setup_ruby_index = prepare_steps.index { |entry| entry["name"] == "Set up Ruby" }
cache_restore_index = prepare_steps.index { |entry| entry["name"] == "Restore reusable caches" }
status_index = prepare_steps.index { |entry| entry["name"] == "Update Update Configs status" }
abort "Pinned Python setup must remain immediately before the final progress-status step" unless
  setup_python_index && status_index && status_index == prepare_steps.length - 1 && setup_python_index < status_index
abort "Python and Ruby setup must happen after the grouped cache restore" unless
  cache_restore_index && prepare_steps[cache_restore_index]["uses"] == "./.github/actions/restore-update-caches" &&
    cache_restore_index < setup_ruby_index && setup_ruby_index < setup_python_index
abort "Prepare action must not install a third-party ML runtime" unless
  prepare_steps.none? { |entry| entry["name"].to_s.match?(/install .*model runtime/i) }
rust_resolver = prepare_steps.find { |entry| entry["id"] == "rust-toolchain" }
abort "Rust toolchain resolution must not require the pinned Python runtime" unless
  rust_resolver && rust_resolver["name"] == "Prepare runtime and compatibility state" &&
    rust_resolver["run"].include?("sed -nE") &&
    !rust_resolver["run"].include?("python3 scripts/update/resolve_stable_rust.py")

updater_source = File.read("scripts/update/update_core_pins.py", encoding: "UTF-8")
abort "Core-pin updater must discover nested action.yml and action.yaml manifests" unless
  updater_source.include?('ROOT.glob(".github/actions/**/action.yml")') &&
    updater_source.include?('ROOT.glob(".github/actions/**/action.yaml")')

attributes = File.read(".gitattributes", encoding: "UTF-8")
abort "Ruby Linguist override is missing" unless
  attributes.include?("scripts/update/validate_clash_output.rb linguist-language=Ruby")

puts "Core-pin workflow shell syntax and Ruby language override are valid."

#!/usr/bin/env ruby
# frozen_string_literal: true

require "yaml"

def action_ref?(entry, action)
  entry["uses"].to_s.match?(/\A#{Regexp.escape(action)}@[0-9a-f]{40}\z/)
end

path = ".github/workflows/dependabot-auto-merge.yml"
workflow = YAML.load_file(path)
triggers = workflow["on"] || workflow[true]
workflow_run = triggers&.fetch("workflow_run")
expected_workflow_run_branches = [
  "dependabot/github_actions/**",
  "dependabot/cargo/**",
  "dependabot/rust-toolchain/**",
  "automation/update-core-pins"
]
abort "Auto-merge must only run after CI on Dependabot or core-pin update branches" unless
  triggers && triggers.keys.sort == %w[workflow_dispatch workflow_run] &&
    workflow_run &&
    workflow_run["workflows"] == ["CI"] &&
    workflow_run["types"] == ["completed"] &&
    workflow_run["branches"] == expected_workflow_run_branches &&
    triggers.key?("workflow_dispatch")
steps = workflow.dig("jobs", "merge", "steps")

concurrency = workflow["concurrency"]
abort "Auto-merge workflow must serialize invocations that scan the same open PR queue" unless
  concurrency.is_a?(Hash) &&
    concurrency["group"] == "dependabot-action-auto-merge" &&
    concurrency["cancel-in-progress"] == false

merge_job_condition = workflow.dig("jobs", "merge", "if")
abort "Pull-request eligibility must not prevent GitHub Actions from starting the merge job" unless
  merge_job_condition.nil?

checkout = steps.find { |step| step["name"] == "Checkout trusted merge-gate scripts" }
abort "Auto-merge workflow must checkout trusted scripts from the default branch" unless
  checkout &&
    action_ref?(checkout, "actions/checkout") &&
    checkout.dig("with", "ref") == "${{ github.event.repository.default_branch }}" &&
    checkout.dig("with", "persist-credentials") == false

merge = steps.find { |step| step["name"] == "Merge ready automated dependency and core-pin updates" }
abort "Auto-merge workflow step is missing" unless merge && merge["run"].is_a?(String)
abort "Auto-merge must have an explicit timeout and least-privilege permissions" unless
  workflow.dig("permissions") == { "contents" => "read" } &&
    workflow.dig("jobs", "merge", "timeout-minutes") == 20 &&
    workflow.dig("jobs", "merge", "permissions") == {
      "actions" => "read",
      "checks" => "read",
      "contents" => "write",
      "pull-requests" => "write"
    }
abort "Legacy bot PRs must use a successful workflow_dispatch run for the exact PR head SHA" unless
  merge["run"].include?("--event workflow_dispatch") &&
    merge["run"].include?("--json headSha,status,conclusion") &&
    merge["run"].include?(".headSha == $sha and .status == \"completed\" and .conclusion == \"success\"") &&
    merge["run"].include?('.head.sha // empty') &&
    merge["run"].include?('"name": "validate"') &&
    merge["run"].include?('"workflow": "CI"') &&
    merge["run"].include?('"bucket": "pass"') &&
    merge["run"].include?('select(.workflow != "CI")') &&
    merge["run"].include?("jq -s 'add'")
abort "Auto-merge workflow must request named CI checks" unless
  merge["run"].include?("--json name,workflow,bucket")
abort "Auto-merge workflow must call the tested status gate" unless
  merge["run"].include?("bash scripts/update/verify_dependabot_auto_merge_checks.sh")

workflow_text = File.read(path, encoding: "UTF-8")
abort "Auto-merge must not use the blocked pull_request_target event" if workflow_text.include?("pull_request_target")

validate_text = File.read(".github/workflows/validate.yml", encoding: "UTF-8")
pull_request_triggers = validate_text.split("  pull_request:", 2)[1]&.split("  workflow_dispatch:", 2)&.first
expected_pull_request_events = %w[opened reopened synchronize ready_for_review]
abort "CI must run for the standard PR updates and when a draft becomes ready for review" unless
  pull_request_triggers && expected_pull_request_events.all? { |event| pull_request_triggers.lines.any? { |line| line.strip == "- #{event}" } }
abort "Auto-merge must re-check PRs when CI finishes" unless
  workflow_text.include?("      - CI\n    types:")
abort "CodeQL must not trigger or gate the auto-merge workflow" if
  workflow_text.include?("      - CodeQL")

body = merge.fetch("run")

wait_tokens = [
  "checks_deadline=$((SECONDS + 900))",
  "while (( SECONDS < checks_deadline )); do",
  "sleep 15",
  "checks_ready=true",
  'if [ "${checks_ready}" != "true" ]; then'
]
abort "Auto-merge must keep rechecking pending checks instead of giving up on the first pass" unless
  wait_tokens.all? { |token| body.include?(token) }

abort "Auto-merge polling must combine JSON arrays with a real newline" unless
  body.include?(%q{printf '%s\n'})
double_escaped_newline = "printf '%s" + ("\\" * 2) + "n'"
abort "Auto-merge polling must not append a literal backslash-n to check JSON" if
  body.include?(double_escaped_newline)

metadata_tokens = [
  "pr_data=\"$(printf",
  '--argjson pr "${pr}"',
  "select(.number == $pr)",
  "jq -r '.user.login // empty' <<< \"${pr_data}\"",
  "jq -r '.head.ref // empty' <<< \"${pr_data}\""
]
abort "Auto-merge PR metadata must use a real newline in the JSON formatter" unless
  body.match?(/pr_data=.*printf '%s\\n' "\$\{open_prs\}"/)
abort "Auto-merge PR metadata must not append a literal backslash-n to JSON" if
  body.match?(/pr_data=.*printf '%s\\\\n' "\$\{open_prs\}"/)
abort "Auto-merge must validate the author and branch from the same GitHub API PR record" unless
  metadata_tokens.all? { |token| body.include?(token) } &&
    !body.include?("--json author --jq") &&
    !body.include?("--json headRefName --jq")
abort "Runtime pins must be restricted to the trusted core-pin updater PR" unless
  body.include?(".python-version|.ruby-version)") &&
    body.include?('elif [[ ( "${pr_author}" == "github-actions[bot]" || "${pr_author}" == "rekt0ro" ) && "${head_ref}" == "automation/update-core-pins" ]]')


dependabot_branch_rules =
  body.include?('(.head.ref | startswith("dependabot/github_actions/"))') &&
    body.include?('(.head.ref | startswith("dependabot/cargo/"))') &&
    body.include?('(.head.ref | startswith("dependabot/rust-toolchain/"))') &&
    body.include?('"automation/update-core-pins"') &&
    body.include?('"rekt0ro"')
abort "Auto-merge may only select configured Dependabot ecosystems or the core-pin update branch" unless
  dependabot_branch_rules

abort "GitHub Actions updates must be limited to workflow/composite-action files" unless
  body.include?('dependabot/github_actions/*)') &&
    body.include?('.github/workflows/*.yml|.github/workflows/*.yaml') &&
    body.include?('.github/actions/*/action.yml')

abort "Cargo updates must only modify Cargo manifests/lockfiles" unless
  body.include?('dependabot/cargo/*)') &&
    body.include?('Cargo.toml|Cargo.lock)')

abort "Rust toolchain updates must only modify rust-toolchain.toml" unless
  body.include?('dependabot/rust-toolchain/*)') &&
    body.include?('rust-toolchain.toml)') &&
    body.include?("file outside the Rust toolchain allowlist")

abort "Core-pin squash merges must include the current PR title and PR number in the commit subject" unless
  body.include?('merge_args+=(--subject "${pr_title} (#${pr})")') &&
    body.include?("--delete-branch") &&
    body.include?(%q{pr_title="$(jq -r '.title // empty' <<< "${pr_data}")"}) &&
    body.include?('if gh pr merge "${pr}" "${merge_args[@]}"; then') &&
    body.include?('PR #${pr} has no title; refusing to merge without a commit subject.')
merge_retry_tokens = [
  "merged_by_another_run=false",
  "for attempt in {1..10}; do",
  'if [ "${state}" = "MERGED" ]; then',
  "sleep 3",
  'if [ "${merged_by_another_run}" = "true" ]; then',
  "PR #${pr} was merged by another run."
]
abort "Auto-merge must re-check PR state after a concurrent merge attempt" unless
  merge_retry_tokens.all? { |token| body.include?(token) }

abort "Core-pin updater must only modify composite-action manifests and managed runtime pins" unless
  body.include?(".github/actions/*)") &&
    body.include?("action.yml|action.yaml") &&
    body.include?(".python-version|.ruby-version|rust-toolchain.toml")
abort "Auto-merge must not suppress GitHub CLI errors or diagnostics" if
  body.include?("2>/dev/null") || body.include?("|| true")
abort "Unconfigured requirements-file updates must not be auto-merged" if body.include?('requirements*.txt')
gate_path = "scripts/update/verify_dependabot_auto_merge_checks.sh"
gate = File.read(gate_path, encoding: "UTF-8")
abort "Status gate must only inspect CI workflow checks" unless
  gate.include?('.workflow == "CI"') &&
    !gate.include?("Analyze (rust)") &&
    !gate.include?("Analyze (ruby)") &&
    !gate.include?("Analyze (python)") &&
    !gate.include?("CodeQL")

puts "Dependabot auto-merge waits only for successful CI checks."

#!/usr/bin/env ruby
# frozen_string_literal: true

require "yaml"

def action_ref?(entry, action)
  entry["uses"].to_s.match?(/\A#{Regexp.escape(action)}@v\d+(?:\.\d+){0,2}\z/)
end

path = ".github/workflows/dependabot-auto-merge.yml"
workflow = YAML.load_file(path)
steps = workflow.dig("jobs", "merge", "steps")

concurrency = workflow["concurrency"]
abort "Auto-merge workflow must serialize invocations that scan the same open PR queue" unless
  concurrency.is_a?(Hash) &&
    concurrency["group"] == "dependabot-action-auto-merge" &&
    concurrency["cancel-in-progress"] == false

merge_job_condition = workflow.dig("jobs", "merge", "if")
condition_tokens = [
  "github.event.workflow_run.conclusion == 'success'",
  "github.event.workflow_run.event == 'pull_request'",
  "github.event.workflow_run.event == 'workflow_dispatch'",
  "startsWith(github.event.workflow_run.head_branch, 'dependabot/github_actions/')",
  "startsWith(github.event.workflow_run.head_branch, 'dependabot/cargo/')",
  "github.event.workflow_run.head_branch == 'automation/update-core-pins'"
]
abort "Auto-merge must run only after successful CI for eligible automated-update branches" unless
  merge_job_condition.is_a?(String) &&
    condition_tokens.all? { |token| merge_job_condition.include?(token) }

triggers = workflow["on"] || workflow[true]
workflow_run = triggers&.fetch("workflow_run", nil)
abort "Auto-merge must only react to the approved dependency/core-pin branches" unless
  workflow_run.is_a?(Hash) &&
    workflow_run["workflows"] == ["CI"] &&
    workflow_run["types"] == ["completed"] &&
    workflow_run["branches"] == ["dependabot/**", "automation/update-core-pins"]
abort "Auto-merge must not expose an empty manual-dispatch path" if
  triggers.key?("workflow_dispatch")

checkout = steps.find { |step| step["name"] == "Checkout trusted merge-gate scripts" }
abort "Auto-merge workflow must checkout trusted scripts from the default branch" unless
  checkout &&
    action_ref?(checkout, "actions/checkout") &&
    checkout.dig("with", "ref") == "${{ github.event.repository.default_branch }}" &&
    checkout.dig("with", "persist-credentials") == false

merge = steps.find { |step| step["name"] == "Merge ready automated dependency and core-pin updates" }
abort "Auto-merge workflow step is missing" unless merge && merge["run"].is_a?(String)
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
  body.include?(".python-version|.ruby-version|rust-toolchain.toml") &&
    body.include?('elif [[ ( "${pr_author}" == "github-actions[bot]" || "${pr_author}" == "rekt0ro" ) && "${head_ref}" == "automation/update-core-pins" ]]')


dependabot_branch_rules =
  body.include?('(.head.ref | startswith("dependabot/github_actions/"))') &&
    body.include?('(.head.ref | startswith("dependabot/cargo/"))') &&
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

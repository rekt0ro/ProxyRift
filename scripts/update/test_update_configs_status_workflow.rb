require "yaml"

workflow_path = ".github/workflows/update.yml"
workflow_text = File.read(workflow_path, encoding: "UTF-8")
workflow = YAML.load_file(workflow_path)
collect = workflow.dig("jobs", "collect")
update_status = workflow.dig("jobs", "update-status")
shared_api_group = "proxyrift-github-core-api"
abort "Collect & Validate must serialize access to the shared GitHub Core API budget" unless
  collect.dig("concurrency", "group") == shared_api_group &&
    collect.dig("concurrency", "cancel-in-progress") == false
abort "Final status publication must serialize access to the shared GitHub Core API budget" unless
  update_status.dig("concurrency", "group") == shared_api_group &&
    update_status.dig("concurrency", "cancel-in-progress") == false
collect_permissions = collect.fetch("permissions")
steps = collect.fetch("steps")
initial_status = steps.find { |step| step["name"] == "Start Update Configs status" }
latest_status = steps.find { |step| step["name"] == "Attach Update Configs status to latest commit" }
final_job = workflow.dig("jobs", "update-status")

abort "Update Configs must publish commit statuses instead of Check Runs" unless
  collect_permissions["statuses"] == "write" &&
    !workflow_text.include?("checks: write") &&
    workflow_text.include?("github.rest.repos.createCommitStatus") &&
    !workflow_text.include?("github.rest.checks.create") &&
    !workflow_text.include?("github.rest.checks.update")

abort "The initial Update Configs status must be attached to the workflow commit" unless
  initial_status &&
    initial_status.dig("with", "script").include?("sha: context.sha") &&
    initial_status.dig("with", "script").include?('state: "pending"') &&
    initial_status.dig("with", "script").include?('context: "Update Configs"') &&
    initial_status.dig("with", "script").include?("target_url: runUrl")

abort "Workflow stages must update the same Update Configs commit-status context" unless
  steps.count { |step| step.dig("with", "script").to_s.include?("github.rest.repos.createCommitStatus") } >= 11 &&
    workflow_text.include?("sha: process.env.STATUS_SHA") &&
    workflow_text.include?("description,") &&
    workflow_text.include?('context: "Update Configs"')

abort "The status must follow main if publication creates a newer commit" unless
  latest_status &&
    latest_status.dig("with", "script").include?("LATEST_MAIN_SHA") &&
    latest_status.dig("with", "script").include?("[context.sha, latestSha]") &&
    latest_status.dig("with", "script").include?('core.setOutput("status_shas"')

abort "Update Configs status must finish only after cache cleanup" unless
  final_job &&
    final_job["needs"] == %w[collect cleanup] &&
    final_job.dig("permissions", "statuses") == "write" &&
    final_job.dig("steps", 0, "with", "script").include?("process.env.STATUS_SHAS") &&
    final_job.dig("steps", 0, "with", "script").include?("github.rest.repos.createCommitStatus")

abort "Update Configs status must retain a direct link to its Actions run" unless
  workflow_text.include?("target_url: runUrl")

puts "Update Configs uses a standalone commit status throughout the workflow.";

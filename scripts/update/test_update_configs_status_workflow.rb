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
latest_status = steps.find { |step| step["name"] == "Attach Update Configs status to latest branch commit" }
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

branch_lookup = steps.find { |step| step["id"] == "latest-branch" }
abort "The status lookup must resolve the branch that triggered this workflow" unless
  branch_lookup &&
    branch_lookup.fetch("run", "").include?('git fetch --no-tags origin "$GITHUB_REF_NAME"') &&
    branch_lookup.fetch("run", "").include?("git rev-parse FETCH_HEAD")

abort "The status must follow the triggering branch if publication creates a newer commit" unless
  latest_status &&
    latest_status.dig("env", "LATEST_BRANCH_SHA") == "${{ steps.latest-branch.outputs.sha }}" &&
    latest_status.dig("with", "script").include?("LATEST_BRANCH_SHA") &&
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

finalize_path = ".github/actions/finalize-update/action.yml"
finalize = YAML.load_file(finalize_path)
finalize_steps = finalize.dig("runs", "steps")
upload_steps = finalize_steps.select { |step| step["uses"].to_s.start_with?("actions/upload-artifact@") }
artifact_names = upload_steps.map { |step| step.dig("with", "name").to_s }
artifact_prefix = "ProxyRift • Run #${{ github.run_number }} • "

abort "Run artifacts must use the consistent, readable ProxyRift naming scheme" unless
  artifact_names.length == 6 &&
    artifact_names.all? { |name| name.start_with?(artifact_prefix) } &&
    artifact_names.any? { |name| name.include?("00 Run overview") } &&
    artifact_names.any? { |name| name.include?("01 Light validation") } &&
    artifact_names.any? { |name| name.include?("02 Speed ranking") } &&
    artifact_names.any? { |name| name.include?("03 Observation V2 history") } &&
    artifact_names.any? { |name| name.include?("04 ML Intelligence V2 shadow") } &&
    artifact_names.any? { |name| name.include?("05 Compatibility rejections") }

summary_step_index = finalize_steps.index { |step| step["name"] == "Write run summary" }
overview_check_index = finalize_steps.index { |step| step["id"] == "run-overview" }
overview_upload_index = finalize_steps.index { |step| step["name"] == "Upload run overview" }
compatibility_upload = finalize_steps.find { |step| step["name"] == "Upload compatibility rejection diagnostics" }

abort "The downloadable run overview must be generated before it is uploaded" unless
  summary_step_index && overview_check_index && overview_upload_index &&
    summary_step_index < overview_check_index &&
    overview_check_index < overview_upload_index &&
    finalize_steps[overview_upload_index].dig("with", "path") == "/tmp/proxyrift/run-summary.md"

abort "Empty compatibility diagnostics must not create an empty artifact" unless
  compatibility_upload &&
    compatibility_upload["if"].include?("steps.compatibility-report.outputs.available == 'true'") &&
    finalize_steps.any? { |step| step["id"] == "compatibility-report" }

abort "ML shadow status must be folded into the single run overview" if
  workflow_text.include?("Add Phase 4 shadow status to run summary")

puts "Update Configs uses a standalone commit status and consolidated run artifacts.";
